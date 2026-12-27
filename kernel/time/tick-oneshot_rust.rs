// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for one-shot ticks.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "tick-oneshot.rs"]
mod implementation;

/// The structures of the C headers.
mod layout {
    pub(crate) use kernel::bindings::clock_event_device;

    /// `struct tick_device` of `tick-sched.h`; checked in clockevents_helpers.c.
    #[allow(non_camel_case_types)]
    #[repr(C)]
    pub(crate) struct tick_device {
        pub(crate) evtdev: *mut clock_event_device,
        pub(crate) mode: core::ffi::c_uint,
    }
}

pub use implementation::*;
