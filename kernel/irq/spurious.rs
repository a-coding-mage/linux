// SPDX-License-Identifier: GPL-2.0
/*
 * Copyright (C) 1992, 1998-2004 Linus Torvalds, Ingo Molnar
 *
 * This file contains spurious interrupt handling.
 */
use core::ffi::c_int;
use core::sync::atomic::{AtomicI32, Ordering};

use crate::layout::{irq_desc, irqaction};

const IRQ_NONE: c_int = 0;
const IRQ_HANDLED: c_int = 1;
const IRQ_WAKE_THREAD: c_int = 2;

const IRQ_PER_CPU: u32 = 1 << 9;
const IRQ_NESTED_THREAD: u32 = 1 << 15;
const IRQ_IS_POLLED: u32 = 1 << 18;
const IRQD_IRQ_DISABLED: u32 = 1 << 16;
const IRQD_IRQ_INPROGRESS: u32 = 1 << 18;
const IRQF_SHARED: u32 = 0x80;
const IRQF_TIMER: u32 = 0x200;
const IRQF_IRQPOLL: u32 = 0x1000;
const IRQS_SPURIOUS_DISABLED: u32 = 0x2;
const IRQS_POLL_INPROGRESS: u32 = 0x8;
const IRQS_PENDING: u32 = 0x200;

const SPURIOUS_DEFERRED: c_int = c_int::MIN;

#[allow(improper_ctypes)]
extern "C" {
    static jiffies: usize;

    fn irq_get_nr_irqs() -> u32;
    fn irq_to_desc(irq: u32) -> *mut irq_desc;
    fn handle_irq_event(desc: *mut irq_desc) -> c_int;
    fn irq_disable(desc: *mut irq_desc);
    fn dump_stack();

    // In spurious_helpers.c: the parameter "irqfixup", HZ / 10, locks, the timer and
    // messages.
    static lupos_irqfixup: c_int;
    static lupos_spurious_interval: usize;
    fn lupos_spurious_cpu() -> c_int;
    fn lupos_spurious_lock(desc: *mut irq_desc);
    fn lupos_spurious_unlock(desc: *mut irq_desc);
    fn lupos_spurious_lock_irqsave(desc: *mut irq_desc) -> usize;
    fn lupos_spurious_unlock_irqrestore(desc: *mut irq_desc, flags: usize);
    fn lupos_spurious_irqs_off();
    fn lupos_spurious_irqs_on();
    fn lupos_spurious_start_timer();
    fn lupos_spurious_print_event(irq: u32, action_ret: c_int, bogus: bool);
    fn lupos_spurious_print_handlers();
    fn lupos_spurious_print_action(action: *const irqaction);
    fn lupos_spurious_print_disabling(irq: u32);
}

/// The CPU that polls interrupts, read by `irq_can_handle_pm()`.
#[no_mangle]
#[allow(non_upper_case_globals)]
pub static irq_poll_cpu: AtomicI32 = AtomicI32::new(0);

static IRQ_POLL_ACTIVE: AtomicI32 = AtomicI32::new(0);

/// Recovery handler for misrouted interrupts.
///
/// # Safety
/// `desc` is valid, and interrupts are disabled.
unsafe fn try_one_irq(desc: *mut irq_desc, force: bool) -> bool {
    // SAFETY: Guaranteed by the caller; the descriptor is locked.
    unsafe {
        lupos_spurious_lock(desc);
        let handled = try_one_irq_locked(desc, force);
        lupos_spurious_unlock(desc);
        handled
    }
}

