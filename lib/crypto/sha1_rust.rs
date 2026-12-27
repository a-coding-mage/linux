// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for SHA-1 and HMAC-SHA1.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../../rust/ffi_export.rs"]
mod ffi_export;
#[path = "sha1.rs"]
mod implementation;
#[path = "memzero.rs"]
mod memzero;
#[path = "merkle_damgard.rs"]
mod merkle_damgard;

pub use implementation::*;

ffi_export::export_symbol!(sha1_init, sha1_init, "GPL", "");
ffi_export::export_symbol!(sha1_update, sha1_update, "GPL", "");
ffi_export::export_symbol!(sha1_final, sha1_final, "GPL", "");
ffi_export::export_symbol!(sha1, sha1, "GPL", "");
ffi_export::export_symbol!(hmac_sha1_preparekey, hmac_sha1_preparekey, "GPL", "");
ffi_export::export_symbol!(hmac_sha1_init, hmac_sha1_init, "GPL", "");
ffi_export::export_symbol!(
    hmac_sha1_init_usingrawkey,
    hmac_sha1_init_usingrawkey,
    "GPL",
    ""
);
ffi_export::export_symbol!(hmac_sha1_final, hmac_sha1_final, "GPL", "");
ffi_export::export_symbol!(hmac_sha1, hmac_sha1, "GPL", "");
ffi_export::export_symbol!(hmac_sha1_usingrawkey, hmac_sha1_usingrawkey, "GPL", "");
