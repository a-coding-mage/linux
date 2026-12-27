// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the DMA channel allocator.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../rust/ffi_export.rs"]
mod ffi_export;
#[path = "dma.rs"]
mod implementation;

/// The structures of the C headers.
mod layout {
    pub(crate) use kernel::bindings::seq_file;
    pub(crate) use kernel::ffi::c_char;
}

pub use implementation::*;

ffi_export::export_symbol!(request_dma, request_dma, "", "");
ffi_export::export_symbol!(free_dma, free_dma, "", "");
