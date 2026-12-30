// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the tick that stops when a CPU is idle.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../../rust/ffi_export.rs"]
mod ffi_export;
#[path = "tick-sched.rs"]
mod implementation;
#[path = "../../lib/native_warn.rs"]
mod warn;

/// The structures of the C headers.
mod layout {
    #[cfg(CONFIG_NO_HZ_FULL)]
    pub(crate) use kernel::bindings::{atomic_t, signal_struct, task_struct};
    pub(crate) use kernel::bindings::{
        clock_event_device, hrtimer, hrtimer_restart, pt_regs, tick_sched,
    };
}

pub use implementation::*;

ffi_export::export_symbol!(tick_nohz_is_active, tick_nohz_is_active, "GPL", "");
#[cfg(CONFIG_NO_HZ_FULL)]
ffi_export::export_symbol!(tick_nohz_dep_set_cpu, tick_nohz_dep_set_cpu, "GPL", "");
#[cfg(CONFIG_NO_HZ_FULL)]
ffi_export::export_symbol!(tick_nohz_dep_clear_cpu, tick_nohz_dep_clear_cpu, "GPL", "");
#[cfg(CONFIG_NO_HZ_FULL)]
ffi_export::export_symbol!(tick_nohz_dep_set_task, tick_nohz_dep_set_task, "GPL", "");
#[cfg(CONFIG_NO_HZ_FULL)]
ffi_export::export_symbol!(
    tick_nohz_dep_clear_task,
    tick_nohz_dep_clear_task,
    "GPL",
    ""
);
