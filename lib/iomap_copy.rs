// SPDX-License-Identifier: GPL-2.0-only
/*
 * Copyright 2006 PathScale, Inc.  All Rights Reserved.
 */

use core::arch::asm;

/// Copy data from MMIO space to kernel space, in 32-bit units. `count` is the
/// number of 32-bit quantities to copy.
///
/// Copy data from MMIO space to kernel space, in units of 32 bits at a time. Order
/// of access is not guaranteed, nor is a memory barrier performed afterwards.
///
/// # Safety
/// `from` is mapped device memory and `to` is memory, both of this size.
#[no_mangle]
pub unsafe extern "C" fn __ioread32_copy(to: *mut u32, from: *const u32, count: usize) {
    for i in 0..count {
        let value: u32;

        // SAFETY: Guaranteed by the caller. This is __raw_readl(): one plain `mov`,
        // which a hypervisor can emulate.
        unsafe {
            asm!("mov {:e}, dword ptr [{}]", out(reg) value, in(reg) from.add(i),
                 options(nostack, readonly, preserves_flags));
            to.add(i).write(value);
        }
    }
}

/// Copy data to MMIO space, in 64-bit units. `count` is the number of 64-bit
/// quantities to copy.
///
/// Copy data from kernel space to MMIO space, in units of 64 bits at a time. Order
/// of access is not guaranteed, nor is a memory barrier performed afterwards.
///
/// # Safety
/// `to` is mapped device memory and `from` is memory, both of this size.
#[no_mangle]
pub unsafe extern "C" fn __iowrite64_copy(to: *mut u64, from: *const u64, count: usize) {
    for i in 0..count {
        // SAFETY: Guaranteed by the caller. This is __raw_writeq().
        unsafe {
            let value = from.add(i).read();

            asm!("mov qword ptr [{}], {}", in(reg) to.add(i), in(reg) value,
                 options(nostack, preserves_flags));
        }
    }
}
