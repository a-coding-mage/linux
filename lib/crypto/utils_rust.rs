// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the crypto library utility functions.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../../rust/ffi_export.rs"]
mod ffi_export;
#[path = "utils.rs"]
mod implementation;

pub use implementation::*;

ffi_export::export_symbol!(__crypto_xor, __crypto_xor, "GPL", "");

// As in C, .modinfo is a sequence of NUL-terminated strings.
#[used]
#[link_section = ".modinfo"]
static MODINFO: [u8; 133] = *b"libcryptoutils.description=Crypto library utility functions\0libcryptoutils.file=lib/crypto/libcryptoutils\0libcryptoutils.license=GPL\0";
