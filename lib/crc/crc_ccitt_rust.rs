// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for CRC-CCITT.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../../rust/ffi_export.rs"]
mod ffi_export;
#[path = "crc-ccitt.rs"]
mod implementation;

pub use implementation::*;

ffi_export::export_symbol!(crc_ccitt_table, crc_ccitt_table, "", "");
ffi_export::export_symbol!(crc_ccitt, crc_ccitt, "", "");

// As in C, .modinfo is a sequence of NUL-terminated strings.
#[used]
#[link_section = ".modinfo"]
static MODINFO: [u8; 100] = *b"crc_ccitt.description=CRC-CCITT calculations\0crc_ccitt.file=lib/crc/crc-ccitt\0crc_ccitt.license=GPL\0";
