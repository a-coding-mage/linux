// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for circular number ranges of the BPF verifier.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../../rust/ffi_export.rs"]
mod ffi_export;
#[path = "cnum.rs"]
mod implementation;

pub use implementation::*;

ffi_export::export_symbol!(cnum32_umin, cnum32_umin, "GPL", "");
ffi_export::export_symbol!(cnum32_umax, cnum32_umax, "GPL", "");
ffi_export::export_symbol!(cnum64_umin, cnum64_umin, "GPL", "");
ffi_export::export_symbol!(cnum64_umax, cnum64_umax, "GPL", "");
