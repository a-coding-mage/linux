// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for printk in printk-deadlock-prone contexts.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained `printk_safe.c` translation unit.

#[path = "../../rust/ffi_export.rs"]
mod ffi_export;
#[path = "printk_safe.rs"]
mod implementation;

pub use implementation::*;

ffi_export::export_symbol!(vprintk, vprintk, "", "");
