// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for tracked numbers of the BPF verifier.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "tnum.rs"]
mod implementation;

pub use implementation::*;
