// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for scatterlist pools.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../rust/ffi_export.rs"]
mod ffi_export;
#[path = "sg_pool.rs"]
mod implementation;

pub use implementation::*;

ffi_export::export_symbol!(sg_free_table_chained, sg_free_table_chained, "GPL", "");
ffi_export::export_symbol!(sg_alloc_table_chained, sg_alloc_table_chained, "GPL", "");
