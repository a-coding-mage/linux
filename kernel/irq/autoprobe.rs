// SPDX-License-Identifier: GPL-2.0
/*
 * Copyright (C) 1992, 1998-2004 Linus Torvalds, Ingo Molnar
 *
 * This file contains the interrupt probing code and driver APIs.
 */
use core::ffi::{c_int, c_long};

use crate::layout::irq_desc;

const IRQ_NOPROBE: u32 = 1 << 10;
const IRQ_TYPE_PROBE: u32 = 0x10;
const IRQS_AUTODETECT: u32 = 0x1;
const IRQS_WAITING: u32 = 0x80;
const IRQS_PENDING: u32 = 0x200;

#[allow(improper_ctypes)]
extern "C" {
    fn irq_get_nr_irqs() -> u32;
    fn irq_to_desc(irq: u32) -> *mut irq_desc;
    fn irq_activate_and_startup(desc: *mut irq_desc, resend: bool) -> c_int;
    fn irq_shutdown_and_deactivate(desc: *mut irq_desc);
    fn async_synchronize_full();
    fn msleep(msecs: u32);

    // The mutex and the lock of a descriptor, in autoprobe_helpers.c.
    fn lupos_irq_probe_begin();
    fn lupos_irq_probe_end();
    fn lupos_irq_probe_lock(desc: *mut irq_desc);
    fn lupos_irq_probe_unlock(desc: *mut irq_desc);
}

/// Call `f` with the number and the locked descriptor of an interrupt, if it exists.
///
/// # Safety
/// Called from a task, with interrupts enabled. Descriptors must not be freed meanwhile,
/// which C does not ensure either.
unsafe fn with_desc(irq: c_int, f: &mut impl FnMut(c_int, *mut irq_desc)) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let desc = irq_to_desc(irq as u32);
        if !desc.is_null() {
            lupos_irq_probe_lock(desc);
            f(irq, desc);
            lupos_irq_probe_unlock(desc);
        }
    }
}

/// `for_each_irq_desc()`, with the lock of the descriptor.
///
/// # Safety
/// As for `with_desc()`.
unsafe fn for_each_desc(mut f: impl FnMut(c_int, *mut irq_desc)) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        for irq in 0..irq_get_nr_irqs() as c_int {
            with_desc(irq, &mut f);
        }
    }
}

/// `for_each_irq_desc_reverse()`, with the lock of the descriptor.
///
/// # Safety
/// As for `with_desc()`.
unsafe fn for_each_desc_reverse(mut f: impl FnMut(c_int, *mut irq_desc)) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        for irq in (0..irq_get_nr_irqs() as c_int).rev() {
            with_desc(irq, &mut f);
        }
    }
}

/// Whether the interrupt has no handler and may be probed.
///
/// # Safety
/// `desc` is valid and locked.
unsafe fn can_probe(desc: *const irq_desc) -> bool {
    // SAFETY: Guaranteed by the caller.
    unsafe { (*desc).action.is_null() && (*desc).status_use_accessors & IRQ_NOPROBE == 0 }
}

