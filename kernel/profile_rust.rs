// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the simple kernel profiler.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../rust/ffi_export.rs"]
mod ffi_export;
#[path = "profile.rs"]
mod implementation;

pub use implementation::*;

ffi_export::export_symbol!(prof_on, prof_on, "GPL", "");
ffi_export::export_symbol!(profile_hits, profile_hits, "GPL", "");
