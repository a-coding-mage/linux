// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the dynamic byte queue limits.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../rust/ffi_export.rs"]
mod ffi_export;
#[path = "dynamic_queue_limits.rs"]
mod implementation;

pub use implementation::*;

ffi_export::export_symbol!(dql_completed, dql_completed, "", "");
ffi_export::export_symbol!(dql_reset, dql_reset, "", "");
ffi_export::export_symbol!(dql_init, dql_init, "", "");
