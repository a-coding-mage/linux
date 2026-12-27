// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for bucket locks.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../rust/ffi_export.rs"]
mod ffi_export;
#[path = "bucket_locks.rs"]
mod implementation;
#[allow(dead_code)]
#[path = "native_percpu.rs"]
mod percpu;

pub use implementation::*;

ffi_export::export_symbol!(__alloc_bucket_spinlocks, __alloc_bucket_spinlocks, "", "");
ffi_export::export_symbol!(free_bucket_spinlocks, free_bucket_spinlocks, "", "");
