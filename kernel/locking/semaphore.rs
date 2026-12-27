// SPDX-License-Identifier: GPL-2.0-only
/*
 * Copyright (c) 2008 Intel Corporation
 * Author: Matthew Wilcox <willy@linux.intel.com>
 *
 * This file implements counting semaphores.
 * A counting semaphore may be acquired 'n' times before sleeping.
 * See mutex.c for single-acquisition sleeping locks which enforce
 * rules which allow code to be debugged more easily.
 */

/*
 * Some notes on the implementation:
 *
 * The spinlock controls access to the other members of the semaphore.
 * down_trylock() and up() can be called from interrupt context, so we
 * have to disable interrupts when taking the lock.  It turns out various
 * parts of the kernel expect to be able to use down() on a semaphore in
 * interrupt context when they know it will succeed, so we have to use
 * irqsave variants for down(), down_interruptible() and down_killable()
 * too.
 *
 * The ->count variable represents how many more tasks can acquire this
 * semaphore.  If it's zero, there may be waiters.
 */

use core::ffi::{c_int, c_long, c_uint, c_ulong};
use core::mem::MaybeUninit;
use core::ptr::null_mut;

use crate::layout::{semaphore, task_struct};
use crate::list::{list_add_tail, list_del, list_empty, ListHead};

const EINTR: c_int = 4;
const ETIME: c_int = 62;

const TASK_INTERRUPTIBLE: c_uint = 0x1;
const TASK_UNINTERRUPTIBLE: c_uint = 0x2;
/// `TASK_WAKEKILL | TASK_UNINTERRUPTIBLE`.
const TASK_KILLABLE: c_uint = 0x102;

const MAX_SCHEDULE_TIMEOUT: c_long = c_long::MAX;

/// `struct semaphore_waiter`, on the stack of the task that waits.
#[repr(C)]
struct Waiter {
    /// The first field, so that an entry of the list is the waiter.
    list: ListHead,
    task: *mut task_struct,
    up: bool,
}

// The locks inside a semaphore have empty structures without lockdep.
#[allow(improper_ctypes)]
extern "C" {
    fn schedule_timeout(timeout: c_long) -> c_long;

    // The lock, the state of the task, the tracepoints and the record for the hung task
    // detector, in semaphore_helpers.c.
    fn lupos_semaphore_might_sleep();
    fn lupos_semaphore_lock(sem: *mut semaphore) -> usize;
    fn lupos_semaphore_unlock(sem: *mut semaphore, flags: usize);
    fn lupos_semaphore_unlock_wake(sem: *mut semaphore, flags: usize, task: *mut task_struct);
    fn lupos_semaphore_unlock_irq(sem: *mut semaphore);
    fn lupos_semaphore_lock_irq(sem: *mut semaphore);
    fn lupos_semaphore_current() -> *mut task_struct;
    fn lupos_semaphore_signal_pending(state: c_uint) -> bool;
    fn lupos_semaphore_set_state(state: c_uint);
    fn lupos_semaphore_wait_begin(sem: *mut semaphore);
    fn lupos_semaphore_wait_end(sem: *mut semaphore, ret: c_int);
}

/// `hung_task_sem_set_holder()`.
///
/// # Safety
/// `sem` is valid.
#[inline(always)]
unsafe fn set_holder(sem: *mut semaphore) {
    #[cfg(CONFIG_DETECT_HUNG_TASK_BLOCKER)]
    // SAFETY: Guaranteed by the caller.
    unsafe {
        (&raw mut (*sem).last_holder).write_volatile(lupos_semaphore_current() as _);
    }
    #[cfg(not(CONFIG_DETECT_HUNG_TASK_BLOCKER))]
    let _ = sem;
}

/// `hung_task_sem_clear_if_holder()`.
///
/// # Safety
/// `sem` is valid.
#[inline(always)]
unsafe fn clear_if_holder(sem: *mut semaphore) {
    #[cfg(CONFIG_DETECT_HUNG_TASK_BLOCKER)]
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let holder = &raw mut (*sem).last_holder;
        if holder.read_volatile() == lupos_semaphore_current() as _ {
            holder.write_volatile(0);
        }
    }
    #[cfg(not(CONFIG_DETECT_HUNG_TASK_BLOCKER))]
    let _ = sem;
}

