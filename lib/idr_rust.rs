// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the ID allocators.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../rust/ffi_export.rs"]
mod ffi_export;
#[path = "idr.rs"]
mod implementation;
#[path = "native_radix_slots.rs"]
mod slots;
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
    pub(crate) use kernel::bindings::{ida, idr, xarray, ___GFP_LAST_BIT};
}

pub use implementation::*;
pub use slots::Iter;
pub use state::XaState;
pub use tree::Node;

ffi_export::export_symbol!(idr_alloc_u32, idr_alloc_u32, "GPL", "");
ffi_export::export_symbol!(idr_alloc, idr_alloc, "GPL", "");
ffi_export::export_symbol!(idr_alloc_cyclic, idr_alloc_cyclic, "", "");
ffi_export::export_symbol!(idr_remove, idr_remove, "GPL", "");
ffi_export::export_symbol!(idr_find, idr_find, "GPL", "");
ffi_export::export_symbol!(idr_for_each, idr_for_each, "", "");
ffi_export::export_symbol!(idr_get_next_ul, idr_get_next_ul, "", "");
ffi_export::export_symbol!(idr_get_next, idr_get_next, "", "");
ffi_export::export_symbol!(idr_replace, idr_replace, "", "");
ffi_export::export_symbol!(ida_alloc_range, ida_alloc_range, "", "");
ffi_export::export_symbol!(ida_find_first_range, ida_find_first_range, "", "");
ffi_export::export_symbol!(ida_free, ida_free, "", "");
ffi_export::export_symbol!(ida_destroy, ida_destroy, "", "");