/// # Safety
/// `desc` is valid and locked, and interrupts are disabled.
unsafe fn try_one_irq_locked(desc: *mut irq_desc, force: bool) -> bool {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        // PER_CPU, nested thread interrupts and interrupts explicitly
        // marked polled are excluded from polling.
        if (*desc).status_use_accessors & (IRQ_PER_CPU | IRQ_NESTED_THREAD | IRQ_IS_POLLED) != 0 {
            return false;
        }

        // Do not poll disabled interrupts unless the spurious
        // disabled poller asks explicitly.
        let accessors = &raw const (*(*desc).irq_data.common).state_use_accessors;
        if *accessors & IRQD_IRQ_DISABLED != 0 && !force {
            return false;
        }

        // All handlers must agree on IRQF_SHARED, so we test just the
        // first.
        let action = (*desc).action;
        if action.is_null()
            || (*action).flags & IRQF_SHARED == 0
            || (*action).flags & IRQF_TIMER != 0
        {
            return false;
        }

        let state = &raw mut (*desc).core_internal_state__do_not_mess_with_it;

        // Already running on another processor
        if *accessors & IRQD_IRQ_INPROGRESS != 0 {
            // Already running: If it is shared get the other
            // CPU to go looking for our mystery interrupt too
            *state |= IRQS_PENDING;
            return false;
        }

        // Mark it poll in progress
        *state |= IRQS_POLL_INPROGRESS;
        let mut ret = false;
        loop {
            if handle_irq_event(desc) == IRQ_HANDLED {
                ret = true;
            }
            // Make sure that there is still a valid action. The lock was dropped, so
            // both are read again.
            let action = (*desc).action;
            if *state & IRQS_PENDING == 0 || action.is_null() {
                break;
            }
        }
        *state &= !IRQS_POLL_INPROGRESS;
        ret
    }
}

/// Become the only CPU that polls. `IRQ_POLL_ACTIVE` must be decremented in any case.
fn start_polling() -> bool {
    if IRQ_POLL_ACTIVE.fetch_add(1, Ordering::SeqCst) != 0 {
        return false;
    }
    // SAFETY: Called with preemption disabled.
    irq_poll_cpu.store(unsafe { lupos_spurious_cpu() }, Ordering::Relaxed);
    true
}

fn stop_polling() {
    IRQ_POLL_ACTIVE.fetch_sub(1, Ordering::Relaxed);
}

/// Look for the interrupt on all other lines. Returns whether one was handled, so that the
/// caller can adjust the irq error counts.
///
/// # Safety
/// Called from the handler of interrupt `irq`, with interrupts disabled.
unsafe fn misrouted_irq(irq: u32) -> bool {
    let mut ok = false;

    if start_polling() {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            // Interrupt 0 is never tried, and `irq` was tried already.
            for i in 1..irq_get_nr_irqs() {
                let desc = irq_to_desc(i);
                if !desc.is_null() && i != irq && try_one_irq(desc, false) {
                    ok = true;
                }
            }
        }
    }
    stop_polling();
    ok
}

/// Poll the interrupts that were disabled because nobody handled them.
///
/// # Safety
/// Only called by the timer, with interrupts enabled.
#[no_mangle]
pub unsafe extern "C" fn lupos_spurious_poll() {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if start_polling() {
            for i in 1..irq_get_nr_irqs() {
                let desc = irq_to_desc(i);
                if desc.is_null() {
                    continue;
                }

                // Racy but it doesn't matter
                let state =
                    (&raw const (*desc).core_internal_state__do_not_mess_with_it).read_volatile();
                if state & IRQS_SPURIOUS_DISABLED == 0 {
                    continue;
                }

                lupos_spurious_irqs_off();
                try_one_irq(desc, true);
                lupos_spurious_irqs_on();
            }
        }
        stop_polling();
        lupos_spurious_start_timer();
    }
}

fn bad_action_ret(action_ret: c_int) -> bool {
    action_ret as u32 > (IRQ_HANDLED | IRQ_WAKE_THREAD) as u32
}

