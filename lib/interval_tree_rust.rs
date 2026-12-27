// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the interval tree.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../rust/ffi_export.rs"]
mod ffi_export;
#[path = "interval_tree.rs"]
mod implementation;
#[path = "native_rbtree.rs"]
mod rbtree;

pub use implementation::*;

ffi_export::export_symbol!(interval_tree_insert, interval_tree_insert, "GPL", "");
ffi_export::export_symbol!(interval_tree_remove, interval_tree_remove, "GPL", "");
ffi_export::export_symbol!(
    interval_tree_subtree_search,
    interval_tree_subtree_search,
    "GPL",
    ""
);
ffi_export::export_symbol!(
    interval_tree_iter_first,
    interval_tree_iter_first,
    "GPL",
    ""
);
ffi_export::export_symbol!(interval_tree_iter_next, interval_tree_iter_next, "GPL", "");
#[cfg(CONFIG_INTERVAL_TREE_SPAN_ITER)]
ffi_export::export_symbol!(
    interval_tree_span_iter_first,
    interval_tree_span_iter_first,
    "GPL",
    ""
);
#[cfg(CONFIG_INTERVAL_TREE_SPAN_ITER)]
ffi_export::export_symbol!(
    interval_tree_span_iter_next,
    interval_tree_span_iter_next,
    "GPL",
    ""
);
#[cfg(CONFIG_INTERVAL_TREE_SPAN_ITER)]
ffi_export::export_symbol!(
    interval_tree_span_iter_advance,
    interval_tree_span_iter_advance,
    "GPL",
    ""
);
