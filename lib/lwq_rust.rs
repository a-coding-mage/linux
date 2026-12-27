// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the light-weight single-linked queue.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained `lwq.c` translation unit.

#[path = "../rust/ffi_export.rs"]
mod ffi_export;
#[path = "lwq.rs"]
mod implementation;

pub use implementation::*;

ffi_export::export_symbol!(__lwq_dequeue, __lwq_dequeue, "GPL", "");
ffi_export::export_symbol!(lwq_dequeue_all, lwq_dequeue_all, "GPL", "");