/// If 99,900 of the previous 100,000 interrupts have not been handled
/// then assume that the IRQ is stuck in some manner. Drop a diagnostic
/// and try to turn the IRQ off.
///
/// (The other 100-of-100,000 interrupts may have been a correctly
///  functioning device sharing an IRQ with the failing one)
///
/// # Safety
/// `desc` is valid and not locked by this CPU.
#[cold]
unsafe fn report_bad_irq_now(desc: *mut irq_desc, action_ret: c_int) {
    // SAFETY: Guaranteed by the caller; the actions are read with the lock held.
    unsafe {
        lupos_spurious_print_event((*desc).irq_data.irq, action_ret, bad_action_ret(action_ret));
        dump_stack();
        lupos_spurious_print_handlers();

        // We need to take desc->lock here. note_interrupt() is called
        // w/o desc->lock held, but IRQ_PROGRESS set. We might race
        // with something else removing an action. It's ok to take
        // desc->lock here. See synchronize_irq().
        let flags = lupos_spurious_lock_irqsave(desc);
        let mut action = (*desc).action;
        while !action.is_null() {
            lupos_spurious_print_action(action);
            action = (*action).next;
        }
        lupos_spurious_unlock_irqrestore(desc, flags);
    }
}

/// # Safety
/// As for `report_bad_irq_now()`.
#[cold]
unsafe fn report_bad_irq(desc: *mut irq_desc, action_ret: c_int) {
    // Racy, as in C: some more or fewer reports do no harm.
    static COUNT: AtomicI32 = AtomicI32::new(100);

    let count = COUNT.load(Ordering::Relaxed);
    if count > 0 {
        COUNT.store(count - 1, Ordering::Relaxed);
        // SAFETY: Guaranteed by the caller.
        unsafe { report_bad_irq_now(desc, action_ret) };
    }
}

/// # Safety
/// `desc` is valid and its interrupt is in progress.
#[inline(always)]
unsafe fn try_misrouted_irq(irq: u32, desc: *mut irq_desc, action_ret: c_int) -> bool {
    // SAFETY: Guaranteed by the caller. The parameter can change at any time.
    unsafe {
        let irqfixup = (&raw const lupos_irqfixup).read_volatile();
        if irqfixup == 0 {
            return false;
        }

        // We didn't actually handle the IRQ - see if it was misrouted?
        if action_ret == IRQ_NONE {
            return true;
        }

        // But for 'irqfixup == 2' we also do it for handled interrupts if
        // they are marked as IRQF_IRQPOLL (or for irq zero, which is the
        // traditional PC timer interrupt.. Legacy)
        if irqfixup < 2 {
            return false;
        }

        if irq == 0 {
            return true;
        }

        // Since we don't get the descriptor lock, "action" can
        // change under us.
        let action = (&raw const (*desc).action).read_volatile();
        !action.is_null() && (*action).flags & IRQF_IRQPOLL != 0
    }
}

