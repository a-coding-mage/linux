// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for scalable bitmaps.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "native_barrier.rs"]
mod barrier;
#[path = "../rust/ffi_export.rs"]
mod ffi_export;
#[path = "sbitmap.rs"]
mod implementation;
#[allow(dead_code)]
#[path = "native_list.rs"]
mod list;
#[allow(dead_code)]
#[path = "native_percpu.rs"]
mod percpu;
#[path = "native_warn.rs"]
mod warn;

/// The structures and constants of the C headers.
mod layout {
    pub(crate) use kernel::bindings::{
        sbitmap, sbitmap_queue, sbitmap_word, sbq_wait, sbq_wait_state, seq_file, wait_queue_entry,
        wait_queue_head,
    };
}

pub use implementation::*;

ffi_export::export_symbol!(sbitmap_init_node, sbitmap_init_node, "GPL", "");
ffi_export::export_symbol!(sbitmap_resize, sbitmap_resize, "GPL", "");
ffi_export::export_symbol!(sbitmap_get, sbitmap_get, "GPL", "");
ffi_export::export_symbol!(sbitmap_any_bit_set, sbitmap_any_bit_set, "GPL", "");
ffi_export::export_symbol!(sbitmap_weight, sbitmap_weight, "GPL", "");
ffi_export::export_symbol!(sbitmap_show, sbitmap_show, "GPL", "");
ffi_export::export_symbol!(sbitmap_bitmap_show, sbitmap_bitmap_show, "GPL", "");
ffi_export::export_symbol!(sbitmap_queue_init_node, sbitmap_queue_init_node, "GPL", "");
ffi_export::export_symbol!(
    sbitmap_queue_recalculate_wake_batch,
    sbitmap_queue_recalculate_wake_batch,
    "GPL",
    ""
);
ffi_export::export_symbol!(sbitmap_queue_resize, sbitmap_queue_resize, "GPL", "");
ffi_export::export_symbol!(__sbitmap_queue_get, __sbitmap_queue_get, "GPL", "");
ffi_export::export_symbol!(
    sbitmap_queue_get_shallow,
    sbitmap_queue_get_shallow,
    "GPL",
    ""
);
ffi_export::export_symbol!(
    sbitmap_queue_min_shallow_depth,
    sbitmap_queue_min_shallow_depth,
    "GPL",
    ""
);
ffi_export::export_symbol!(sbitmap_queue_wake_up, sbitmap_queue_wake_up, "GPL", "");
ffi_export::export_symbol!(sbitmap_queue_clear, sbitmap_queue_clear, "GPL", "");
ffi_export::export_symbol!(sbitmap_queue_wake_all, sbitmap_queue_wake_all, "GPL", "");
ffi_export::export_symbol!(sbitmap_queue_show, sbitmap_queue_show, "GPL", "");
ffi_export::export_symbol!(sbitmap_add_wait_queue, sbitmap_add_wait_queue, "GPL", "");
ffi_export::export_symbol!(sbitmap_del_wait_queue, sbitmap_del_wait_queue, "GPL", "");
ffi_export::export_symbol!(sbitmap_prepare_to_wait, sbitmap_prepare_to_wait, "GPL", "");
ffi_export::export_symbol!(sbitmap_finish_wait, sbitmap_finish_wait, "GPL", "");
