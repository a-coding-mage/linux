// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the interval timers.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "itimer.rs"]
mod implementation;

/// The structures of the C headers.
mod layout {
    pub(crate) use kernel::bindings::{
        hrtimer, itimerspec64, pid, signal_struct, task_struct, timespec64,
    };
}

pub use implementation::*;
