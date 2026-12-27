// SPDX-License-Identifier: GPL-2.0+
/*
 * RCU-based infrastructure for lightweight reader-writer locking
 *
 * Copyright (c) 2015, Red Hat, Inc.
 *
 * Author: Oleg Nesterov <oleg@redhat.com>
 */

use core::ffi::c_int;
use core::mem::offset_of;

use crate::layout::{callback_head, rcu_sync};
use crate::warn::warn_on_once;

const GP_IDLE: c_int = 0;
const GP_ENTER: c_int = 1;
const GP_PASSED: c_int = 2;
const GP_EXIT: c_int = 3;
const GP_REPLAY: c_int = 4;

// The wait queue has empty structures without lockdep.
#[allow(improper_ctypes)]
extern "C" {
    fn synchronize_rcu();
    fn rcu_barrier();

    // The wait queue, its lock and the inline call_rcu_hurry(), in sync_helpers.c.
    fn lupos_rcu_sync_call(rsp: *mut rcu_sync, func: unsafe extern "C" fn(*mut callback_head));
    fn lupos_rcu_sync_init_wait(rsp: *mut rcu_sync);
    fn lupos_rcu_sync_lock_irq(rsp: *mut rcu_sync);
    fn lupos_rcu_sync_unlock_irq(rsp: *mut rcu_sync);
    fn lupos_rcu_sync_lock_irqsave(rsp: *mut rcu_sync) -> usize;
    fn lupos_rcu_sync_unlock_irqrestore(rsp: *mut rcu_sync, flags: usize);
    fn lupos_rcu_sync_wake_locked(rsp: *mut rcu_sync);
    fn lupos_rcu_sync_wait(rsp: *mut rcu_sync);
}

/// `READ_ONCE(rsp->gp_state)`.
///
/// # Safety
/// `rsp` is valid.
#[inline(always)]
unsafe fn state(rsp: *const rcu_sync) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe { (&raw const (*rsp).gp_state).read_volatile() }
}

/// `WRITE_ONCE(rsp->gp_state, state)`.
///
/// # Safety
/// `rsp` is valid.
#[inline(always)]
unsafe fn set_state(rsp: *mut rcu_sync, state: c_int) {
    // SAFETY: Guaranteed by the caller.
    unsafe { (&raw mut (*rsp).gp_state).write_volatile(state) };
}

/// Initialize an rcu_sync structure.
///
/// # Safety
/// `rsp` may be written.
#[no_mangle]
pub unsafe extern "C" fn rcu_sync_init(rsp: *mut rcu_sync) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        rsp.write_bytes(0, 1);
        lupos_rcu_sync_init_wait(rsp);
    }
}

/// `rcu_sync_call()`.
///
/// # Safety
/// `rsp` is valid until the callback.
unsafe fn call(rsp: *mut rcu_sync) {
    // SAFETY: Guaranteed by the caller.
    unsafe { lupos_rcu_sync_call(rsp, grace_period) };
}

/// `rcu_sync_func()`: Callback function managing reader access to fastpath.
///
/// This function is passed to call_rcu() function by rcu_sync_enter() and
/// rcu_sync_exit(), so that it is invoked after a grace period following the
/// that invocation of enter/exit.
///
/// If it is called by rcu_sync_enter() it signals that all the readers were
/// switched onto slow path.
///
/// If it is called by rcu_sync_exit() it takes action based on events that
/// have taken place in the meantime, so that closely spaced rcu_sync_enter()
/// and rcu_sync_exit() pairs need not wait for a grace period.
///
/// If another rcu_sync_enter() is invoked before the grace period
/// ended, reset state to allow the next rcu_sync_exit() to let the
/// readers back onto their fastpaths (after a grace period).  If both
/// another rcu_sync_enter() and its matching rcu_sync_exit() are invoked
/// before the grace period ended, re-invoke call_rcu() on behalf of that
/// rcu_sync_exit().  Otherwise, set all state back to idle so that readers
/// can again use their fastpaths.
unsafe extern "C" fn grace_period(head: *mut callback_head) {
    let rsp = head
        .wrapping_byte_sub(offset_of!(rcu_sync, cb_head))
        .cast::<rcu_sync>();

    // SAFETY: The callback is that of a valid rcu_sync.
    unsafe {
        warn_on_once!(state(rsp) == GP_IDLE);
        warn_on_once!(state(rsp) == GP_PASSED);

        let flags = lupos_rcu_sync_lock_irqsave(rsp);
        if (*rsp).gp_count != 0 {
            // We're at least a GP after the GP_IDLE->GP_ENTER transition.
            set_state(rsp, GP_PASSED);
            lupos_rcu_sync_wake_locked(rsp);
        } else if state(rsp) == GP_REPLAY {
            // A new rcu_sync_exit() has happened; requeue the callback to
            // catch a later GP.
            set_state(rsp, GP_EXIT);
            call(rsp);
        } else {
            // We're at least a GP after the last rcu_sync_exit(); everybody
            // will now have observed the write side critical section.
            // Let 'em rip!
            set_state(rsp, GP_IDLE);
        }
        lupos_rcu_sync_unlock_irqrestore(rsp, flags);
    }
}

