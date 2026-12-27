// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the ARC4 cipher.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../../rust/ffi_export.rs"]
mod ffi_export;
#[path = "arc4.rs"]
mod implementation;

pub use implementation::*;

ffi_export::export_symbol!(arc4_setkey, arc4_setkey, "", "");
ffi_export::export_symbol!(arc4_crypt, arc4_crypt, "", "");

// As in C, .modinfo is a sequence of NUL-terminated strings.
#[used]
#[link_section = ".modinfo"]
static MODINFO: [u8; 94] = *b"libarc4.description=ARC4 Cipher Algorithm\0libarc4.file=lib/crypto/libarc4\0libarc4.license=GPL\0";
