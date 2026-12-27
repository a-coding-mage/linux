// SPDX-License-Identifier: GPL-2.0-only

use core::ffi::{c_int, c_uint, c_void};
use core::ptr::null_mut;
use core::sync::atomic::Ordering::{Acquire, Relaxed, Release, SeqCst};
use core::sync::atomic::{AtomicI32, AtomicPtr};

use crate::barrier::smp_mb;
use crate::layout::{
    list_head, lock_class_key, percpu_rw_semaphore, rcu_sync, rcuwait, task_struct,
    wait_queue_entry, wait_queue_head,
};
use crate::list::{list_add_tail, list_del_init, ListHead};
use crate::percpu::{per_cpu_ptr, possible_cpus, this_cpu_add};

const ENOMEM: c_int = 12;

const TASK_RUNNING: c_uint = 0;
const TASK_UNINTERRUPTIBLE: c_uint = 0x2;
/// `TASK_INTERRUPTIBLE | TASK_UNINTERRUPTIBLE`.
const TASK_NORMAL: c_uint = 0x3;
const TASK_FREEZABLE: c_uint = 0x2000;

const WQ_FLAG_EXCLUSIVE: c_uint = 0x01;
/// The entry is that of a reader.
const WQ_FLAG_CUSTOM: c_uint = 0x04;

type Sem = percpu_rw_semaphore;

// The locks inside a wait queue have empty structures without lockdep.
#[allow(improper_ctypes)]
extern "C" {
    fn rcu_sync_init(rsp: *mut rcu_sync);
    fn rcu_sync_enter(rsp: *mut rcu_sync);
    fn rcu_sync_exit(rsp: *mut rcu_sync);
    fn rcu_sync_dtor(rsp: *mut rcu_sync);
    fn free_percpu(p: *mut c_void);
    fn rcuwait_wake_up(w: *mut rcuwait) -> c_int;
    fn schedule();
    fn __wake_up(
        wq: *mut wait_queue_head,
        mode: c_uint,
        nr_exclusive: c_int,
        key: *mut c_void,
    ) -> c_int;

    // The allocator, the lock, the state of the tasks and the tracepoints, in
    // percpu-rwsem_helpers.c.
    fn lupos_pcpu_rwsem_alloc() -> *mut c_uint;
    fn lupos_pcpu_rwsem_init_wait(sem: *mut Sem);
    fn lupos_pcpu_rwsem_might_sleep();
    fn lupos_pcpu_rwsem_preempt_disable();
    fn lupos_pcpu_rwsem_preempt_enable();
    fn lupos_pcpu_rwsem_lock(sem: *mut Sem);
    fn lupos_pcpu_rwsem_unlock(sem: *mut Sem);
    fn lupos_pcpu_rwsem_current() -> *mut task_struct;
    fn lupos_pcpu_rwsem_set_state(state: c_uint);
    fn lupos_pcpu_rwsem_get_task(task: *mut task_struct);
    fn lupos_pcpu_rwsem_wake_put(task: *mut task_struct);
    fn lupos_pcpu_rwsem_wait_for_readers(sem: *mut Sem);
    fn lupos_pcpu_rwsem_wait_begin(sem: *mut Sem, reader: bool);
    fn lupos_pcpu_rwsem_wait_end(sem: *mut Sem);
    fn lupos_pcpu_rwsem_trace_write(sem: *mut Sem);
    fn lupos_pcpu_rwsem_trace_read(sem: *mut Sem);
}

/// `sem->block`.
///
/// # Safety
/// `sem` is valid.
#[inline(always)]
unsafe fn block<'a>(sem: *mut Sem) -> &'a AtomicI32 {
    // SAFETY: Guaranteed by the caller.
    unsafe { AtomicI32::from_ptr((&raw mut (*sem).block).cast()) }
}

