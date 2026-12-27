// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the general purpose allocator.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../rust/ffi_export.rs"]
mod ffi_export;
#[path = "genalloc.rs"]
mod implementation;
#[allow(dead_code)]
#[path = "native_list.rs"]
mod list;
#[path = "native_warn.rs"]
#[allow(unused_macros, unused_imports)]
mod warn;

/// The structures and constants of the C headers.
mod layout {
    pub(crate) use kernel::bindings::{device, spinlock_t, GFP_KERNEL};
}

pub use implementation::*;

ffi_export::export_symbol!(gen_pool_create, gen_pool_create, "", "");
ffi_export::export_symbol!(gen_pool_add_owner, gen_pool_add_owner, "", "");
ffi_export::export_symbol!(gen_pool_virt_to_phys, gen_pool_virt_to_phys, "", "");
ffi_export::export_symbol!(gen_pool_destroy, gen_pool_destroy, "", "");
ffi_export::export_symbol!(gen_pool_alloc_algo_owner, gen_pool_alloc_algo_owner, "", "");
ffi_export::export_symbol!(gen_pool_dma_alloc, gen_pool_dma_alloc, "", "");
ffi_export::export_symbol!(gen_pool_dma_alloc_algo, gen_pool_dma_alloc_algo, "", "");
ffi_export::export_symbol!(gen_pool_dma_alloc_align, gen_pool_dma_alloc_align, "", "");
ffi_export::export_symbol!(gen_pool_dma_zalloc, gen_pool_dma_zalloc, "", "");
ffi_export::export_symbol!(gen_pool_dma_zalloc_algo, gen_pool_dma_zalloc_algo, "", "");
ffi_export::export_symbol!(gen_pool_dma_zalloc_align, gen_pool_dma_zalloc_align, "", "");
ffi_export::export_symbol!(gen_pool_free_owner, gen_pool_free_owner, "", "");
ffi_export::export_symbol!(gen_pool_for_each_chunk, gen_pool_for_each_chunk, "", "");
ffi_export::export_symbol!(gen_pool_has_addr, gen_pool_has_addr, "", "");
ffi_export::export_symbol!(gen_pool_avail, gen_pool_avail, "GPL", "");
ffi_export::export_symbol!(gen_pool_size, gen_pool_size, "GPL", "");
ffi_export::export_symbol!(gen_pool_set_algo, gen_pool_set_algo, "", "");
ffi_export::export_symbol!(gen_pool_first_fit, gen_pool_first_fit, "", "");
ffi_export::export_symbol!(gen_pool_first_fit_align, gen_pool_first_fit_align, "", "");
ffi_export::export_symbol!(gen_pool_fixed_alloc, gen_pool_fixed_alloc, "", "");
ffi_export::export_symbol!(
    gen_pool_first_fit_order_align,
    gen_pool_first_fit_order_align,
    "",
    ""
);
ffi_export::export_symbol!(gen_pool_best_fit, gen_pool_best_fit, "", "");
ffi_export::export_symbol!(gen_pool_get, gen_pool_get, "GPL", "");
ffi_export::export_symbol!(devm_gen_pool_create, devm_gen_pool_create, "", "");
