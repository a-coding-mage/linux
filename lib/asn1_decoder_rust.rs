// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the ASN.1 decoder.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../rust/ffi_export.rs"]
mod ffi_export;
#[path = "asn1_decoder.rs"]
mod implementation;

pub use implementation::*;

ffi_export::export_symbol!(asn1_ber_decoder, asn1_ber_decoder, "GPL", "");