/// Initialize a semaphore.
///
/// # Safety
/// `sem` may be written.
#[no_mangle]
pub unsafe extern "C" fn __percpu_init_rwsem(
    sem: *mut Sem,
    _name: *const c_void,
    _key: *mut lock_class_key,
) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        (*sem).read_count = lupos_pcpu_rwsem_alloc();
        if (*sem).read_count.is_null() {
            return -ENOMEM;
        }

        rcu_sync_init(&raw mut (*sem).rss);
        (*sem).writer.task = null_mut();
        lupos_pcpu_rwsem_init_wait(sem);
        block(sem).store(0, Relaxed);
    }
    0
}

/// Free what a semaphore has.
///
/// # Safety
/// `sem` is initialized or zeroed, and no one uses it any more.
#[no_mangle]
pub unsafe extern "C" fn percpu_free_rwsem(sem: *mut Sem) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        // XXX: temporary kludge. The error path in alloc_super()
        // assumes that percpu_free_rwsem() is safe after kzalloc().
        if (*sem).read_count.is_null() {
            return;
        }

        rcu_sync_dtor(&raw mut (*sem).rss);
        free_percpu((*sem).read_count.cast());
        (*sem).read_count = null_mut(); // catch use after free bugs
    }
}

/// `__percpu_down_read_trylock()`.
///
/// # Safety
/// `sem` is valid and preemption is disabled.
#[inline(always)]
unsafe fn down_read_trylock(sem: *mut Sem) -> bool {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        this_cpu_add((*sem).read_count.cast(), 1);

        // Due to having preemption disabled the decrement happens on
        // the same CPU as the increment, avoiding the
        // increment-on-one-CPU-and-decrement-on-another problem.
        //
        // If the reader misses the writer's assignment of sem->block, then the
        // writer is guaranteed to see the reader's increment.
        //
        // Conversely, any readers that increment their sem->read_count after
        // the writer looks are guaranteed to see the sem->block value, which
        // in turn means that they are guaranteed to immediately decrement
        // their sem->read_count, so that it doesn't matter that the writer
        // missed them.
        smp_mb(); // A matches D

        // If !sem->block the critical section starts here, matched by the
        // release in percpu_up_write().
        if block(sem).load(Acquire) == 0 {
            return true;
        }

        this_cpu_add((*sem).read_count.cast(), -1);

        // Prod writer to re-evaluate readers_active_check()
        rcuwait_wake_up(&raw mut (*sem).writer);
    }
    false
}

/// `__percpu_down_write_trylock()`.
///
/// # Safety
/// `sem` is valid.
#[inline(always)]
unsafe fn down_write_trylock(sem: *mut Sem) -> bool {
    // SAFETY: Guaranteed by the caller.
    let block = unsafe { block(sem) };

    block.load(Relaxed) == 0 && block.swap(1, SeqCst) == 0
}

/// `__percpu_rwsem_trylock()`.
///
/// # Safety
/// `sem` is valid.
unsafe fn trylock(sem: *mut Sem, reader: bool) -> bool {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if !reader {
            return down_write_trylock(sem);
        }
        lupos_pcpu_rwsem_preempt_disable();
        let ret = down_read_trylock(sem);
        lupos_pcpu_rwsem_preempt_enable();
        ret
    }
}

/// `wq_entry->private`, which the waiter reads without the lock.
///
/// # Safety
/// `entry` is valid.
#[inline(always)]
unsafe fn waiting_task<'a>(entry: *mut wait_queue_entry) -> &'a AtomicPtr<c_void> {
    // SAFETY: Guaranteed by the caller.
    unsafe { AtomicPtr::from_ptr(&raw mut (*entry).private) }
}

