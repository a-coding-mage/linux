// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the BLAKE2b hash.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../../rust/ffi_export.rs"]
mod ffi_export;
#[path = "blake2b.rs"]
mod implementation;
#[path = "memzero.rs"]
mod memzero;

pub use implementation::*;

ffi_export::export_symbol!(blake2b_update, blake2b_update, "", "");
ffi_export::export_symbol!(blake2b_final, blake2b_final, "", "");
