// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the object pool.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../rust/ffi_export.rs"]
mod ffi_export;
#[path = "objpool.rs"]
mod implementation;

pub use implementation::*;

ffi_export::export_symbol!(objpool_init, objpool_init, "GPL", "");
ffi_export::export_symbol!(objpool_free, objpool_free, "GPL", "");
ffi_export::export_symbol!(objpool_drop, objpool_drop, "GPL", "");
ffi_export::export_symbol!(objpool_fini, objpool_fini, "GPL", "");
