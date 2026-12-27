// SPDX-License-Identifier: GPL-2.0-or-later
/* Rewritten by Rusty Russell, on the backs of many others...
   Copyright (C) 2001 Rusty Russell, 2002 Rusty Russell IBM.

*/

use core::ffi::{c_int, c_uint, c_void};
use core::mem::size_of;

use crate::layout::exception_table_entry;

type Entry = exception_table_entry;

/// `SYSTEM_FREEING_INITMEM` of `enum system_states`.
const SYSTEM_FREEING_INITMEM: c_uint = 2;

extern "C" {
    static __start___ex_table: [Entry; 0];
    static __stop___ex_table: [Entry; 0];
    static _stext: [u8; 0];
    static _etext: [u8; 0];
    static _sinittext: [u8; 0];
    static _einittext: [u8; 0];
    static system_state: c_uint;
    /// Cleared by build time tools if the table is already sorted.
    static main_extable_sort_needed: u32;

    fn sort_extable(start: *const Entry, finish: *const Entry);
    fn search_extable(base: *const Entry, num: usize, value: usize) -> *const Entry;
    fn rcu_is_watching() -> bool;
    fn ct_nmi_enter();
    fn ct_nmi_exit();

    // The message, and what may be off in the configuration, in extable_helpers.c.
    fn lupos_extable_print_sorting();
    fn lupos_extable_search_module(addr: usize) -> *const Entry;
    fn lupos_extable_search_bpf(addr: usize) -> *const Entry;
    fn lupos_extable_module_text(addr: usize) -> bool;
    fn lupos_extable_ftrace_trampoline(addr: usize) -> bool;
    fn lupos_extable_kprobe_slot(addr: usize) -> bool;
    fn lupos_extable_bpf_text(addr: usize) -> bool;
}

/// Whether `addr` is from `start` up to `end`, two symbols of the linker script.
fn between(addr: usize, start: *const [u8; 0], end: *const [u8; 0]) -> bool {
    (start as usize..end as usize).contains(&addr)
}

/// `is_kernel_text()`.
fn is_kernel_text(addr: usize) -> bool {
    between(addr, &raw const _stext, &raw const _etext)
}

/// `is_kernel_inittext()`.
fn is_kernel_inittext(addr: usize) -> bool {
    between(addr, &raw const _sinittext, &raw const _einittext)
}

/// The built-in table and the number of its entries.
fn main_table() -> (*const Entry, usize) {
    let start = (&raw const __start___ex_table).cast::<Entry>();
    let bytes = &raw const __stop___ex_table as usize - start as usize;

    (start, bytes / size_of::<Entry>())
}

/// Sort the kernel's built-in exception table
#[no_mangle]
#[link_section = ".init.text"]
pub extern "C" fn sort_main_extable() {
    let (start, len) = main_table();

    // SAFETY: Called once at boot, and the table is as long as this.
    unsafe {
        if (&raw const main_extable_sort_needed).read_volatile() != 0 && len > 0 {
            lupos_extable_print_sorting();
            sort_extable(start, start.add(len));
        }
    }
}

/// Given an address, look for it in the kernel exception table
#[no_mangle]
pub extern "C" fn search_kernel_exception_table(addr: usize) -> *const Entry {
    let (start, len) = main_table();

    // SAFETY: The table is as long as this.
    unsafe { search_extable(start, len, addr) }
}

/// Given an address, look for it in the exception tables.
#[no_mangle]
pub extern "C" fn search_exception_tables(addr: usize) -> *const Entry {
    let mut e = search_kernel_exception_table(addr);

    // SAFETY: These functions have no requirements.
    unsafe {
        if e.is_null() {
            e = lupos_extable_search_module(addr);
        }
        if e.is_null() {
            e = lupos_extable_search_bpf(addr);
        }
    }
    e
}

/// Is this the text of the kernel itself, without modules?
#[no_mangle]
pub extern "C" fn core_kernel_text(addr: usize) -> c_int {
    // SAFETY: Only the boot changes the state.
    let state = unsafe { (&raw const system_state).read_volatile() };

    c_int::from(is_kernel_text(addr) || state < SYSTEM_FREEING_INITMEM && is_kernel_inittext(addr))
}

/// Is this text, now or while the kernel booted?
#[no_mangle]
pub extern "C" fn __kernel_text_address(addr: usize) -> c_int {
    // There might be init symbols in saved stacktraces.
    // Give those symbols a chance to be printed in
    // backtraces (such as lockdep traces).
    //
    // Since we are after the module-symbols check, there's
    // no danger of address overlap:
    c_int::from(kernel_text_address(addr) != 0 || is_kernel_inittext(addr))
}

/// Is this text of the kernel, a module, ftrace, kprobes or BPF?
#[no_mangle]
pub extern "C" fn kernel_text_address(addr: usize) -> c_int {
    if core_kernel_text(addr) != 0 {
        return 1;
    }

    // SAFETY: These functions have no requirements, except that RCU is watching.
    unsafe {
        // If a stack dump happens while RCU is not watching, then
        // RCU needs to be notified that it requires to start
        // watching again. This can happen either by tracing that
        // triggers a stack trace, or a WARN() that happens during
        // coming back from idle, or cpu on or offlining.
        //
        // is_module_text_address() as well as the kprobe slots,
        // is_bpf_text_address() and is_bpf_image_address require
        // RCU to be watching.
        let no_rcu = !rcu_is_watching();

        // Treat this like an NMI as it can happen anywhere
        if no_rcu {
            ct_nmi_enter();
        }

        let ret = lupos_extable_module_text(addr)
            || lupos_extable_ftrace_trampoline(addr)
            || lupos_extable_kprobe_slot(addr)
            || lupos_extable_bpf_text(addr);

        if no_rcu {
            ct_nmi_exit();
        }

        c_int::from(ret)
    }
}

/// Is this a function of the kernel or a module? Function pointers are addresses here,
/// not descriptors.
#[no_mangle]
pub extern "C" fn func_ptr_is_kernel_text(ptr: *mut c_void) -> c_int {
    let addr = ptr as usize;

    if core_kernel_text(addr) != 0 {
        return 1;
    }
    // SAFETY: The function has no requirements.
    c_int::from(unsafe { lupos_extable_module_text(addr) })
}
