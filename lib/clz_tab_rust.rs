// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the leading-zeros table.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "clz_tab.rs"]
mod implementation;

pub use implementation::*;