/// Begin an interrupt autodetect.
///
/// Commence probing for an interrupt. The interrupts are scanned
/// and a mask of potential interrupt lines is returned.
///
/// Autodetection depends on the fact that any interrupt that
/// comes in on to an unassigned handler will get stuck with
/// "IRQS_WAITING" cleared and the interrupt disabled.
///
/// # Safety
/// Called from a task that can sleep. `probe_irq_off()` or `probe_irq_mask()` must follow.
#[no_mangle]
pub unsafe extern "C" fn probe_irq_on() -> usize {
    let mut mask: c_long = 0;

    // SAFETY: Guaranteed by the caller; descriptors are used with their lock held.
    unsafe {
        // quiesce the kernel, or at least the asynchronous portion
        async_synchronize_full();
        lupos_irq_probe_begin();

        // something may have generated an irq long ago and we want to
        // flush such a longstanding irq before considering it as spurious.
        for_each_desc_reverse(|_, desc| {
            if can_probe(desc) {
                // Some chips need to know about probing in
                // progress:
                let data = &raw mut (*desc).irq_data;
                if let Some(set_type) = (*(*data).chip).irq_set_type {
                    set_type(data, IRQ_TYPE_PROBE);
                }
                irq_activate_and_startup(desc, false);
            }
        });

        // Wait for longstanding interrupts to trigger.
        msleep(20);

        // enable any unassigned irqs
        // (we must startup again here because if a longstanding irq
        // happened in the previous stage, it may have masked itself)
        for_each_desc_reverse(|_, desc| {
            if can_probe(desc) {
                let state = &raw mut (*desc).core_internal_state__do_not_mess_with_it;
                *state |= IRQS_AUTODETECT | IRQS_WAITING;
                if irq_activate_and_startup(desc, false) != 0 {
                    *state |= IRQS_PENDING;
                }
            }
        });

        // Wait for spurious interrupts to trigger
        msleep(100);

        // Now filter out any obviously spurious interrupts
        for_each_desc(|irq, desc| {
            let state = &raw mut (*desc).core_internal_state__do_not_mess_with_it;
            if *state & IRQS_AUTODETECT != 0 {
                // It triggered already - consider it spurious.
                if *state & IRQS_WAITING == 0 {
                    *state &= !IRQS_AUTODETECT;
                    irq_shutdown_and_deactivate(desc);
                } else if irq < 32 {
                    // An int in C: bit 31 is also copied to the bits above it.
                    mask |= c_long::from(1i32 << irq);
                }
            }
        });
    }
    mask as usize
}

/// Scan a bitmap of interrupt lines.
///
/// `val` is the mask of interrupts to consider. Returns a bitmap of active
/// autodetect interrupts. The interrupt probe logic state
/// is then returned to its previous value.
///
/// Note: we need to scan all the irq's even though we will
/// only return autodetect irq numbers - just so that we reset
/// them all to a known state.
///
/// # Safety
/// Follows `probe_irq_on()`, in the same task.
#[no_mangle]
pub unsafe extern "C" fn probe_irq_mask(val: usize) -> u32 {
    let mut mask = 0;

    // SAFETY: Guaranteed by the caller; descriptors are used with their lock held.
    unsafe {
        for_each_desc(|irq, desc| {
            let state = &raw mut (*desc).core_internal_state__do_not_mess_with_it;
            if *state & IRQS_AUTODETECT != 0 {
                if irq < 16 && *state & IRQS_WAITING == 0 {
                    mask |= 1u32 << irq;
                }

                *state &= !IRQS_AUTODETECT;
                irq_shutdown_and_deactivate(desc);
            }
        });
        lupos_irq_probe_end();
    }
    mask & val as u32
}

/// End an interrupt autodetect.
///
/// Scans the unused interrupt lines and returns the line which
/// appears to have triggered the interrupt. If no interrupt was
/// found then zero is returned. If more than one interrupt is
/// found then minus the first candidate is returned to indicate
/// their is doubt.
///
/// The interrupt probe logic state is returned to its previous
/// value.
///
/// BUGS: When used in a module (which arguably shouldn't happen)
/// nothing prevents two IRQ probe callers from overlapping. The
/// results of this are non-optimal.
///
/// # Safety
/// Follows `probe_irq_on()`, in the same task.
#[no_mangle]
pub unsafe extern "C" fn probe_irq_off(_val: usize) -> c_int {
    let mut found = 0;
    let mut count = 0;

    // SAFETY: Guaranteed by the caller; descriptors are used with their lock held.
    unsafe {
        for_each_desc(|irq, desc| {
            let state = &raw mut (*desc).core_internal_state__do_not_mess_with_it;
            if *state & IRQS_AUTODETECT != 0 {
                if *state & IRQS_WAITING == 0 {
                    if count == 0 {
                        found = irq;
                    }
                    count += 1;
                }
                *state &= !IRQS_AUTODETECT;
                irq_shutdown_and_deactivate(desc);
            }
        });
        lupos_irq_probe_end();
    }

    if count > 1 {
        -found
    } else {
        found
    }
}
