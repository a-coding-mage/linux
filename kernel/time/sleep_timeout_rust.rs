// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the functions that sleep until a timeout.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../../rust/ffi_export.rs"]
mod ffi_export;
#[path = "sleep_timeout.rs"]
mod implementation;
#[path = "../../lib/native_warn.rs"]
mod warn;

/// The structures of the C headers.
mod layout {
    pub(crate) use kernel::bindings::{hrtimer, hrtimer_sleeper, task_struct, timer_list};
}

pub use implementation::*;

ffi_export::export_symbol!(schedule_timeout, schedule_timeout, "", "");
ffi_export::export_symbol!(
    schedule_timeout_interruptible,
    schedule_timeout_interruptible,
    "",
    ""
);
ffi_export::export_symbol!(schedule_timeout_killable, schedule_timeout_killable, "", "");
ffi_export::export_symbol!(
    schedule_timeout_uninterruptible,
    schedule_timeout_uninterruptible,
    "",
    ""
);
ffi_export::export_symbol!(schedule_timeout_idle, schedule_timeout_idle, "", "");
ffi_export::export_symbol!(
    schedule_hrtimeout_range_clock,
    schedule_hrtimeout_range_clock,
    "GPL",
    ""
);
ffi_export::export_symbol!(
    schedule_hrtimeout_range,
    schedule_hrtimeout_range,
    "GPL",
    ""
);
ffi_export::export_symbol!(schedule_hrtimeout, schedule_hrtimeout, "GPL", "");
ffi_export::export_symbol!(msleep, msleep, "", "");
ffi_export::export_symbol!(msleep_interruptible, msleep_interruptible, "", "");
ffi_export::export_symbol!(usleep_range_state, usleep_range_state, "", "");
