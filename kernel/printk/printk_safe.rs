// SPDX-License-Identifier: GPL-2.0-or-later
/*
 * printk_safe.c - Safe printk for printk-deadlock-prone contexts
 */

// The counters live in kernel/printk/printk_safe_helpers.c: one is per-CPU, and
// both need the architecture's atomic operations.

use core::ffi::{c_char, c_int, c_void};

/// `va_list` as a function argument, passed on unchanged. It is a pointer on
/// every architecture that RUST_PRINTK_SAFE allows.
type VaListArg = *mut c_void;

extern "C" {
    fn lupos_printk_force_console_add(delta: c_int);
    fn lupos_printk_force_console_read() -> c_int;
    fn lupos_printk_context_inc();
    fn lupos_printk_context_dec();
    fn lupos_printk_context_read() -> c_int;
    fn lupos_printk_cant_migrate();
    fn lupos_printk_force_legacy_kthread() -> bool;
    fn lupos_printk_in_nmi() -> bool;
    fn lupos_printk_is_cpu_sync_owner() -> bool;
    fn vprintk_default(fmt: *const c_char, args: VaListArg) -> c_int;
}

#[cfg(CONFIG_KGDB_KDB)]
extern "C" {
    fn lupos_printk_kdb_trapped() -> bool;
    fn lupos_printk_vkdb(fmt: *const c_char, args: VaListArg) -> c_int;
}

/// Starts a context where printk messages are never suppressed.
#[no_mangle]
pub extern "C" fn printk_force_console_enter() {
    // SAFETY: atomic update of a static counter.
    unsafe { lupos_printk_force_console_add(1) }
}

/// Ends a context where printk messages are never suppressed.
#[no_mangle]
pub extern "C" fn printk_force_console_exit() {
    // SAFETY: atomic update of a static counter.
    unsafe { lupos_printk_force_console_add(-1) }
}

/// Reports whether printk messages must not be suppressed.
#[no_mangle]
pub extern "C" fn is_printk_force_console() -> bool {
    // SAFETY: atomic read of a static counter.
    unsafe { lupos_printk_force_console_read() != 0 }
}

/* Can be preempted by NMI. */
/// Enters a printk-safe context on this CPU.
#[no_mangle]
pub extern "C" fn __printk_safe_enter() {
    // SAFETY: a single per-CPU increment.
    unsafe { lupos_printk_context_inc() }
}

/* Can be preempted by NMI. */
/// Leaves a printk-safe context on this CPU.
#[no_mangle]
pub extern "C" fn __printk_safe_exit() {
    // SAFETY: a single per-CPU decrement.
    unsafe { lupos_printk_context_dec() }
}

/// Defers console output on this CPU. The caller must not migrate.
#[no_mangle]
pub extern "C" fn __printk_deferred_enter() {
    // SAFETY: only checks the current context.
    unsafe { lupos_printk_cant_migrate() };
    __printk_safe_enter();
}

/// Ends __printk_deferred_enter().
#[no_mangle]
pub extern "C" fn __printk_deferred_exit() {
    // SAFETY: only checks the current context.
    unsafe { lupos_printk_cant_migrate() };
    __printk_safe_exit();
}

/// Reports whether legacy console printing must be deferred.
#[no_mangle]
pub extern "C" fn is_printk_legacy_deferred() -> bool {
    /*
     * The per-CPU variable @printk_context can be read safely in any
     * context. CPU migration is always disabled when set.
     *
     * A context holding the printk_cpu_sync must not spin waiting for
     * another CPU. For legacy printing, it could be the console_lock
     * or the port lock.
     */
    // SAFETY: the leaves only read state and may be called in any context.
    unsafe {
        lupos_printk_force_legacy_kthread()
            || lupos_printk_context_read() != 0
            || lupos_printk_in_nmi()
            || lupos_printk_is_cpu_sync_owner()
    }
}

/// Prints a message.
///
/// # Safety
/// `args` matches the format string `fmt`.
#[no_mangle]
pub unsafe extern "C" fn vprintk(fmt: *const c_char, args: VaListArg) -> c_int {
    // SAFETY: fmt and args are passed on unchanged, to one function only.
    unsafe {
        /* Allow to pass printk() to kdb but avoid a recursion. */
        #[cfg(CONFIG_KGDB_KDB)]
        if lupos_printk_kdb_trapped() {
            return lupos_printk_vkdb(fmt, args);
        }
        vprintk_default(fmt, args)
    }
}