/// `percpu_rwsem_wake_function()`.
///
/// The return value of wait_queue_entry::func means:
///
///  <0 - error, wakeup is terminated and the error is returned
///   0 - no wakeup, a next waiter is tried
///  >0 - woken, if EXCLUSIVE, counted towards @nr_exclusive.
///
/// We use EXCLUSIVE for both readers and writers to preserve FIFO order,
/// and play games with the return value to allow waking multiple readers.
///
/// Specifically, we wake readers until we've woken a single writer, or until a
/// trylock fails.
unsafe extern "C" fn wake_function(
    entry: *mut wait_queue_entry,
    _mode: c_uint,
    _wake_flags: c_int,
    key: *mut c_void,
) -> c_int {
    // SAFETY: The caller holds the lock of the wait queue, and `key` is the semaphore. The
    // entry stays valid until its task is null.
    unsafe {
        let reader = (*entry).flags & WQ_FLAG_CUSTOM != 0;

        // concurrent against percpu_down_write(), can get stolen
        if !trylock(key.cast(), reader) {
            return 1;
        }

        let task = (*entry).private.cast::<task_struct>();
        lupos_pcpu_rwsem_get_task(task);
        list_del_init((&raw mut (*entry).entry).cast::<ListHead>());
        waiting_task(entry).store(null_mut(), Release);

        lupos_pcpu_rwsem_wake_put(task);

        c_int::from(!reader) // wake (readers until) 1 writer
    }
}

/// `percpu_rwsem_wait()`.
///
/// # Safety
/// `sem` is valid and the caller may sleep.
#[link_section = ".sched.text"]
unsafe fn wait(sem: *mut Sem, reader: bool, freeze: bool) {
    // SAFETY: Guaranteed by the caller. The entry leaves the queue before it goes away.
    unsafe {
        let mut entry = wait_queue_entry {
            flags: 0,
            private: lupos_pcpu_rwsem_current().cast(),
            func: Some(wake_function),
            entry: list_head {
                next: null_mut(),
                prev: null_mut(),
            },
        };
        let entry = &raw mut entry;

        lupos_pcpu_rwsem_lock(sem);
        // Serialize against the wakeup in percpu_up_write(), if we fail
        // the trylock, the wakeup must see us on the list.
        let wait = !trylock(sem, reader);
        if wait {
            (*entry).flags |= WQ_FLAG_EXCLUSIVE | if reader { WQ_FLAG_CUSTOM } else { 0 };
            list_add_tail(
                (&raw mut (*entry).entry).cast(),
                (&raw mut (*sem).waiters.head).cast(),
            );
        }
        lupos_pcpu_rwsem_unlock(sem);

        while wait {
            lupos_pcpu_rwsem_set_state(
                TASK_UNINTERRUPTIBLE | if freeze { TASK_FREEZABLE } else { 0 },
            );
            if waiting_task(entry).load(Acquire).is_null() {
                break;
            }
            schedule();
        }
        lupos_pcpu_rwsem_set_state(TASK_RUNNING);
    }
}

/// The slow path for readers.
///
/// # Safety
/// `sem` is valid, preemption is disabled, and unless `try_only` the caller may sleep.
#[no_mangle]
#[link_section = ".sched.text"]
pub unsafe extern "C" fn __percpu_down_read(sem: *mut Sem, try_only: bool, freeze: bool) -> bool {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if down_read_trylock(sem) {
            return true;
        }

        if try_only {
            return false;
        }

        lupos_pcpu_rwsem_wait_begin(sem, true);
        lupos_pcpu_rwsem_preempt_enable();
        wait(sem, true, freeze);
        lupos_pcpu_rwsem_preempt_disable();
        lupos_pcpu_rwsem_wait_end(sem);
    }
    true
}

/// `per_cpu_sum(*sem->read_count)`.
///
/// # Safety
/// `sem` is valid.
unsafe fn readers(sem: *mut Sem) -> c_uint {
    possible_cpus().fold(0, |sum, cpu| {
        // SAFETY: Guaranteed by the caller. Other CPUs change their count at any time.
        let count = unsafe { per_cpu_ptr((*sem).read_count, cpu).read_volatile() };
        sum.wrapping_add(count)
    })
}

