// SPDX-License-Identifier: GPL-2.0

use crate::layout::{irq_common_data, irq_data, irq_desc};

const EBUSY: i32 = 16;

const IRQD_SETAFFINITY_PENDING: u32 = 1 << 8;
const IRQD_PER_CPU: u32 = 1 << 11;
const IRQD_IRQ_DISABLED: u32 = 1 << 16;
const IRQD_IRQ_MASKED: u32 = 1 << 17;
const IRQCHIP_MOVE_DEFERRED: usize = 1 << 12;

// The descriptors have empty structures for lockdep, and are only used behind pointers here.
#[allow(improper_ctypes)]
extern "C" {
    // The masks, the affinity and the checks, in migration_helpers.c.
    fn lupos_irq_pending_online(desc: *mut irq_desc) -> bool;
    fn lupos_irq_pending_empty(desc: *mut irq_desc) -> bool;
    fn lupos_irq_pending_clear(desc: *mut irq_desc);
    fn lupos_irq_set_pending_affinity(data: *mut irq_data, desc: *mut irq_desc) -> i32;
    fn lupos_irq_assert_locked(desc: *mut irq_desc);
    fn lupos_irq_warn_per_cpu();
}

/// `irqd_get()`: the state of an interrupt.
///
/// # Safety
/// `data` is valid.
unsafe fn state(data: *mut irq_data) -> u32 {
    // SAFETY: Guaranteed by the caller.
    unsafe { (*(*data).common).state_use_accessors }
}

/// `irqd_clr_move_pending()`.
///
/// # Safety
/// `data` is valid, and the caller holds the lock of the descriptor.
unsafe fn clear_move_pending(data: *mut irq_data) {
    // SAFETY: Guaranteed by the caller.
    unsafe { (*(*data).common).state_use_accessors &= !IRQD_SETAFFINITY_PENDING };
}

/// `irq_data_to_desc()`.
///
/// # Safety
/// `data` belongs to a descriptor.
unsafe fn to_desc(data: *mut irq_data) -> *mut irq_desc {
    // SAFETY: Guaranteed by the caller.
    let common: *mut irq_common_data = unsafe { (*data).common };
    common
        .wrapping_byte_sub(core::mem::offset_of!(irq_desc, irq_common_data))
        .cast()
}

/// Cleanup irq move pending from a dying CPU.
///
/// If `force_clear` is set, clear the move pending bit unconditionally.
/// If not set, clear it only when the dying CPU is the last one in the pending mask.
///
/// Returns true if the pending bit was set and the pending mask contains an
/// online CPU other than the dying CPU.
///
/// # Safety
/// `desc` is valid, and the caller holds its lock.
#[no_mangle]
pub unsafe extern "C" fn irq_fixup_move_pending(desc: *mut irq_desc, force_clear: bool) -> bool {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let data = &raw mut (*desc).irq_data;

        if state(data) & IRQD_SETAFFINITY_PENDING == 0 {
            return false;
        }

        // The outgoing CPU might be the last online target in a pending
        // interrupt move. If that's the case clear the pending move bit.
        if !lupos_irq_pending_online(desc) {
            clear_move_pending(data);
            return false;
        }
        if force_clear {
            clear_move_pending(data);
        }
    }
    true
}

/// Finish a move of the interrupt that is still in progress, at the first chip that can.
///
/// # Safety
/// `desc` is valid, and the caller holds its lock.
#[no_mangle]
pub unsafe extern "C" fn irq_force_complete_move(desc: *mut irq_desc) {
    // SAFETY: Guaranteed by the caller. The parents are valid or null.
    unsafe {
        let mut data = &raw mut (*desc).irq_data;
        while !data.is_null() {
            let chip = (*data).chip;
            if !chip.is_null() {
                if let Some(complete) = (*chip).irq_force_complete_move {
                    complete(data);
                    return;
                }
            }
            data = (*data).parent_data;
        }
    }
}

/// Move a masked interrupt to the CPUs that wait in the pending mask.
///
/// # Safety
/// `idata` belongs to a descriptor, whose lock the caller holds.
#[no_mangle]
pub unsafe extern "C" fn irq_move_masked_irq(idata: *mut irq_data) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let desc = to_desc(idata);
        let data = &raw mut (*desc).irq_data;

        if state(data) & IRQD_SETAFFINITY_PENDING == 0 {
            return;
        }

        clear_move_pending(data);

        // Paranoia: cpu-local interrupts shouldn't be calling in here anyway.
        if state(data) & IRQD_PER_CPU != 0 {
            lupos_irq_warn_per_cpu();
            return;
        }

        if lupos_irq_pending_empty(desc) {
            return;
        }

        if (*(*data).chip).irq_set_affinity.is_none() {
            return;
        }

        lupos_irq_assert_locked(desc);

        // If there was a valid mask to work with, please
        // do the disable, re-program, enable sequence.
        // This is *not* particularly important for level triggered
        // but in a edge trigger case, we might be setting rte
        // when an active trigger is coming in. This could
        // cause some ioapics to mal-function.
        // Being paranoid i guess!
        //
        // For correct operation this depends on the caller
        // masking the irqs.
        if lupos_irq_pending_online(desc) {
            let ret = lupos_irq_set_pending_affinity(data, desc);
            // If the there is a cleanup pending in the underlying
            // vector management, reschedule the move for the next
            // interrupt. Leave desc->pending_mask intact.
            if ret == -EBUSY {
                (*(*data).common).state_use_accessors |= IRQD_SETAFFINITY_PENDING;
                return;
            }
        }
        lupos_irq_pending_clear(desc);
    }
}

/// `irq_move_irq()` of an interrupt with a pending move.
///
/// # Safety
/// `idata` belongs to a descriptor, whose lock the caller holds.
#[no_mangle]
pub unsafe extern "C" fn __irq_move_irq(idata: *mut irq_data) {
    // SAFETY: Guaranteed by the caller. A chip can mask and unmask its interrupts.
    unsafe {
        // Get top level irq_data when CONFIG_IRQ_DOMAIN_HIERARCHY is enabled.
        let idata = &raw mut (*to_desc(idata)).irq_data;

        if state(idata) & IRQD_IRQ_DISABLED != 0 {
            return;
        }

        // Be careful vs. already masked interrupts. If this is a
        // threaded interrupt with ONESHOT set, we can end up with an
        // interrupt storm.
        let masked = state(idata) & IRQD_IRQ_MASKED != 0;
        if !masked {
            if let Some(mask) = (*(*idata).chip).irq_mask {
                mask(idata);
            }
        }
        irq_move_masked_irq(idata);
        if !masked {
            if let Some(unmask) = (*(*idata).chip).irq_unmask {
                unmask(idata);
            }
        }
    }
}

/// Whether the interrupt can move outside of its own handler.
///
/// # Safety
/// `data` belongs to a descriptor.
#[no_mangle]
pub unsafe extern "C" fn irq_can_move_in_process_context(data: *mut irq_data) -> bool {
    // Get the top level irq_data in the hierarchy.
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let data = &raw mut (*to_desc(data)).irq_data;
        (*(*data).chip).flags & IRQCHIP_MOVE_DEFERRED == 0
    }
}
