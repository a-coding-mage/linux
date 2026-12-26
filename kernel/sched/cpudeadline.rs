// SPDX-License-Identifier: GPL-2.0-only
//! CPU-deadline heap algorithms backed by configured native bindings.
/*
 *  kernel/sched/cpudeadline.c
 *
 *  Global CPU deadline management
 *
 *  Author: Juri Lelli <j.lelli@sssup.it>
 */

use kernel::bindings::sched_support_native as b;

use b::{
    cpudl, cpumask, kfree, task_struct,
    lupos_support_dl_asym_active as sched_asym_cpucap_active,
    lupos_support_dl_cpu_capacity as arch_scale_cpu_capacity,
    lupos_support_dl_fits_capacity as dl_task_fits_capacity,
    lupos_support_dl_mask_and as cpumask_and,
    lupos_support_dl_mask_clear as cpumask_clear_cpu,
    lupos_support_dl_mask_clear_private as __cpumask_clear_cpu,
    lupos_support_dl_mask_empty as cpumask_empty,
    lupos_support_dl_mask_set as cpumask_set_cpu,
    lupos_support_dl_mask_set_private as __cpumask_set_cpu,
    lupos_support_dl_mask_test as cpumask_test_cpu,
    lupos_support_dl_task_cpu as task_cpu,
    lupos_support_dl_time_before as dl_time_before,
    LUPOS_SUPPORT_ENOMEM as ENOMEM,
    LUPOS_SUPPORT_IDX_INVALID as IDX_INVALID,
};
use core::ptr::addr_of;
use kernel::ffi::{c_int, c_uint, c_ulong, c_void};

#[inline]
fn parent(i: c_int) -> c_int {
    i.wrapping_sub(1) >> 1
}

#[inline]
fn left_child(i: c_int) -> c_int {
    (i << 1).wrapping_add(1)
}

#[inline]
fn right_child(i: c_int) -> c_int {
    (i << 1).wrapping_add(2)
}

unsafe fn cpudl_heapify_down(cp: *mut cpudl, mut idx: c_int) {
    // SAFETY: The caller holds cp->lock and supplies the native heap's valid
    // allocation, indices, and CPU-to-index map, including its removal case.
    unsafe {
        let mut l: c_int;
        let mut r: c_int;
        let mut largest: c_int;

        let orig_cpu = (*(*cp).elements.add(idx as usize)).cpu;
        let orig_dl = (*(*cp).elements.add(idx as usize)).dl;

        if left_child(idx) >= (*cp).size {
            return;
        }

        /* adapted from lib/prio_heap.c */
        loop {
            let mut largest_dl: u64;

            l = left_child(idx);
            r = right_child(idx);
            largest = idx;
            largest_dl = orig_dl;

            if l < (*cp).size && dl_time_before(orig_dl, (*(*cp).elements.add(l as usize)).dl) {
                largest = l;
                largest_dl = (*(*cp).elements.add(l as usize)).dl;
            }
            if r < (*cp).size && dl_time_before(largest_dl, (*(*cp).elements.add(r as usize)).dl) {
                largest = r;
            }

            if largest == idx {
                break;
            }

            /* pull largest child onto idx */
            (*(*cp).elements.add(idx as usize)).cpu = (*(*cp).elements.add(largest as usize)).cpu;
            (*(*cp).elements.add(idx as usize)).dl = (*(*cp).elements.add(largest as usize)).dl;
            let cpu = (*(*cp).elements.add(idx as usize)).cpu;
            (*(*cp).elements.add(cpu as usize)).idx = idx;
            idx = largest;
        }
        /* actual push down of saved original values orig_* */
        (*(*cp).elements.add(idx as usize)).cpu = orig_cpu;
        (*(*cp).elements.add(idx as usize)).dl = orig_dl;
        (*(*cp).elements.add(orig_cpu as usize)).idx = idx;
    }
}

unsafe fn cpudl_heapify_up(cp: *mut cpudl, mut idx: c_int) {
    // SAFETY: The caller holds cp->lock and provides a valid heap entry and
    // native CPU-to-index map. Parent indices remain within the allocation.
    unsafe {
        let mut p: c_int;
        let orig_cpu = (*(*cp).elements.add(idx as usize)).cpu;
        let orig_dl = (*(*cp).elements.add(idx as usize)).dl;

        if idx == 0 {
            return;
        }

        loop {
            p = parent(idx);
            if dl_time_before(orig_dl, (*(*cp).elements.add(p as usize)).dl) {
                break;
            }
            /* pull parent onto idx */
            (*(*cp).elements.add(idx as usize)).cpu = (*(*cp).elements.add(p as usize)).cpu;
            (*(*cp).elements.add(idx as usize)).dl = (*(*cp).elements.add(p as usize)).dl;
            let cpu = (*(*cp).elements.add(idx as usize)).cpu;
            (*(*cp).elements.add(cpu as usize)).idx = idx;
            idx = p;
            if idx == 0 {
                break;
            }
        }
        /* actual push up of saved original values orig_* */
        (*(*cp).elements.add(idx as usize)).cpu = orig_cpu;
        (*(*cp).elements.add(idx as usize)).dl = orig_dl;
        (*(*cp).elements.add(orig_cpu as usize)).idx = idx;
    }
}

