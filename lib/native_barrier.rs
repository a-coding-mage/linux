// SPDX-License-Identifier: GPL-2.0
//! The full memory barrier between CPUs for Rust owners, on x86-64.

use core::arch::asm;

/// `smp_mb()`.
///
/// `fence(SeqCst)` orders the same, but as `mfence`, which takes much longer than the
/// locked instruction of the kernel.
#[inline(always)]
pub(crate) fn smp_mb() {
    // SAFETY: This adds nothing to a word below the stack, which has no red zone in the kernel.
    unsafe { asm!("lock addl $0, -4(%rsp)", options(att_syntax)) };
}
