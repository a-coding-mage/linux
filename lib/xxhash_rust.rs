// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the xxHash functions.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../rust/ffi_export.rs"]
mod ffi_export;
#[path = "xxhash.rs"]
mod implementation;

pub use implementation::*;

ffi_export::export_symbol!(xxh32, xxh32, "", "");
ffi_export::export_symbol!(xxh64, xxh64, "", "");
ffi_export::export_symbol!(xxh64_reset, xxh64_reset, "", "");
ffi_export::export_symbol!(xxh64_update, xxh64_update, "", "");
ffi_export::export_symbol!(xxh64_digest, xxh64_digest, "", "");

// As in C, .modinfo is a sequence of NUL-terminated strings.
#[used]
#[link_section = ".modinfo"]
static MODINFO: [u8; 77] =
    *b"xxhash.description=xxHash\0xxhash.file=lib/xxhash\0xxhash.license=Dual BSD/GPL\0";
