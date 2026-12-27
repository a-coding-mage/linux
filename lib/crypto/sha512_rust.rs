// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for SHA-384, SHA-512 and their HMACs.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../../rust/ffi_export.rs"]
mod ffi_export;
#[path = "sha512.rs"]
mod implementation;
#[path = "memzero.rs"]
mod memzero;
#[path = "merkle_damgard.rs"]
mod merkle_damgard;

pub use implementation::*;

ffi_export::export_symbol!(sha384_init, sha384_init, "GPL", "");
ffi_export::export_symbol!(sha512_init, sha512_init, "GPL", "");
ffi_export::export_symbol!(__sha512_update, __sha512_update, "GPL", "");
ffi_export::export_symbol!(sha384_final, sha384_final, "GPL", "");
ffi_export::export_symbol!(sha512_final, sha512_final, "GPL", "");
ffi_export::export_symbol!(sha384, sha384, "GPL", "");
ffi_export::export_symbol!(sha512, sha512, "GPL", "");
ffi_export::export_symbol!(hmac_sha384_preparekey, hmac_sha384_preparekey, "GPL", "");
ffi_export::export_symbol!(hmac_sha512_preparekey, hmac_sha512_preparekey, "GPL", "");
ffi_export::export_symbol!(__hmac_sha512_init, __hmac_sha512_init, "GPL", "");
ffi_export::export_symbol!(
    hmac_sha384_init_usingrawkey,
    hmac_sha384_init_usingrawkey,
    "GPL",
    ""
);
ffi_export::export_symbol!(
    hmac_sha512_init_usingrawkey,
    hmac_sha512_init_usingrawkey,
    "GPL",
    ""
);
ffi_export::export_symbol!(hmac_sha384_final, hmac_sha384_final, "GPL", "");
ffi_export::export_symbol!(hmac_sha512_final, hmac_sha512_final, "GPL", "");
ffi_export::export_symbol!(hmac_sha384, hmac_sha384, "GPL", "");
ffi_export::export_symbol!(hmac_sha512, hmac_sha512, "GPL", "");
ffi_export::export_symbol!(hmac_sha384_usingrawkey, hmac_sha384_usingrawkey, "GPL", "");
ffi_export::export_symbol!(hmac_sha512_usingrawkey, hmac_sha512_usingrawkey, "GPL", "");
