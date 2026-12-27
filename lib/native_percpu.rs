// SPDX-License-Identifier: GPL-2.0
//! Per-CPU variables and CPU masks for Rust owners, on x86-64 with SMP.

use core::arch::asm;
use core::ffi::c_uint;

extern "C" {
    /// The first word of the array.
    static __per_cpu_offset: usize;
    static nr_cpu_ids: c_uint;
    static __num_online_cpus: c_uint;
    static __cpu_possible_mask: usize;
    static __cpu_online_mask: usize;
    static __cpu_dying_mask: usize;
    /// A per-CPU variable.
    static cpu_number: i32;
}

/// `nr_cpu_ids`.
#[inline(always)]
pub(crate) fn nr_cpus() -> c_uint {
    // SAFETY: Only written during early boot.
    unsafe { nr_cpu_ids }
}

/// `num_online_cpus()`: only a snapshot.
#[inline(always)]
pub(crate) fn num_online() -> c_uint {
    // SAFETY: Always valid.
    unsafe { (&raw const __num_online_cpus).read_volatile() }
}

/// The CPUs in a mask, whose words `word` returns.
struct Cpus<F> {
    next: c_uint,
    word: F,
}

impl<F: Fn(usize) -> usize> Iterator for Cpus<F> {
    type Item = c_uint;

    #[inline]
    fn next(&mut self) -> Option<c_uint> {
        let nr = nr_cpus();

        while self.next < nr {
            let word = (self.word)((self.next / usize::BITS) as usize) >> (self.next % usize::BITS);

            if word != 0 {
                let cpu = self.next + word.trailing_zeros();
                self.next = cpu + 1;
                return (cpu < nr).then_some(cpu);
            }
            self.next = (self.next | (usize::BITS - 1)) + 1;
        }
        None
    }
}

/// `for_each_cpu()`.
///
/// # Safety
/// `mask` has a bit for each CPU while the iterator is in use.
#[inline]
pub(crate) unsafe fn cpus_in(mask: *const usize) -> impl Iterator<Item = c_uint> {
    let word = move |i| {
        // SAFETY: Guaranteed by the caller. The mask may change at any time.
        unsafe { mask.add(i).read_volatile() }
    };

    Cpus { next: 0, word }
}

/// `for_each_possible_cpu()`.
#[inline]
pub(crate) fn possible_cpus() -> impl Iterator<Item = c_uint> {
    // SAFETY: The mask is always valid.
    unsafe { cpus_in(&raw const __cpu_possible_mask) }
}

/// `for_each_online_cpu()`.
#[inline]
pub(crate) fn online_cpus() -> impl Iterator<Item = c_uint> {
    // SAFETY: The mask is always valid.
    unsafe { cpus_in(&raw const __cpu_online_mask) }
}

/// `for_each_cpu_or(cpu, cpu_online_mask, cpu_dying_mask)`.
#[inline]
pub(crate) fn online_or_dying_cpus() -> impl Iterator<Item = c_uint> {
    let word = |i| {
        // SAFETY: The masks have a bit for each CPU, and may change at any time.
        unsafe {
            (&raw const __cpu_online_mask).add(i).read_volatile()
                | (&raw const __cpu_dying_mask).add(i).read_volatile()
        }
    };

    Cpus { next: 0, word }
}

/// `per_cpu_ptr()`.
///
/// # Safety
/// `cpu` is a possible CPU.
#[inline(always)]
pub(crate) unsafe fn per_cpu_ptr<T>(var: *mut T, cpu: c_uint) -> *mut T {
    // SAFETY: Guaranteed by the caller.
    var.wrapping_byte_add(unsafe { *(&raw const __per_cpu_offset).add(cpu as usize) })
}

/// `this_cpu_read()`.
///
/// # Safety
/// `var` is a per-CPU variable.
#[inline(always)]
pub(crate) unsafe fn this_cpu_read(var: *const i32) -> i32 {
    let value;

    // SAFETY: Guaranteed by the caller.
    unsafe {
        asm!("mov {:e}, dword ptr gs:[{}]", out(reg) value, in(reg) var,
             options(nostack, preserves_flags));
    }
    value
}

/// `this_cpu_write()`.
///
/// # Safety
/// `var` is a per-CPU variable.
#[inline(always)]
pub(crate) unsafe fn this_cpu_write(var: *mut i32, value: i32) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        asm!("mov dword ptr gs:[{}], {:e}", in(reg) var, in(reg) value,
             options(nostack, preserves_flags));
    }
}

/// `raw_smp_processor_id()`.
#[inline(always)]
pub(crate) fn raw_cpu_id() -> c_uint {
    // SAFETY: The variable is per CPU, and only written before a CPU runs.
    unsafe { this_cpu_read(&raw const cpu_number) as c_uint }
}

/// `this_cpu_add()`.
///
/// # Safety
/// `var` is a per-CPU variable.
#[inline(always)]
pub(crate) unsafe fn this_cpu_add(var: *mut i32, amount: i32) {
    // SAFETY: Guaranteed by the caller.
    unsafe { asm!("add dword ptr gs:[{}], {:e}", in(reg) var, in(reg) amount, options(nostack)) }
}

/// `this_cpu_try_cmpxchg()`: returns the value found if it is not `old`.
///
/// # Safety
/// `var` is a per-CPU variable.
#[inline(always)]
pub(crate) unsafe fn this_cpu_try_cmpxchg(var: *mut i32, old: i32, new: i32) -> Result<(), i32> {
    let found: i32;

    // SAFETY: Guaranteed by the caller.
    unsafe {
        asm!("cmpxchg dword ptr gs:[{}], {:e}", in(reg) var, in(reg) new,
             inout("eax") old => found, options(nostack));
    }
    if found == old {
        Ok(())
    } else {
        Err(found)
    }
}
