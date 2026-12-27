// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for register sets.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../rust/ffi_export.rs"]
mod ffi_export;
#[path = "regset.rs"]
mod implementation;

pub use implementation::*;

ffi_export::export_symbol!(regset_get, regset_get, "", "");
ffi_export::export_symbol!(regset_get_alloc, regset_get_alloc, "", "");
