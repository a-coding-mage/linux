// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for copies to and from device memory.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../rust/ffi_export.rs"]
mod ffi_export;
#[path = "iomap_copy.rs"]
mod implementation;

pub use implementation::*;

ffi_export::export_symbol!(__ioread32_copy, __ioread32_copy, "GPL", "");
ffi_export::export_symbol!(__iowrite64_copy, __iowrite64_copy, "GPL", "");
