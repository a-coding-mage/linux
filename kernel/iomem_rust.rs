// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for memremap().
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../rust/ffi_export.rs"]
mod ffi_export;
#[path = "iomem.rs"]
mod implementation;

/// The structures of the C headers.
mod layout {
    pub(crate) use kernel::bindings::device;
}

pub use implementation::*;

ffi_export::export_symbol!(memremap, memremap, "", "");
ffi_export::export_symbol!(memunmap, memunmap, "", "");
ffi_export::export_symbol!(devm_memremap, devm_memremap, "", "");
ffi_export::export_symbol!(devm_memunmap, devm_memunmap, "", "");
