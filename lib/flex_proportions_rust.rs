// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for floating proportions.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "flex_proportions.rs"]
mod implementation;

/// The structures of the C headers.
mod layout {
    pub(crate) use kernel::bindings::{fprop_global, fprop_local_percpu, percpu_counter};
}

pub use implementation::*;
