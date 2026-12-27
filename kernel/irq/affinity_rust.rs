// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the spreading of interrupts.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "affinity.rs"]
mod implementation;

/// The structures of the C headers.
mod layout {
    pub(crate) use kernel::bindings::{cpumask, irq_affinity, irq_affinity_desc};
}

pub use implementation::*;