unsafe fn cpudl_heapify(cp: *mut cpudl, idx: c_int) {
    // SAFETY: The caller supplies the locked native heap and the same valid
    // allocation/index preconditions needed by either heapify direction.
    unsafe {
        if idx > 0 && dl_time_before((*(*cp).elements.add(parent(idx) as usize)).dl, (*(*cp).elements.add(idx as usize)).dl) {
            cpudl_heapify_up(cp, idx);
        } else {
            cpudl_heapify_down(cp, idx);
        }
    }
}

#[inline]
unsafe fn cpudl_maximum(cp: *mut cpudl) -> c_int {
    // SAFETY: The caller maintains the live native heap allocation and the
    // scheduler synchronization required for its root access.
    unsafe { (*(*cp).elements).cpu }
}

/*
 * cpudl_find - find the best (later-dl) CPU in the system
 * @cp: the cpudl max-heap context
 * @p: the task
 * @later_mask: a mask to fill in with the selected CPUs (or NULL)
 *
 * Returns: int - CPUs were found
 */
/// Finds eligible CPUs whose deadlines are later than the task's deadline.
///
/// # Safety
///
/// `cp` and `p` must be live native scheduler objects with valid heap storage.
/// `later_mask` must be null or writable for the configured mask size. The
/// caller must maintain the native search's lifetime and synchronization
/// requirements, including its heap-root and capacity-fallback preconditions.
#[no_mangle]
pub unsafe extern "C" fn cpudl_find(cp: *mut cpudl, p: *mut task_struct, later_mask: *mut cpumask) -> c_int {
    // SAFETY: The caller supplies live scheduler objects and any destination
    // mask under the native search contract. The original filtering, fallback,
    // and heap-root access order are retained without Rust reference borrows.
    unsafe {
        let dl_se = addr_of!((*p).dl);
        if !later_mask.is_null()
            && cpumask_and(
                later_mask,
                b::lupos_support_dl_free_cpus(cp),
                addr_of!((*p).cpus_mask),
            )
        {
            let mut max_cap: c_ulong = 0;
            let mut max_cpu: c_int = -1;
            if !sched_asym_cpucap_active() { return 1; }
            let mut cpu = b::lupos_support_dl_mask_first(later_mask);
            while cpu < b::lupos_support_dl_mask_limit() {
                if !dl_task_fits_capacity(p, cpu) {
                    cpumask_clear_cpu(cpu, later_mask);
                    let cap = arch_scale_cpu_capacity(cpu);
                    if cap > max_cap || (cpu as c_uint == task_cpu(p) && cap == max_cap) {
                        max_cap = cap;
                        max_cpu = cpu;
                    }
                }
                cpu = b::lupos_support_dl_mask_next(cpu, later_mask);
            }
            if cpumask_empty(later_mask) { cpumask_set_cpu(max_cpu, later_mask); }
            1
        } else {
            let best_cpu = cpudl_maximum(cp);
            b::lupos_support_dl_warn_find_cpu(best_cpu);
            if cpumask_test_cpu(best_cpu, addr_of!((*p).cpus_mask)) && dl_time_before((*dl_se).deadline, (*(*cp).elements).dl) {
                if !later_mask.is_null() { cpumask_set_cpu(best_cpu, later_mask); }
                1
            } else { 0 }
        }
    }
}

/*
 * cpudl_clear - remove a CPU from the cpudl max-heap
 * @cp: the cpudl max-heap context
 * @cpu: the target CPU
 * @online: the online state of the deadline runqueue
 *
 * Notes: assumes cpu_rq(cpu)->lock is locked
 *
 * Returns: (void)
 */
