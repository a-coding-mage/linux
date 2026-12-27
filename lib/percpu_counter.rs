// SPDX-License-Identifier: GPL-2.0
/*
 * Fast batching percpu counters.
 */

use core::cmp::Ordering;
use core::ffi::{c_int, c_uint, c_ulong, c_void};
use core::ptr::null_mut;

use crate::layout::percpu_counter;
use crate::list::{list_add, list_del, ListHead};
use crate::percpu::{
    num_online, online_or_dying_cpus, per_cpu_ptr, possible_cpus, this_cpu_add, this_cpu_read,
    this_cpu_try_cmpxchg,
};
use crate::warn::warn_on_once;

type Gfp = c_uint;
type Counter = percpu_counter;

const ENOMEM: c_int = 12;

extern "C" {
    static mut percpu_counter_batch: c_int;

    fn free_percpu(p: *mut c_void);

    // The locks with their classes, the list of counters, the allocator and the
    // debug objects, in percpu_counter_helpers.c.
    static mut lupos_percpu_counters: ListHead;
    fn lupos_percpu_counters_lock() -> c_ulong;
    fn lupos_percpu_counters_unlock(flags: c_ulong);
    fn lupos_percpu_counter_lock_init(fbc: *mut Counter, key: *mut c_void);
    fn lupos_percpu_counter_lock(fbc: *mut Counter);
    fn lupos_percpu_counter_unlock(fbc: *mut Counter);
    fn lupos_percpu_counter_lock_irqsave(fbc: *mut Counter) -> c_ulong;
    fn lupos_percpu_counter_unlock_irqrestore(fbc: *mut Counter, flags: c_ulong);
    fn lupos_percpu_counter_irq_save() -> c_ulong;
    fn lupos_percpu_counter_irq_restore(flags: c_ulong);
    fn lupos_percpu_counter_alloc(size: usize, gfp: Gfp) -> *mut i32;
    #[cfg(CONFIG_DEBUG_OBJECTS_PERCPU_COUNTER)]
    fn lupos_percpu_counter_debug(fbc: *mut Counter, activate: bool);
}

/// The node of `fbc` in the list of all counters.
///
/// # Safety
/// `fbc` is valid.
unsafe fn node(fbc: *mut Counter) -> *mut ListHead {
    // SAFETY: Guaranteed by the caller.
    unsafe { (&raw mut (*fbc).list).cast() }
}

/// Move the count of this CPU, and `amount`, into the total.
///
/// # Safety
/// The caller holds the lock of `fbc` with interrupts disabled.
#[inline]
unsafe fn fold(fbc: *mut Counter, amount: i64) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        // Note: by now we might have migrated to another CPU
        // or the value might have changed.
        let count = this_cpu_read((*fbc).counters);
        (*fbc).count = (*fbc)
            .count
            .wrapping_add(i64::from(count).wrapping_add(amount));
        this_cpu_add((*fbc).counters, count.wrapping_neg());
    }
}

/// The counts of all CPUs that may have one.
///
/// # Safety
/// The caller holds the lock of `fbc`.
#[inline]
unsafe fn sum_cpus(fbc: *mut Counter) -> i64 {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let counters = (*fbc).counters;

        online_or_dying_cpus().fold(0i64, |sum, cpu| {
            sum.wrapping_add(i64::from(per_cpu_ptr(counters, cpu).read_volatile()))
        })
    }
}

/// # Safety
/// `fbc` is initialized.
#[no_mangle]
pub unsafe extern "C" fn percpu_counter_set(fbc: *mut Counter, amount: i64) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let flags = lupos_percpu_counter_lock_irqsave(fbc);
        for cpu in possible_cpus() {
            per_cpu_ptr((*fbc).counters, cpu).write_volatile(0);
        }
        (*fbc).count = amount;
        lupos_percpu_counter_unlock_irqrestore(fbc, flags);
    }
}

/// Add to a counter while respecting batch size. `batch` is the size of the local
/// counts, the maximum error of the total.
///
/// This function is both preempt and irq safe. The former is due to explicit
/// preemption disable. The latter is guaranteed by the fact that the slow path is
/// explicitly protected by an irq-safe spinlock whereas the fast path uses
/// this_cpu_try_cmpxchg which is irq-safe by definition. Hence there is no need to
/// muck with irq state before calling this one.
///
/// # Safety
/// `fbc` is initialized.
#[no_mangle]
pub unsafe extern "C" fn percpu_counter_add_batch(fbc: *mut Counter, amount: i64, batch: i32) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let counters = (*fbc).counters;
        let mut count = this_cpu_read(counters);

        loop {
            let new = i64::from(count).wrapping_add(amount);

            if new.wrapping_abs() >= i64::from(batch) {
                let flags = lupos_percpu_counter_lock_irqsave(fbc);
                fold(fbc, amount);
                lupos_percpu_counter_unlock_irqrestore(fbc, flags);
                return;
            }
            match this_cpu_try_cmpxchg(counters, count, new as i32) {
                Ok(()) => return,
                Err(found) => count = found,
            }
        }
    }
}