/// Whether there are readers and no writer.
///
/// # Safety
/// `sem` is valid.
#[no_mangle]
pub unsafe extern "C" fn percpu_is_read_locked(sem: *mut Sem) -> bool {
    // SAFETY: Guaranteed by the caller.
    unsafe { readers(sem) != 0 && block(sem).load(Relaxed) == 0 }
}

/// `readers_active_check()`, for the loop in percpu-rwsem_helpers.c.
///
/// Return true if the modular sum of the sem->read_count per-CPU variable is
/// zero.  If this sum is zero, then it is stable due to the fact that if any
/// newly arriving readers increment a given counter, they will immediately
/// decrement that same counter.
///
/// Assumes sem->block is set.
///
/// # Safety
/// `sem` is valid.
#[no_mangle]
pub(crate) unsafe extern "C" fn lupos_pcpu_rwsem_no_readers(sem: *mut Sem) -> bool {
    // SAFETY: Guaranteed by the caller.
    if unsafe { readers(sem) } != 0 {
        return false;
    }

    // If we observed the decrement; ensure we see the entire critical
    // section.
    smp_mb(); // C matches B

    true
}

/// Lock for writing.
///
/// # Safety
/// `sem` is valid and the caller may sleep.
#[no_mangle]
#[link_section = ".sched.text"]
pub unsafe extern "C" fn percpu_down_write(sem: *mut Sem) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        lupos_pcpu_rwsem_might_sleep();

        // Notify readers to take the slow path.
        rcu_sync_enter(&raw mut (*sem).rss);

        // Try set sem->block; this provides writer-writer exclusion.
        // Having sem->block set makes new readers block.
        let contended = !down_write_trylock(sem);
        if contended {
            lupos_pcpu_rwsem_wait_begin(sem, false);
            wait(sem, false, false);
        }

        // The full barrier of down_write_trylock() on success -- D matches A
        //
        // If they don't see our store of sem->block, then we are guaranteed to
        // see their sem->read_count increment, and therefore will wait for
        // them.

        // Wait for all active readers to complete.
        lupos_pcpu_rwsem_wait_for_readers(sem);
        if contended {
            lupos_pcpu_rwsem_wait_end(sem);
        }
    }
}

/// Unlock after writing.
///
/// # Safety
/// The caller has locked `sem` with `percpu_down_write()`.
#[no_mangle]
pub unsafe extern "C" fn percpu_up_write(sem: *mut Sem) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        lupos_pcpu_rwsem_trace_write(sem);

        // Signal the writer is done, no fast path yet.
        //
        // One reason that we cannot just immediately flip to readers_fast is
        // that new readers might fail to see the results of this writer's
        // critical section.
        //
        // Therefore we force it through the slow path which guarantees an
        // acquire and thereby guarantees the critical section's consistency.
        block(sem).store(0, Release);

        // Prod any pending reader/writer to make progress.
        __wake_up(&raw mut (*sem).waiters, TASK_NORMAL, 1, sem.cast());

        // Once this completes (at least one RCU-sched grace period hence) the
        // reader fast path will be available again. Safe to use outside the
        // exclusive write lock because its counting.
        rcu_sync_exit(&raw mut (*sem).rss);
    }
}

/// The slow path to unlock after reading.
///
/// # Safety
/// The caller has locked `sem` for reading, and preemption is disabled.
#[no_mangle]
pub unsafe extern "C" fn __percpu_up_read(sem: *mut Sem) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        // After percpu_up_write() completes, rcu_sync_is_idle() can still
        // return false during the grace period, forcing readers into this
        // slowpath. Only trace when a writer is actually waiting for
        // readers to drain.
        lupos_pcpu_rwsem_trace_read(sem);

        // slowpath; reader will only ever wake a single blocked
        // writer.
        smp_mb(); // B matches C

        // In other words, if they see our decrement (presumably to
        // aggregate zero, as that is the only time it matters) they
        // will also see our critical section.
        this_cpu_add((*sem).read_count.cast(), -1);
        rcuwait_wake_up(&raw mut (*sem).writer);
    }
}
