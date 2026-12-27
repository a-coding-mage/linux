// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for constant-time comparison.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../../rust/ffi_export.rs"]
mod ffi_export;
#[path = "memneq.rs"]
mod implementation;

pub use implementation::*;

ffi_export::export_symbol!(__crypto_memneq, __crypto_memneq, "", "");