/// Force readers onto slowpath.
///
/// This function is used by updaters who need readers to make use of
/// a slowpath during the update.  After this function returns, all
/// subsequent calls to rcu_sync_is_idle() will return false, which
/// tells readers to stay off their fastpaths.  A later call to
/// rcu_sync_exit() re-enables reader fastpaths.
///
/// When called in isolation, rcu_sync_enter() must wait for a grace
/// period, however, closely spaced calls to rcu_sync_enter() can
/// optimize away the grace-period wait via a state machine implemented
/// by rcu_sync_enter(), rcu_sync_exit(), and rcu_sync_func().
///
/// # Safety
/// `rsp` is valid and the caller may sleep.
#[no_mangle]
pub unsafe extern "C" fn rcu_sync_enter(rsp: *mut rcu_sync) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        lupos_rcu_sync_lock_irq(rsp);
        let gp_state = state(rsp);
        if gp_state == GP_IDLE {
            set_state(rsp, GP_ENTER);
            warn_on_once!((*rsp).gp_count != 0);
            // Note that we could simply do rcu_sync_call(rsp) here and
            // avoid the "if (gp_state == GP_IDLE)" block below.
            //
            // However, synchronize_rcu() can be faster if rcu_expedited
            // or rcu_blocking_is_gp() is true.
            //
            // Another reason is that we can't wait for rcu callback if
            // we are called at early boot time but this shouldn't happen.
        }
        (*rsp).gp_count = (*rsp).gp_count.wrapping_add(1);
        lupos_rcu_sync_unlock_irq(rsp);

        if gp_state == GP_IDLE {
            // See the comment above, this simply does the "synchronous"
            // call_rcu(rcu_sync_func) which does GP_ENTER -> GP_PASSED.
            synchronize_rcu();
            grace_period(&raw mut (*rsp).cb_head);
            // Not really needed, wait_event() would see GP_PASSED.
            return;
        }

        lupos_rcu_sync_wait(rsp);
    }
}

/// Allow readers back onto fast path after grace period.
///
/// This function is used by updaters who have completed, and can therefore
/// now allow readers to make use of their fastpaths after a grace period
/// has elapsed.  After this grace period has completed, all subsequent
/// calls to rcu_sync_is_idle() will return true, which tells readers that
/// they can once again use their fastpaths.
///
/// # Safety
/// `rsp` is valid and the caller has called `rcu_sync_enter()`.
#[no_mangle]
pub unsafe extern "C" fn rcu_sync_exit(rsp: *mut rcu_sync) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        warn_on_once!(state(rsp) == GP_IDLE);

        lupos_rcu_sync_lock_irq(rsp);
        warn_on_once!((*rsp).gp_count == 0);
        (*rsp).gp_count = (*rsp).gp_count.wrapping_sub(1);
        if (*rsp).gp_count == 0 {
            if state(rsp) == GP_PASSED {
                set_state(rsp, GP_EXIT);
                call(rsp);
            } else if state(rsp) == GP_EXIT {
                set_state(rsp, GP_REPLAY);
            }
        }
        lupos_rcu_sync_unlock_irq(rsp);
    }
}

/// Clean up an rcu_sync structure.
///
/// # Safety
/// `rsp` is valid, and no one uses it any more.
#[no_mangle]
pub unsafe extern "C" fn rcu_sync_dtor(rsp: *mut rcu_sync) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        warn_on_once!(state(rsp) == GP_PASSED);

        lupos_rcu_sync_lock_irq(rsp);
        warn_on_once!((*rsp).gp_count != 0);
        if state(rsp) == GP_REPLAY {
            set_state(rsp, GP_EXIT);
        }
        let gp_state = state(rsp);
        lupos_rcu_sync_unlock_irq(rsp);

        if gp_state != GP_IDLE {
            rcu_barrier();
            warn_on_once!(state(rsp) != GP_IDLE);
        }
    }
}
