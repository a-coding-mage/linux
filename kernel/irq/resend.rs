// SPDX-License-Identifier: GPL-2.0
/*
 * Copyright (C) 1992, 1998-2006 Linus Torvalds, Ingo Molnar
 * Copyright (C) 2005-2006, Thomas Gleixner
 *
 * This file contains the IRQ-resend code
 *
 * If the interrupt is waiting to be processed, we try to re-run it.
 * We can't directly run it from here since the caller might be in an
 * interrupt-protected region. Not all irq controller chips can
 * retrigger interrupts at the hardware level, so in those cases
 * we allow the resending of IRQs via a tasklet.
 */

use core::cell::UnsafeCell;
use core::ffi::c_int;
use core::ptr::null_mut;

use crate::layout::{hlist_node, irq_data, irq_desc};

const EBUSY: c_int = 16;
const EINVAL: c_int = 22;

const IRQ_LEVEL: u32 = 1 << 8;
const IRQ_NESTED_THREAD: u32 = 1 << 15;
const IRQD_HANDLE_ENFORCE_IRQCTX: u32 = 1 << 27;
const IRQS_REPLAY: u32 = 0x40;
const IRQS_PENDING: u32 = 0x200;

// The descriptors have empty structures for lockdep, and are only used behind pointers here.
#[allow(improper_ctypes)]
extern "C" {
    fn irq_to_desc(irq: u32) -> *mut irq_desc;
    fn irq_chip_retrigger_hierarchy(data: *mut irq_data) -> c_int;

    // The lock of the list and the tasklet, in resend_helpers.c.
    fn lupos_irq_resend_lock();
    fn lupos_irq_resend_unlock();
    fn lupos_irq_resend_schedule();
}

/// hlist_head to handle software resend of interrupts.
struct ResendList(UnsafeCell<*mut hlist_node>);

// SAFETY: Only used with the lock of the list held.
unsafe impl Sync for ResendList {}

static RESEND_LIST: ResendList = ResendList(UnsafeCell::new(null_mut()));

/// `hlist_del_init()`.
///
/// # Safety
/// `node` is initialized, and the caller holds the lock of the list.
unsafe fn unlink(node: *mut hlist_node) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let (next, pprev) = ((*node).next, (*node).pprev);
        if pprev.is_null() {
            return;
        }
        pprev.write_volatile(next);
        if !next.is_null() {
            (&raw mut (*next).pprev).write_volatile(pprev);
        }
        (*node).next = null_mut();
        (*node).pprev = null_mut();
    }
}

/// Run software resends of IRQ's, from the tasklet.
///
/// # Safety
/// Called with interrupts disabled and the lock of the list, which is dropped for each
/// interrupt.
#[no_mangle]
pub unsafe extern "C" fn lupos_irq_resend_run() {
    // SAFETY: The caller holds the lock when the list is used, and the list has only
    // descriptors, which remove themselves before they are freed.
    unsafe {
        loop {
            let node = *RESEND_LIST.0.get();
            if node.is_null() {
                break;
            }
            let desc: *mut irq_desc = node
                .wrapping_byte_sub(core::mem::offset_of!(irq_desc, resend_node))
                .cast();
            unlink(node);

            lupos_irq_resend_unlock();
            if let Some(handle) = (*desc).handle_irq {
                handle(desc);
            }
            lupos_irq_resend_lock();
        }
    }
}

/// # Safety
/// `desc` is valid, and the caller holds its lock with interrupts disabled.
unsafe fn software_resend(mut desc: *mut irq_desc) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        // Validate whether this interrupt can be safely injected from
        // non interrupt context
        if (*(*desc).irq_data.common).state_use_accessors & IRQD_HANDLE_ENFORCE_IRQCTX != 0 {
            return -EINVAL;
        }

        // If the interrupt is running in the thread context of the parent
        // irq we need to be careful, because we cannot trigger it
        // directly.
        if (*desc).status_use_accessors & IRQ_NESTED_THREAD != 0 {
            // If the parent_irq is valid, we retrigger the parent,
            // otherwise we do nothing.
            if (*desc).parent_irq == 0 {
                return -EINVAL;
            }

            desc = irq_to_desc((*desc).parent_irq as u32);
            if desc.is_null() {
                return -EINVAL;
            }
        }

        // Add to resend_list and activate the softirq:
        lupos_irq_resend_lock();
        let node = &raw mut (*desc).resend_node;
        if (*node).pprev.is_null() {
            let head = RESEND_LIST.0.get();
            let first = *head;
            (*node).next = first;
            if !first.is_null() {
                (&raw mut (*first).pprev).write_volatile(&raw mut (*node).next);
            }
            head.write_volatile(node);
            (*node).pprev = head;
        }
        lupos_irq_resend_unlock();
        lupos_irq_resend_schedule();
    }
    0
}

