// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for logical PIO.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "logic_pio.rs"]
mod implementation;

pub use implementation::*;