/// For percpu_counter with a big batch, the deviation of its count could be big,
/// and there is requirement to reduce the deviation, like when the counter's batch
/// could be runtime decreased to get a better accuracy, which can be achieved by
/// running this sync function on each CPU.
///
/// # Safety
/// `fbc` is initialized.
#[no_mangle]
pub unsafe extern "C" fn percpu_counter_sync(fbc: *mut Counter) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let flags = lupos_percpu_counter_lock_irqsave(fbc);
        fold(fbc, 0);
        lupos_percpu_counter_unlock_irqrestore(fbc, flags);
    }
}

/// Add up all the per-cpu counts, return the result. This is a more accurate but
/// much slower version of percpu_counter_read_positive().
///
/// We use the cpu mask of (cpu_online_mask | cpu_dying_mask) to capture sums from
/// CPUs that are in the process of being taken offline. Dying cpus have been removed
/// from the online mask, but may not have had the hotplug dead notifier called to
/// fold the percpu count back into the global counter sum.
///
/// # Safety
/// `fbc` is initialized.
#[no_mangle]
pub unsafe extern "C" fn __percpu_counter_sum(fbc: *mut Counter) -> i64 {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let flags = lupos_percpu_counter_lock_irqsave(fbc);
        let ret = (*fbc).count.wrapping_add(sum_cpus(fbc));
        lupos_percpu_counter_unlock_irqrestore(fbc, flags);
        ret
    }
}

/// # Safety
/// `fbc` has room for `nr_counters` counters and `key` is a lock class.
#[no_mangle]
pub unsafe extern "C" fn __percpu_counter_init_many(
    fbc: *mut Counter,
    amount: i64,
    gfp: Gfp,
    nr_counters: u32,
    key: *mut c_void,
) -> c_int {
    let nr = nr_counters as usize;

    // SAFETY: Guaranteed by the caller. Each counter gets one of the new integers.
    unsafe {
        let counters = lupos_percpu_counter_alloc(nr * size_of::<i32>(), gfp);
        if counters.is_null() {
            (*fbc).counters = null_mut();
            return -ENOMEM;
        }

        for i in 0..nr {
            let fbc = fbc.add(i);

            lupos_percpu_counter_lock_init(fbc, key);
            let list = node(fbc);
            (*list).next = list;
            (*list).prev = list;
            (*fbc).count = amount;
            (*fbc).counters = counters.wrapping_add(i);
            #[cfg(CONFIG_DEBUG_OBJECTS_PERCPU_COUNTER)]
            lupos_percpu_counter_debug(fbc, true);
        }

        let flags = lupos_percpu_counters_lock();
        for i in 0..nr {
            list_add(node(fbc.add(i)), &raw mut lupos_percpu_counters);
        }
        lupos_percpu_counters_unlock(flags);
    }
    0
}

/// # Safety
/// `fbc` is null, or has `nr_counters` counters that were initialized together and
/// are not in use.
#[no_mangle]
pub unsafe extern "C" fn percpu_counter_destroy_many(fbc: *mut Counter, nr_counters: u32) {
    let nr = nr_counters as usize;

    if warn_on_once!(fbc.is_null()) {
        return;
    }

    // SAFETY: Guaranteed by the caller.
    unsafe {
        if (*fbc).counters.is_null() {
            return;
        }

        #[cfg(CONFIG_DEBUG_OBJECTS_PERCPU_COUNTER)]
        for i in 0..nr {
            lupos_percpu_counter_debug(fbc.add(i), false);
        }

        let flags = lupos_percpu_counters_lock();
        for i in 0..nr {
            list_del(node(fbc.add(i)));
        }
        lupos_percpu_counters_unlock(flags);

        free_percpu((*fbc).counters.cast());

        for i in 0..nr {
            (*fbc.add(i)).counters = null_mut();
        }
    }
}

/// A CPU came online: choose the batch for the new number of CPUs.
#[no_mangle]
pub extern "C" fn lupos_percpu_counter_compute_batch(_cpu: c_uint) -> c_int {
    // SAFETY: CPU hotplug serializes the writers, and any value is good for readers.
    unsafe {
        (&raw mut percpu_counter_batch).write_volatile((num_online() as c_int * 2).max(32));
    }
    0
}