/// Removes a CPU from the deadline heap and updates its free-CPU bit.
///
/// # Safety
///
/// `cp` must be initialized and live and `cpu` must be a valid CPU index in
/// its allocated native map. The caller must hold `cpu_rq(cpu)->lock` and
/// satisfy the native heap invariants, including last-element removal.
#[no_mangle]
pub unsafe extern "C" fn cpudl_clear(cp: *mut cpudl, cpu: c_int, online: bool) {
    // SAFETY: The caller maintains the initialized heap, valid CPU and
    // runqueue lock. The native heap lock encloses the update and mask change.
    unsafe {
        b::lupos_support_dl_warn_clear_cpu(cpu);
        let flags = b::lupos_support_dl_clear_lock(cp);
        let old_idx = (*(*cp).elements.add(cpu as usize)).idx;
        if old_idx != IDX_INVALID {
            let new_cpu = (*(*cp).elements.add((*cp).size.wrapping_sub(1) as usize)).cpu;
            (*(*cp).elements.add(old_idx as usize)).dl = (*(*cp).elements.add((*cp).size.wrapping_sub(1) as usize)).dl;
            (*(*cp).elements.add(old_idx as usize)).cpu = new_cpu;
            (*cp).size = (*cp).size.wrapping_sub(1);
            (*(*cp).elements.add(new_cpu as usize)).idx = old_idx;
            (*(*cp).elements.add(cpu as usize)).idx = IDX_INVALID;
            cpudl_heapify(cp, old_idx);
        }
        if b::lupos_support_dl_likely_online(online) {
            __cpumask_set_cpu(cpu, b::lupos_support_dl_free_cpus(cp));
        } else {
            __cpumask_clear_cpu(cpu, b::lupos_support_dl_free_cpus(cp));
        }
        b::lupos_support_dl_clear_unlock(cp, flags);
    }
}

/* cpudl_set - update the cpudl max-heap */
/// Inserts or updates a CPU's earliest deadline in the heap.
///
/// # Safety
///
/// `cp` must be initialized and live, `cpu` must index its native CPU map, and
/// the heap must have room for a previously absent CPU. The caller must hold
/// `cpu_rq(cpu)->lock` and preserve the native heap and deadline invariants.
#[no_mangle]
pub unsafe extern "C" fn cpudl_set(cp: *mut cpudl, cpu: c_int, dl: u64) {
    // SAFETY: The caller maintains the initialized heap, capacity, indices,
    // and runqueue lock. The native heap lock encloses each update path.
    unsafe {
        b::lupos_support_dl_warn_set_cpu(cpu);
        let flags = b::lupos_support_dl_set_lock(cp);
        let old_idx = (*(*cp).elements.add(cpu as usize)).idx;
        if old_idx == IDX_INVALID {
            let new_idx = (*cp).size;
            (*cp).size = new_idx.wrapping_add(1);
            (*(*cp).elements.add(new_idx as usize)).dl = dl;
            (*(*cp).elements.add(new_idx as usize)).cpu = cpu;
            (*(*cp).elements.add(cpu as usize)).idx = new_idx;
            cpudl_heapify_up(cp, new_idx);
            __cpumask_clear_cpu(cpu, b::lupos_support_dl_free_cpus(cp));
        } else {
            (*(*cp).elements.add(old_idx as usize)).dl = dl;
            cpudl_heapify(cp, old_idx);
        }
        b::lupos_support_dl_set_unlock(cp, flags);
    }
}

/* cpudl_init - initialize the cpudl structure */
/// Initializes deadline-heap storage, unwinding allocations on failure.
///
/// # Safety
///
/// `cp` must point to writable native storage that is not concurrently used
/// or already initialized. The caller must permit GFP_KERNEL allocation.
#[no_mangle]
pub unsafe extern "C" fn cpudl_init(cp: *mut cpudl) -> c_int {
    // SAFETY: The caller supplies unused writable storage and allocation
    // context. Failure releases the allocation obtained by this initializer.
    unsafe {
        b::lupos_support_dl_lock_init(cp);
        (*cp).size = 0;
        (*cp).elements = b::lupos_support_dl_alloc_elements();
        if (*cp).elements.is_null() { return -ENOMEM; }
        if !b::lupos_support_dl_alloc_mask(cp) {
            kfree((*cp).elements.cast::<c_void>());
            return -ENOMEM;
        }
        let mut cpu = b::lupos_support_dl_possible_first();
        while cpu < b::lupos_support_dl_possible_limit() {
            (*(*cp).elements.add(cpu as usize)).idx = IDX_INVALID;
            cpu = b::lupos_support_dl_possible_next(cpu);
        }
        0
    }
}

/* cpudl_cleanup - clean up the cpudl structure */
/// Releases successfully initialized deadline-heap storage.
///
/// # Safety
///
/// `cp` must have completed [`cpudl_init`] successfully, must not have been
/// cleaned up already, and must no longer be accessible to concurrent users.
#[no_mangle]
pub unsafe extern "C" fn cpudl_cleanup(cp: *mut cpudl) {
    // SAFETY: The caller has ended all uses and transfers the initialized
    // allocations for their matching native release operations.
    unsafe {
        b::lupos_support_dl_free_mask(cp);
        kfree((*cp).elements.cast::<c_void>());
    }
}

// SOURCE-COMMIT: d482bb509b7d065808de40ce78b5bca39f40b783
