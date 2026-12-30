// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the broadcast of ticks to CPUs whose timer stops.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../../rust/ffi_export.rs"]
mod ffi_export;
#[path = "tick-broadcast.rs"]
mod implementation;
#[path = "../../lib/native_warn.rs"]
mod warn;

/// The structures of the C headers.
mod layout {
    pub(crate) use kernel::bindings::{clock_event_device, cpumask, module};

    /// `struct tick_device` of `tick-sched.h`; checked in clockevents_helpers.c.
    #[allow(non_camel_case_types)]
    #[repr(C)]
    pub struct tick_device {
        pub(crate) evtdev: *mut clock_event_device,
        pub(crate) mode: core::ffi::c_uint,
    }
}

pub use implementation::*;

ffi_export::export_symbol!(tick_broadcast_control, tick_broadcast_control, "GPL", "");
