// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the pending moves of interrupts.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "migration.rs"]
mod implementation;

/// The structures of the C headers.
mod layout {
    pub(crate) use kernel::bindings::{irq_common_data, irq_data, irq_desc};
}

pub use implementation::*;
