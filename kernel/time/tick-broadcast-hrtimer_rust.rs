// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the broadcast device that uses a high resolution timer.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "tick-broadcast-hrtimer.rs"]
mod implementation;

/// The structures of the C headers.
mod layout {
    pub(crate) use kernel::bindings::{clock_event_device, cpumask, hrtimer, hrtimer_restart};
}

pub use implementation::*;