/// Forget a software resend of the interrupt.
///
/// # Safety
/// `desc` is valid, and interrupts are disabled.
#[no_mangle]
pub unsafe extern "C" fn clear_irq_resend(desc: *mut irq_desc) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        lupos_irq_resend_lock();
        unlink(&raw mut (*desc).resend_node);
        lupos_irq_resend_unlock();
    }
}

/// Prepare a new descriptor.
///
/// # Safety
/// `desc` is valid, and not used yet.
#[no_mangle]
pub unsafe extern "C" fn irq_resend_init(desc: *mut irq_desc) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        (*desc).resend_node.next = null_mut();
        (*desc).resend_node.pprev = null_mut();
    }
}

/// IRQ resend
///
/// # Safety
/// Is called with interrupts disabled and desc->lock held.
#[no_mangle]
pub unsafe extern "C" fn check_irq_resend(desc: *mut irq_desc, inject: bool) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let state = &raw mut (*desc).core_internal_state__do_not_mess_with_it;

        // We do not resend level type interrupts. Level type interrupts
        // are resent by hardware when they are still active. Clear the
        // pending bit so suspend/resume does not get confused.
        if (*desc).status_use_accessors & IRQ_LEVEL != 0 {
            *state &= !IRQS_PENDING;
            return -EINVAL;
        }

        if *state & IRQS_REPLAY != 0 {
            return -EBUSY;
        }

        if *state & IRQS_PENDING == 0 && !inject {
            return 0;
        }

        *state &= !IRQS_PENDING;

        let data = &raw mut (*desc).irq_data;
        let retriggered = match (*(*data).chip).irq_retrigger {
            Some(retrigger) => retrigger(data),
            None => irq_chip_retrigger_hierarchy(data),
        };
        let err = if retriggered == 0 {
            software_resend(desc)
        } else {
            0
        };

        // If the retrigger was successful, mark it with the REPLAY bit
        if err == 0 {
            *state |= IRQS_REPLAY;
        }
        err
    }
}

/// Inject an interrupt for testing/error injection.
///
/// This function must only be used for debug and testing purposes!
///
/// Especially on x86 this can cause a premature completion of an interrupt
/// affinity change causing the interrupt line to become stale. Very
/// unlikely, but possible.
///
/// The injection can fail for various reasons:
/// - Interrupt is not activated
/// - Interrupt is NMI type or currently replaying
/// - Interrupt is level type
/// - Interrupt does not support hardware retrigger and software resend is
///   either not enabled or not possible for the interrupt.
#[cfg(CONFIG_GENERIC_IRQ_INJECTION)]
#[no_mangle]
pub extern "C" fn irq_inject_interrupt(irq: u32) -> c_int {
    const IRQD_ACTIVATED: u32 = 1 << 9;
    const IRQS_NMI: u32 = 0x2000;
    const IRQCHIP_STATE_PENDING: c_int = 0;

    #[allow(improper_ctypes)]
    extern "C" {
        fn irq_set_irqchip_state(irq: u32, which: c_int, val: bool) -> c_int;
        fn __irq_get_desc_lock(irq: u32, flags: *mut usize, bus: bool, check: u32)
            -> *mut irq_desc;
        fn __irq_put_desc_unlock(desc: *mut irq_desc, flags: usize, bus: bool);
    }

    // SAFETY: The functions take any number, and the descriptor is locked while it is used.
    unsafe {
        // Try the state injection hardware interface first
        if irq_set_irqchip_state(irq, IRQCHIP_STATE_PENDING, true) == 0 {
            return 0;
        }

        // That failed, try via the resend mechanism
        let mut flags = 0;
        let desc = __irq_get_desc_lock(irq, &mut flags, true, 0);
        if desc.is_null() {
            return -EINVAL;
        }

        // Only try to inject when the interrupt is:
        //  - not NMI type
        //  - activated
        let err = if (*desc).core_internal_state__do_not_mess_with_it & IRQS_NMI == 0
            && (*(*desc).irq_data.common).state_use_accessors & IRQD_ACTIVATED != 0
        {
            check_irq_resend(desc, true)
        } else {
            -EINVAL
        };
        __irq_put_desc_unlock(desc, flags, true);
        err
    }
}
