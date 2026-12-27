// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the hash algorithm information.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../../rust/ffi_export.rs"]
mod ffi_export;
#[path = "hash_info.rs"]
mod implementation;

pub use implementation::*;

ffi_export::export_symbol!(hash_algo_name, hash_algo_name, "GPL", "");
ffi_export::export_symbol!(hash_digest_size, hash_digest_size, "GPL", "");
