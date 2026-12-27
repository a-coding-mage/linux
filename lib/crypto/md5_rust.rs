// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for MD5 and HMAC-MD5.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../../rust/ffi_export.rs"]
mod ffi_export;
#[path = "md5.rs"]
mod implementation;
#[path = "memzero.rs"]
mod memzero;
#[path = "merkle_damgard.rs"]
mod merkle_damgard;

pub use implementation::*;

ffi_export::export_symbol!(md5_init, md5_init, "GPL", "");
ffi_export::export_symbol!(md5_update, md5_update, "GPL", "");
ffi_export::export_symbol!(md5_final, md5_final, "GPL", "");
ffi_export::export_symbol!(md5, md5, "GPL", "");
ffi_export::export_symbol!(hmac_md5_preparekey, hmac_md5_preparekey, "GPL", "");
ffi_export::export_symbol!(hmac_md5_init, hmac_md5_init, "GPL", "");
ffi_export::export_symbol!(
    hmac_md5_init_usingrawkey,
    hmac_md5_init_usingrawkey,
    "GPL",
    ""
);
ffi_export::export_symbol!(hmac_md5_final, hmac_md5_final, "GPL", "");
ffi_export::export_symbol!(hmac_md5, hmac_md5, "GPL", "");
ffi_export::export_symbol!(hmac_md5_usingrawkey, hmac_md5_usingrawkey, "GPL", "");

// As in C, .modinfo is a sequence of NUL-terminated strings.
#[used]
#[link_section = ".modinfo"]
static MODINFO: [u8; 103] = *b"libmd5.description=MD5 and HMAC-MD5 library functions\0libmd5.file=lib/crypto/libmd5\0libmd5.license=GPL\0";
