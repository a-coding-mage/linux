// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the GHASH and POLYVAL hashes.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../../rust/ffi_export.rs"]
mod ffi_export;
#[path = "gf128hash.rs"]
mod implementation;
#[path = "memzero.rs"]
mod memzero;

pub use implementation::*;

ffi_export::export_symbol!(ghash_preparekey, ghash_preparekey, "GPL", "");
ffi_export::export_symbol!(ghash_update, ghash_update, "GPL", "");
ffi_export::export_symbol!(ghash_final, ghash_final, "GPL", "");
ffi_export::export_symbol!(polyval_preparekey, polyval_preparekey, "GPL", "");
ffi_export::export_symbol!(polyval_update, polyval_update, "GPL", "");
ffi_export::export_symbol!(polyval_final, polyval_final, "GPL", "");
