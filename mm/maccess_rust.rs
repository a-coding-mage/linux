// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for accesses to memory that may be invalid.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained `maccess.c` translation unit.

#[path = "../rust/ffi_export.rs"]
mod ffi_export;
#[path = "maccess.rs"]
mod implementation;

pub use implementation::*;

ffi_export::export_symbol!(copy_from_kernel_nofault, copy_from_kernel_nofault, "GPL", "");
ffi_export::export_symbol!(copy_from_user_nofault, copy_from_user_nofault, "GPL", "");
ffi_export::export_symbol!(copy_to_user_nofault, copy_to_user_nofault, "GPL", "");
ffi_export::export_symbol!(__copy_overflow, __copy_overflow, "", "");
