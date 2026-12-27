// SPDX-License-Identifier: GPL-2.0-or-later
//! Clearing of secrets for the Rust crypto library.

use core::mem::size_of;

/// `memzero_explicit()`: clear memory that is not read again.
///
/// # Safety
/// `p` is valid for writes.
#[inline]
pub(crate) unsafe fn memzero_explicit<T>(p: *mut T) {
    // SAFETY: Guaranteed by the caller. The assembly is empty; it makes the
    // compiler assume that the memory is read.
    unsafe {
        p.cast::<u8>().write_bytes(0, size_of::<T>());
        core::arch::asm!("/* {0} */", in(reg) p, options(nostack, preserves_flags));
    }
}
