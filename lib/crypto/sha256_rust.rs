// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for SHA-224, SHA-256 and their HMACs.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../../rust/ffi_export.rs"]
mod ffi_export;
#[path = "sha256.rs"]
mod implementation;
#[path = "memzero.rs"]
mod memzero;
#[path = "merkle_damgard.rs"]
mod merkle_damgard;

pub use implementation::*;

ffi_export::export_symbol!(sha224_init, sha224_init, "GPL", "");
ffi_export::export_symbol!(sha256_init, sha256_init, "GPL", "");
ffi_export::export_symbol!(__sha256_update, __sha256_update, "", "");
ffi_export::export_symbol!(sha224_final, sha224_final, "", "");
ffi_export::export_symbol!(sha256_final, sha256_final, "", "");
ffi_export::export_symbol!(sha224, sha224, "", "");
ffi_export::export_symbol!(sha256, sha256, "", "");
ffi_export::export_symbol!(sha256_finup_2x, sha256_finup_2x, "GPL", "");
ffi_export::export_symbol!(
    sha256_finup_2x_is_optimized,
    sha256_finup_2x_is_optimized,
    "GPL",
    ""
);
ffi_export::export_symbol!(hmac_sha224_preparekey, hmac_sha224_preparekey, "GPL", "");
ffi_export::export_symbol!(hmac_sha256_preparekey, hmac_sha256_preparekey, "GPL", "");
ffi_export::export_symbol!(__hmac_sha256_init, __hmac_sha256_init, "GPL", "");
ffi_export::export_symbol!(
    hmac_sha224_init_usingrawkey,
    hmac_sha224_init_usingrawkey,
    "GPL",
    ""
);
ffi_export::export_symbol!(
    hmac_sha256_init_usingrawkey,
    hmac_sha256_init_usingrawkey,
    "GPL",
    ""
);
ffi_export::export_symbol!(hmac_sha224_final, hmac_sha224_final, "GPL", "");
ffi_export::export_symbol!(hmac_sha256_final, hmac_sha256_final, "GPL", "");
ffi_export::export_symbol!(hmac_sha224, hmac_sha224, "GPL", "");
ffi_export::export_symbol!(hmac_sha256, hmac_sha256, "GPL", "");
ffi_export::export_symbol!(hmac_sha224_usingrawkey, hmac_sha224_usingrawkey, "GPL", "");
ffi_export::export_symbol!(hmac_sha256_usingrawkey, hmac_sha256_usingrawkey, "GPL", "");