/// The task that got the semaphore last, for the hung task detector.
///
/// # Safety
/// `sem` is valid.
#[no_mangle]
pub unsafe extern "C" fn sem_last_holder(sem: *mut semaphore) -> c_ulong {
    #[cfg(CONFIG_DETECT_HUNG_TASK_BLOCKER)]
    // SAFETY: Guaranteed by the caller.
    unsafe {
        (&raw const (*sem).last_holder).read_volatile() as _
    }
    #[cfg(not(CONFIG_DETECT_HUNG_TASK_BLOCKER))]
    {
        let _ = sem;
        0
    }
}

/// `__sem_acquire()`.
///
/// # Safety
/// The caller has locked `sem`, and its count is not 0.
#[inline(always)]
unsafe fn acquire(sem: *mut semaphore) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        (*sem).count = (*sem).count.wrapping_sub(1);
        set_holder(sem);
    }
}

/// Acquire the semaphore, or wait for it.
///
/// # Safety
/// `sem` is valid.
#[inline(always)]
unsafe fn down_common(sem: *mut semaphore, state: c_uint, timeout: c_long) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        lupos_semaphore_might_sleep();
        let flags = lupos_semaphore_lock(sem);
        let mut result = 0;
        if (*sem).count > 0 {
            acquire(sem);
        } else {
            result = wait(sem, state, timeout);
        }
        lupos_semaphore_unlock(sem, flags);
        result
    }
}

/// Acquire the semaphore.
///
/// Acquires the semaphore.  If no more tasks are allowed to acquire the
/// semaphore, calling this function will put the task to sleep until the
/// semaphore is released.
///
/// Use of this function is deprecated, please use down_interruptible() or
/// down_killable() instead.
///
/// # Safety
/// `sem` is valid and the caller may sleep.
#[no_mangle]
#[link_section = ".sched.text"]
pub unsafe extern "C" fn down(sem: *mut semaphore) {
    // SAFETY: Guaranteed by the caller.
    unsafe { down_common(sem, TASK_UNINTERRUPTIBLE, MAX_SCHEDULE_TIMEOUT) };
}

/// Acquire the semaphore unless interrupted.
///
/// If the sleep is interrupted by a signal, this function will return -EINTR.
/// If the semaphore is successfully acquired, this function returns 0.
///
/// # Safety
/// `sem` is valid and the caller may sleep.
#[no_mangle]
#[link_section = ".sched.text"]
pub unsafe extern "C" fn down_interruptible(sem: *mut semaphore) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe { down_common(sem, TASK_INTERRUPTIBLE, MAX_SCHEDULE_TIMEOUT) }
}

/// Acquire the semaphore unless killed.
///
/// If the sleep is interrupted by a fatal signal, this function will return
/// -EINTR.  If the semaphore is successfully acquired, this function returns
/// 0.
///
/// # Safety
/// `sem` is valid and the caller may sleep.
#[no_mangle]
#[link_section = ".sched.text"]
pub unsafe extern "C" fn down_killable(sem: *mut semaphore) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe { down_common(sem, TASK_KILLABLE, MAX_SCHEDULE_TIMEOUT) }
}

/// Acquire the semaphore within a specified time.
///
/// If the semaphore is not released within the specified number of jiffies,
/// this function returns -ETIME.  It returns 0 if the semaphore was acquired.
///
/// # Safety
/// `sem` is valid and the caller may sleep.
#[no_mangle]
#[link_section = ".sched.text"]
pub unsafe extern "C" fn down_timeout(sem: *mut semaphore, timeout: c_long) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe { down_common(sem, TASK_UNINTERRUPTIBLE, timeout) }
}

