// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the XArray.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../rust/ffi_export.rs"]
mod ffi_export;
#[path = "xarray.rs"]
mod implementation;
#[allow(dead_code)]
#[path = "native_xarray.rs"]
mod state;
#[allow(dead_code)]
#[path = "native_radix_tree.rs"]
mod tree;
#[path = "native_warn.rs"]
mod warn;

/// The structures and constants of the C headers.
mod layout {
    pub(crate) use kernel::bindings::{
        xarray, ___GFP_ACCOUNT_BIT, ___GFP_DIRECT_RECLAIM_BIT, ___GFP_KSWAPD_RECLAIM_BIT,
        ___GFP_LAST_BIT, ___GFP_NOWARN_BIT,
    };
}

pub use implementation::*;
pub use state::XaState;
pub use tree::Node;

ffi_export::export_symbol!(xas_load, xas_load, "GPL", "");
ffi_export::export_symbol!(xas_destroy, xas_destroy, "GPL", "");
ffi_export::export_symbol!(xas_nomem, xas_nomem, "GPL", "");
ffi_export::export_symbol!(xas_create_range, xas_create_range, "GPL", "");
ffi_export::export_symbol!(xas_store, xas_store, "GPL", "");
ffi_export::export_symbol!(xas_get_mark, xas_get_mark, "GPL", "");
ffi_export::export_symbol!(xas_set_mark, xas_set_mark, "GPL", "");
ffi_export::export_symbol!(xas_clear_mark, xas_clear_mark, "GPL", "");
ffi_export::export_symbol!(xas_init_marks, xas_init_marks, "GPL", "");
#[cfg(CONFIG_XARRAY_MULTI)]
ffi_export::export_symbol!(xas_split_alloc, xas_split_alloc, "GPL", "");
#[cfg(CONFIG_XARRAY_MULTI)]
ffi_export::export_symbol!(xas_split, xas_split, "GPL", "");
#[cfg(CONFIG_XARRAY_MULTI)]
ffi_export::export_symbol!(xas_try_split_min_order, xas_try_split_min_order, "GPL", "");
#[cfg(CONFIG_XARRAY_MULTI)]
ffi_export::export_symbol!(xas_try_split, xas_try_split, "GPL", "");
ffi_export::export_symbol!(xas_pause, xas_pause, "GPL", "");
ffi_export::export_symbol!(__xas_prev, __xas_prev, "GPL", "");
ffi_export::export_symbol!(__xas_next, __xas_next, "GPL", "");
ffi_export::export_symbol!(xas_find, xas_find, "GPL", "");
ffi_export::export_symbol!(xas_find_marked, xas_find_marked, "GPL", "");
ffi_export::export_symbol!(xas_find_conflict, xas_find_conflict, "GPL", "");
ffi_export::export_symbol!(xa_load, xa_load, "", "");
ffi_export::export_symbol!(__xa_erase, __xa_erase, "", "");
ffi_export::export_symbol!(xa_erase, xa_erase, "", "");
ffi_export::export_symbol!(__xa_store, __xa_store, "", "");
ffi_export::export_symbol!(xa_store, xa_store, "", "");
ffi_export::export_symbol!(__xa_cmpxchg, __xa_cmpxchg, "", "");
ffi_export::export_symbol!(__xa_insert, __xa_insert, "", "");
#[cfg(CONFIG_XARRAY_MULTI)]
ffi_export::export_symbol!(xa_store_range, xa_store_range, "", "");
#[cfg(CONFIG_XARRAY_MULTI)]
ffi_export::export_symbol!(xas_get_order, xas_get_order, "GPL", "");
#[cfg(CONFIG_XARRAY_MULTI)]
ffi_export::export_symbol!(xa_get_order, xa_get_order, "", "");
ffi_export::export_symbol!(__xa_alloc, __xa_alloc, "", "");
ffi_export::export_symbol!(__xa_alloc_cyclic, __xa_alloc_cyclic, "", "");
ffi_export::export_symbol!(__xa_set_mark, __xa_set_mark, "", "");
ffi_export::export_symbol!(__xa_clear_mark, __xa_clear_mark, "", "");
ffi_export::export_symbol!(xa_get_mark, xa_get_mark, "", "");
ffi_export::export_symbol!(xa_set_mark, xa_set_mark, "", "");
ffi_export::export_symbol!(xa_clear_mark, xa_clear_mark, "", "");
ffi_export::export_symbol!(xa_find, xa_find, "", "");
ffi_export::export_symbol!(xa_find_after, xa_find_after, "", "");
ffi_export::export_symbol!(xa_extract, xa_extract, "", "");
ffi_export::export_symbol!(xa_delete_node, xa_delete_node, "GPL", "");
ffi_export::export_symbol!(xa_destroy, xa_destroy, "", "");
