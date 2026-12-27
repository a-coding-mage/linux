// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the BLAKE2s hash.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../../rust/ffi_export.rs"]
mod ffi_export;
#[path = "blake2s.rs"]
mod implementation;
#[path = "memzero.rs"]
mod memzero;

pub use implementation::*;

ffi_export::export_symbol!(blake2s_update, blake2s_update, "", "");
ffi_export::export_symbol!(blake2s_final, blake2s_final, "", "");
