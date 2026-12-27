// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the parser of firmware tables.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "fw_table.rs"]
mod implementation;

pub use implementation::*;