/// Move the counts of a CPU that went offline into the totals.
#[no_mangle]
pub extern "C" fn lupos_percpu_counter_cpu_dead(cpu: c_uint) -> c_int {
    lupos_percpu_counter_compute_batch(cpu);

    // SAFETY: The lock protects the list, whose counters are all initialized.
    unsafe {
        let flags = lupos_percpu_counters_lock();
        let head = &raw mut lupos_percpu_counters;
        let mut pos = (*head).next;

        while pos != head {
            let fbc = pos
                .wrapping_byte_sub(core::mem::offset_of!(Counter, list))
                .cast::<Counter>();

            lupos_percpu_counter_lock(fbc);
            let pcount = per_cpu_ptr((*fbc).counters, cpu);
            (*fbc).count = (*fbc).count.wrapping_add(i64::from(*pcount));
            *pcount = 0;
            lupos_percpu_counter_unlock(fbc);
            pos = (*pos).next;
        }
        lupos_percpu_counters_unlock(flags);
    }
    0
}

/// `batch * num_online_cpus()`: how much the total may be wrong.
fn error(batch: i32) -> i64 {
    // The product is an `unsigned int` in C.
    i64::from((batch as u32).wrapping_mul(num_online()))
}

/// Compare counter against given value.
/// Return 1 if greater, 0 if equal and -1 if less
///
/// # Safety
/// `fbc` is initialized.
#[no_mangle]
pub unsafe extern "C" fn __percpu_counter_compare(
    fbc: *mut Counter,
    rhs: i64,
    batch: i32,
) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let mut count = (&raw const (*fbc).count).read_volatile();

        // Check to see if rough count will be sufficient for comparison
        if count.wrapping_sub(rhs).wrapping_abs() <= error(batch) {
            // Need to use precise count
            count = __percpu_counter_sum(fbc);
        } else if count <= rhs {
            return -1;
        }
        match count.cmp(&rhs) {
            Ordering::Greater => 1,
            Ordering::Less => -1,
            Ordering::Equal => 0,
        }
    }
}

/// Compare counter, and add amount if total is: less than or equal to limit if
/// amount is positive, or greater than or equal to limit if amount is negative.
/// Return true if amount is added, or false if total would be beyond the limit.
///
/// Negative limit is allowed, but unusual.
/// When negative amounts (subs) are given to percpu_counter_limited_add(), the limit
/// would most naturally be 0 - but other limits are also allowed.
///
/// Overflow beyond S64_MAX is not allowed for: counter, limit and amount are all
/// assumed to be sane (far from S64_MIN and S64_MAX).
///
/// # Safety
/// `fbc` is initialized.
#[no_mangle]
pub unsafe extern "C" fn __percpu_counter_limited_add(
    fbc: *mut Counter,
    limit: i64,
    amount: i64,
    batch: i32,
) -> bool {
    if amount == 0 {
        return true;
    }

    // SAFETY: Guaranteed by the caller. This task stays on its CPU while interrupts
    // are disabled.
    unsafe {
        let flags = lupos_percpu_counter_irq_save();
        let unknown = error(batch);
        let local = i64::from(this_cpu_read((*fbc).counters));
        let rough = (&raw const (*fbc).count).read_volatile();

        // Skip taking the lock when safe
        if local.wrapping_add(amount).wrapping_abs() <= i64::from(batch)
            && ((amount > 0 && rough.wrapping_add(unknown) <= limit)
                || (amount < 0 && rough.wrapping_sub(unknown) >= limit))
        {
            this_cpu_add((*fbc).counters, amount as i32);
            lupos_percpu_counter_irq_restore(flags);
            return true;
        }

        lupos_percpu_counter_lock(fbc);
        let good = fits(fbc, limit, amount, unknown);
        if good {
            fold(fbc, amount);
        }
        lupos_percpu_counter_unlock(fbc);
        lupos_percpu_counter_irq_restore(flags);
        good
    }
}

/// Whether the total with `amount` is within the limit.
///
/// # Safety
/// The caller holds the lock of `fbc`.
unsafe fn fits(fbc: *mut Counter, limit: i64, amount: i64, unknown: i64) -> bool {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let count = (*fbc).count.wrapping_add(amount);
        let (low, high) = (count.wrapping_sub(unknown), count.wrapping_add(unknown));

        // Skip percpu_counter_sum() when safe
        if amount > 0 {
            if low > limit {
                return false;
            }
            high <= limit || count.wrapping_add(sum_cpus(fbc)) <= limit
        } else {
            if high < limit {
                return false;
            }
            low >= limit || count.wrapping_add(sum_cpus(fbc)) >= limit
        }
    }
}
