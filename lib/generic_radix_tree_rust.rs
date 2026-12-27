// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the generic radix tree.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../rust/ffi_export.rs"]
mod ffi_export;
#[path = "generic-radix-tree.rs"]
mod implementation;

pub use implementation::*;

ffi_export::export_symbol!(__genradix_ptr, __genradix_ptr, "", "");
ffi_export::export_symbol!(__genradix_ptr_alloc, __genradix_ptr_alloc, "", "");
ffi_export::export_symbol!(__genradix_iter_peek, __genradix_iter_peek, "", "");
ffi_export::export_symbol!(__genradix_iter_peek_prev, __genradix_iter_peek_prev, "", "");
ffi_export::export_symbol!(__genradix_prealloc, __genradix_prealloc, "", "");
ffi_export::export_symbol!(__genradix_free, __genradix_free, "", "");
