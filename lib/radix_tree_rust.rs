// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the radix tree.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../rust/ffi_export.rs"]
mod ffi_export;
#[path = "radix-tree.rs"]
mod implementation;
#[path = "native_radix_slots.rs"]
mod slots;
#[path = "native_radix_tree.rs"]
mod tree;
#[path = "native_warn.rs"]
mod warn;

/// The structures and constants of the C headers.
mod layout {
    pub(crate) use kernel::bindings::{
        idr, radix_tree_preload, xarray, ___GFP_ACCOUNT_BIT, ___GFP_DIRECT_RECLAIM_BIT,
        ___GFP_LAST_BIT, ___GFP_NOWARN_BIT,
    };
}

pub use implementation::*;
pub use slots::Iter;
pub use tree::Node;

ffi_export::export_symbol!(radix_tree_preload, radix_tree_preload, "", "");
ffi_export::export_symbol!(radix_tree_maybe_preload, radix_tree_maybe_preload, "", "");
ffi_export::export_symbol!(radix_tree_insert, radix_tree_insert, "", "");
ffi_export::export_symbol!(radix_tree_lookup_slot, radix_tree_lookup_slot, "", "");
ffi_export::export_symbol!(radix_tree_lookup, radix_tree_lookup, "", "");
ffi_export::export_symbol!(radix_tree_replace_slot, radix_tree_replace_slot, "", "");
ffi_export::export_symbol!(radix_tree_tag_set, radix_tree_tag_set, "", "");
ffi_export::export_symbol!(radix_tree_tag_clear, radix_tree_tag_clear, "", "");
ffi_export::export_symbol!(radix_tree_tag_get, radix_tree_tag_get, "", "");
ffi_export::export_symbol!(radix_tree_iter_resume, radix_tree_iter_resume, "", "");
ffi_export::export_symbol!(radix_tree_next_chunk, radix_tree_next_chunk, "", "");
ffi_export::export_symbol!(radix_tree_gang_lookup, radix_tree_gang_lookup, "", "");
ffi_export::export_symbol!(
    radix_tree_gang_lookup_tag,
    radix_tree_gang_lookup_tag,
    "",
    ""
);
ffi_export::export_symbol!(
    radix_tree_gang_lookup_tag_slot,
    radix_tree_gang_lookup_tag_slot,
    "",
    ""
);
ffi_export::export_symbol!(radix_tree_iter_delete, radix_tree_iter_delete, "", "");
ffi_export::export_symbol!(radix_tree_delete_item, radix_tree_delete_item, "", "");
ffi_export::export_symbol!(radix_tree_delete, radix_tree_delete, "", "");
ffi_export::export_symbol!(radix_tree_tagged, radix_tree_tagged, "", "");
ffi_export::export_symbol!(idr_preload, idr_preload, "", "");
ffi_export::export_symbol!(idr_destroy, idr_destroy, "", "");
