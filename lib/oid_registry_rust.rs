// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the OID registry.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../rust/ffi_export.rs"]
mod ffi_export;
#[path = "oid_registry.rs"]
mod implementation;

pub use implementation::*;

ffi_export::export_symbol!(look_up_OID, look_up_OID, "GPL", "");
ffi_export::export_symbol!(parse_OID, parse_OID, "GPL", "");
ffi_export::export_symbol!(sprint_oid, sprint_oid, "GPL", "");