/// Account an interrupt, and disable it when nobody handles it.
///
/// # Safety
/// `desc` is valid, and this is called from its handler, without its lock.
#[no_mangle]
pub unsafe extern "C" fn note_interrupt(desc: *mut irq_desc, mut action_ret: c_int) {
    // SAFETY: Guaranteed by the caller. The counters are only used by the handler, which
    // is not reentrant.
    unsafe {
        let state = &raw mut (*desc).core_internal_state__do_not_mess_with_it;
        if *state & IRQS_POLL_INPROGRESS != 0 || (*desc).status_use_accessors & IRQ_IS_POLLED != 0 {
            return;
        }

        if bad_action_ret(action_ret) {
            report_bad_irq(desc, action_ret);
            return;
        }

        // We cannot call note_interrupt from the threaded handler
        // because we need to look at the compound of all handlers
        // (primary and threaded). Aside of that in the threaded
        // shared case we have no serialization against an incoming
        // hardware interrupt while we are dealing with a threaded
        // result.
        //
        // So in case a thread is woken, we just note the fact and
        // defer the analysis to the next hardware interrupt.
        //
        // The threaded handlers store whether they successfully
        // handled an interrupt and we check whether that number
        // changed versus the last invocation.
        //
        // We could handle all interrupts with the delayed by one
        // mechanism, but for the non forced threaded case we'd just
        // add pointless overhead to the straight hardirq interrupts
        // for the sake of a few lines less code.
        if action_ret & IRQ_WAKE_THREAD != 0 {
            let last = &raw mut (*desc).threads_handled_last;

            // There is a thread woken. Check whether one of the
            // shared primary handlers returned IRQ_HANDLED. If
            // not we defer the spurious detection to the next
            // interrupt.
            if action_ret == IRQ_WAKE_THREAD {
                // We use bit 31 of thread_handled_last to
                // denote the deferred spurious detection
                // active. No locking necessary as
                // thread_handled_last is only accessed here
                // and we have the guarantee that hard
                // interrupts are not reentrant.
                if *last & SPURIOUS_DEFERRED == 0 {
                    *last |= SPURIOUS_DEFERRED;
                    return;
                }
                // Check whether one of the threaded handlers
                // returned IRQ_HANDLED since the last
                // interrupt happened.
                //
                // For simplicity we just set bit 31, as it is
                // set in threads_handled_last as well. So we
                // avoid extra masking. And we really do not
                // care about the high bits of the handled
                // count. We just care about the count being
                // different than the one we saw before.
                let handled = (&raw const (*desc).threads_handled.counter).read_volatile()
                    | SPURIOUS_DEFERRED;
                if handled != *last {
                    action_ret = IRQ_HANDLED;
                    // Note: We keep the SPURIOUS_DEFERRED
                    // bit set. We are handling the
                    // previous invocation right now.
                    // Keep it for the current one, so the
                    // next hardware interrupt will
                    // account for it.
                    *last = handled;
                } else {
                    // None of the threaded handlers felt
                    // responsible for the last interrupt
                    //
                    // We keep the SPURIOUS_DEFERRED bit
                    // set in threads_handled_last as we
                    // need to account for the current
                    // interrupt as well.
                    action_ret = IRQ_NONE;
                }
            } else {
                // One of the primary handlers returned
                // IRQ_HANDLED. So we don't care about the
                // threaded handlers on the same line. Clear
                // the deferred detection bit.
                //
                // In theory we could/should check whether the
                // deferred bit is set and take the result of
                // the previous run into account here as
                // well. But it's really not worth the
                // trouble. If every other interrupt is
                // handled we never trigger the spurious
                // detector. And if this is just the one out
                // of 100k unhandled ones which is handled
                // then we merily delay the spurious detection
                // by one hard interrupt. Not a real problem.
                *last &= !SPURIOUS_DEFERRED;
            }
        }

        if action_ret == IRQ_NONE {
            // If we are seeing only the odd spurious IRQ caused by
            // bus asynchronicity then don't eventually trigger an error,
            // otherwise the counter becomes a doomsday timer for otherwise
            // working systems
            let now = (&raw const jiffies).read_volatile();
            let limit = (*desc).last_unhandled.wrapping_add(lupos_spurious_interval);
            if (limit.wrapping_sub(now) as isize) < 0 {
                (*desc).irqs_unhandled = 1;
            } else {
                (*desc).irqs_unhandled = (*desc).irqs_unhandled.wrapping_add(1);
            }
            (*desc).last_unhandled = (&raw const jiffies).read_volatile();
        }

        let irq = (*desc).irq_data.irq;
        if try_misrouted_irq(irq, desc, action_ret) {
            let ok = misrouted_irq(irq);
            if action_ret == IRQ_NONE {
                (*desc).irqs_unhandled = (*desc).irqs_unhandled.wrapping_sub(u32::from(ok));
            }
        }

        if (*desc).irqs_unhandled == 0 {
            return;
        }

        // Now getting into unhandled irq detection
        (*desc).irq_count = (*desc).irq_count.wrapping_add(1);
        if (*desc).irq_count < 100000 {
            return;
        }

        (*desc).irq_count = 0;
        if (*desc).irqs_unhandled > 99900 {
            // The interrupt is stuck
            report_bad_irq_now(desc, action_ret);
            // Now kill the IRQ
            lupos_spurious_print_disabling(irq);
            *state |= IRQS_SPURIOUS_DISABLED;
            (*desc).depth = (*desc).depth.wrapping_add(1);
            irq_disable(desc);

            lupos_spurious_start_timer();
        }
        (*desc).irqs_unhandled = 0;
    }
}
