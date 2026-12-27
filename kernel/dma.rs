// SPDX-License-Identifier: GPL-2.0
/*
 * linux/kernel/dma.c: A DMA channel allocator. Inspired by linux/kernel/irq.c.
 *
 * Written by Hennus Bergman, 1992.
 *
 * 1994/12/26: Changes by Alex Nash to fix a minor bug in /proc/dma.
 *   In the previous version the reported device could end up being wrong,
 *   if a device requested a DMA channel that was already in use.
 *   [It also happened to remove the sizeof(char *) == sizeof(int)
 *   assumption introduced because of those /proc/dma patches. -- Hennus]
 */

use core::ffi::{c_int, c_uint, CStr};
use core::ptr::null_mut;
use core::sync::atomic::Ordering::{Relaxed, SeqCst};
use core::sync::atomic::{AtomicI32, AtomicPtr};

use crate::layout::{c_char, seq_file};

const EBUSY: c_int = 16;
const EINVAL: c_int = 22;

// A note on resource allocation:
//
// All drivers needing DMA channels, should allocate and release them
// through the public routines `request_dma()' and `free_dma()'.
//
// In order to avoid problems, all processes should allocate resources in
// the same sequence and release them in the reverse order.
//
// So, when allocating DMAs and IRQs, first allocate the IRQ, then the DMA.
// When releasing them, first release the DMA, then release the IRQ.
// If you don't, you may cause allocation requests to fail unnecessarily.
// This doesn't really matter now, but it will once we get real semaphores
// in the kernel.

/// `struct dma_chan`.
struct Channel {
    /// The channel is busy iff this is not 0.
    lock: AtomicI32,
    device_id: AtomicPtr<c_char>,
}

impl Channel {
    const fn new(lock: c_int, device_id: *mut c_char) -> Self {
        Self {
            lock: AtomicI32::new(lock),
            device_id: AtomicPtr::new(device_id),
        }
    }
}

const CASCADE: &CStr = c"cascade";

/// `dma_chan_busy`.
///
/// DMA0 used to be reserved for DRAM refresh, but apparently not any more...
/// DMA4 is reserved for cascading.
static CHANNELS: [Channel; 8] = [
    Channel::new(0, null_mut()),
    Channel::new(0, null_mut()),
    Channel::new(0, null_mut()),
    Channel::new(0, null_mut()),
    Channel::new(1, CASCADE.as_ptr().cast_mut().cast()),
    Channel::new(0, null_mut()),
    Channel::new(0, null_mut()),
    Channel::new(0, null_mut()),
];

// The lock inside a seq_file has empty structures without lockdep.
#[allow(improper_ctypes)]
extern "C" {
    // The messages, in dma_helpers.c.
    fn lupos_dma_warn_free(dmanr: c_uint, exists: bool);
    fn lupos_dma_print(m: *mut seq_file, channel: c_int, device_id: *const c_char);
}

/// Request and reserve a system DMA channel.
///
/// `device_id` is the reserving device ID string, used in /proc/dma.
///
/// # Safety
/// `device_id` stays valid until the channel is free.
#[no_mangle]
pub unsafe extern "C" fn request_dma(dmanr: c_uint, device_id: *const c_char) -> c_int {
    let Some(channel) = CHANNELS.get(dmanr as usize) else {
        return -EINVAL;
    };

    if channel.lock.swap(1, SeqCst) != 0 {
        return -EBUSY;
    }

    channel.device_id.store(device_id.cast_mut(), Relaxed);

    // old flag was 0, now contains 1 to indicate busy
    0
}

/// Free a reserved system DMA channel.
#[no_mangle]
pub extern "C" fn free_dma(dmanr: c_uint) {
    let channel = CHANNELS.get(dmanr as usize);

    if channel.is_none_or(|channel| channel.lock.swap(0, SeqCst) == 0) {
        // SAFETY: The function has no requirements.
        unsafe { lupos_dma_warn_free(dmanr, channel.is_some()) };
    }
}

/// `proc_dma_show()`, for the file in dma_helpers.c.
///
/// # Safety
/// `m` is valid.
#[no_mangle]
pub(crate) unsafe extern "C" fn lupos_dma_show(m: *mut seq_file) {
    for (i, channel) in (0..).zip(&CHANNELS) {
        if channel.lock.load(Relaxed) != 0 {
            // SAFETY: Guaranteed by the caller, and by that of `request_dma()`.
            unsafe { lupos_dma_print(m, i, channel.device_id.load(Relaxed)) };
        }
    }
}
