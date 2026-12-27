// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for clock event devices.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../../rust/ffi_export.rs"]
mod ffi_export;
#[path = "clockevents.rs"]
mod implementation;
#[path = "../../lib/native_warn.rs"]
mod warn;

/// The structures of the C headers.
mod layout {
    pub(crate) use kernel::bindings::{clock_event_device, cpumask, list_head, module};

    /// `struct tick_device` of `tick-sched.h`; checked in clockevents_helpers.c.
    #[allow(non_camel_case_types)]
    #[repr(C)]
    pub(crate) struct tick_device {
        pub(crate) evtdev: *mut clock_event_device,
        pub(crate) mode: core::ffi::c_uint,
    }
}

pub use implementation::*;

ffi_export::export_symbol!(clockevent_delta2ns, clockevent_delta2ns, "GPL", "");
ffi_export::export_symbol!(
    clockevents_unbind_device,
    clockevents_unbind_device,
    "GPL",
    ""
);
ffi_export::export_symbol!(
    clockevents_register_device,
    clockevents_register_device,
    "GPL",
    ""
);
ffi_export::export_symbol!(
    clockevents_config_and_register,
    clockevents_config_and_register,
    "GPL",
    ""
);
