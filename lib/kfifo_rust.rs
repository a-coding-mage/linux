// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the generic FIFO.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../rust/ffi_export.rs"]
mod ffi_export;
#[path = "kfifo.rs"]
mod implementation;

pub use implementation::*;

ffi_export::export_symbol!(__kfifo_alloc_node, __kfifo_alloc_node, "", "");
ffi_export::export_symbol!(__kfifo_free, __kfifo_free, "", "");
ffi_export::export_symbol!(__kfifo_init, __kfifo_init, "", "");
ffi_export::export_symbol!(__kfifo_in, __kfifo_in, "", "");
ffi_export::export_symbol!(__kfifo_out_peek, __kfifo_out_peek, "", "");
ffi_export::export_symbol!(__kfifo_out_linear, __kfifo_out_linear, "", "");
ffi_export::export_symbol!(__kfifo_out, __kfifo_out, "", "");
ffi_export::export_symbol!(__kfifo_from_user, __kfifo_from_user, "", "");
ffi_export::export_symbol!(__kfifo_to_user, __kfifo_to_user, "", "");
ffi_export::export_symbol!(__kfifo_dma_in_prepare, __kfifo_dma_in_prepare, "", "");
ffi_export::export_symbol!(__kfifo_dma_out_prepare, __kfifo_dma_out_prepare, "", "");
ffi_export::export_symbol!(__kfifo_max_r, __kfifo_max_r, "", "");
ffi_export::export_symbol!(__kfifo_len_r, __kfifo_len_r, "", "");
ffi_export::export_symbol!(__kfifo_in_r, __kfifo_in_r, "", "");
ffi_export::export_symbol!(__kfifo_out_peek_r, __kfifo_out_peek_r, "", "");
ffi_export::export_symbol!(__kfifo_out_linear_r, __kfifo_out_linear_r, "", "");
ffi_export::export_symbol!(__kfifo_out_r, __kfifo_out_r, "", "");
ffi_export::export_symbol!(__kfifo_skip_r, __kfifo_skip_r, "", "");
ffi_export::export_symbol!(__kfifo_from_user_r, __kfifo_from_user_r, "", "");
ffi_export::export_symbol!(__kfifo_to_user_r, __kfifo_to_user_r, "", "");
ffi_export::export_symbol!(__kfifo_dma_in_prepare_r, __kfifo_dma_in_prepare_r, "", "");
ffi_export::export_symbol!(__kfifo_dma_in_finish_r, __kfifo_dma_in_finish_r, "", "");
ffi_export::export_symbol!(__kfifo_dma_out_prepare_r, __kfifo_dma_out_prepare_r, "", "");