/// Try to acquire the semaphore, without waiting.
///
/// Returns 0 if the semaphore has been acquired successfully or 1 if it
/// cannot be acquired.
///
/// NOTE: This return value is inverted from both spin_trylock and
/// mutex_trylock!  Be careful about this when converting code.
///
/// Unlike mutex_trylock, this function can be used from interrupt context,
/// and the semaphore can be released by any task or interrupt.
///
/// # Safety
/// `sem` is valid.
#[no_mangle]
#[link_section = ".sched.text"]
pub unsafe extern "C" fn down_trylock(sem: *mut semaphore) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let flags = lupos_semaphore_lock(sem);
        // The count is signed here in the C as well.
        let count = ((*sem).count as c_int).wrapping_sub(1);
        if count >= 0 {
            acquire(sem);
        }
        lupos_semaphore_unlock(sem, flags);
        c_int::from(count < 0)
    }
}

/// Release the semaphore.
///
/// Unlike mutexes, up() may be called from any context and even by tasks which
/// have never called down().
///
/// # Safety
/// `sem` is valid.
#[no_mangle]
#[link_section = ".sched.text"]
pub unsafe extern "C" fn up(sem: *mut semaphore) {
    // SAFETY: Guaranteed by the caller. A waiter stays valid until its `up` is set and the
    // lock released.
    unsafe {
        let flags = lupos_semaphore_lock(sem);

        clear_if_holder(sem);

        let waiter = (*sem).first_waiter.cast::<Waiter>();
        if waiter.is_null() {
            (*sem).count = (*sem).count.wrapping_add(1);
            lupos_semaphore_unlock(sem, flags);
        } else {
            del_waiter(sem, waiter);
            (*waiter).up = true;
            lupos_semaphore_unlock_wake(sem, flags, (*waiter).task);
        }
    }
}

// Functions for the contended case

/// `sem_del_waiter()`.
///
/// # Safety
/// The caller has locked `sem`, and `waiter` waits for it.
#[inline(always)]
unsafe fn del_waiter(sem: *mut semaphore, waiter: *mut Waiter) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let list = &raw mut (*waiter).list;

        if list_empty(list) {
            (*sem).first_waiter = null_mut();
            return;
        }

        if (*sem).first_waiter == waiter.cast() {
            (*sem).first_waiter = (*list).next.cast();
        }
        list_del(list);
    }
}

/// `___down_common()`.
///
/// Because this function is inlined, the 'state' parameter will be
/// constant, and thus optimised away by the compiler.  Likewise the
/// 'timeout' parameter for the cases without timeouts.
///
/// # Safety
/// The caller has locked `sem`.
#[inline(always)]
unsafe fn wait_for_up(sem: *mut semaphore, state: c_uint, mut timeout: c_long) -> c_int {
    let mut waiter = MaybeUninit::<Waiter>::uninit();
    let waiter = waiter.as_mut_ptr();

    // SAFETY: Guaranteed by the caller. The waiter leaves the list before it goes away.
    unsafe {
        let list = &raw mut (*waiter).list;
        let first = (*sem).first_waiter.cast::<Waiter>();
        if first.is_null() {
            (*list).next = list;
            (*list).prev = list;
            (*sem).first_waiter = waiter.cast();
        } else {
            list_add_tail(list, &raw mut (*first).list);
        }
        (*waiter).task = lupos_semaphore_current();
        (*waiter).up = false;

        loop {
            if lupos_semaphore_signal_pending(state) {
                del_waiter(sem, waiter);
                return -EINTR;
            }
            if timeout <= 0 {
                del_waiter(sem, waiter);
                return -ETIME;
            }
            lupos_semaphore_set_state(state);
            lupos_semaphore_unlock_irq(sem);
            timeout = schedule_timeout(timeout);
            lupos_semaphore_lock_irq(sem);
            if (&raw const (*waiter).up).read_volatile() {
                set_holder(sem);
                return 0;
            }
        }
    }
}

/// `__down_common()`.
///
/// # Safety
/// The caller has locked `sem`.
#[inline(never)]
#[link_section = ".sched.text"]
unsafe fn wait(sem: *mut semaphore, state: c_uint, timeout: c_long) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        lupos_semaphore_wait_begin(sem);
        let ret = wait_for_up(sem, state, timeout);
        lupos_semaphore_wait_end(sem, ret);
        ret
    }
}
