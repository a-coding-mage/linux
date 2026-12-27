// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for CRC32 and CRC32C.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../../rust/ffi_export.rs"]
mod ffi_export;
#[path = "crc32-main.rs"]
mod implementation;

pub use implementation::*;

ffi_export::export_symbol!(crc32_le, crc32_le, "", "");
ffi_export::export_symbol!(crc32_be, crc32_be, "", "");
ffi_export::export_symbol!(crc32c, crc32c, "", "");
