// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the handling of spurious interrupts.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "spurious.rs"]
mod implementation;

/// The structures of the C headers.
mod layout {
    pub(crate) use kernel::bindings::{irq_desc, irqaction};
}

pub use implementation::*;
