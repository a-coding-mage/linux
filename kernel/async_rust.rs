// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for asynchronous function calls.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../rust/ffi_export.rs"]
mod ffi_export;
#[path = "async.rs"]
mod implementation;
#[allow(dead_code)]
#[path = "../lib/native_list.rs"]
mod list;

/// The structures of the C headers.
mod layout {
    pub(crate) use kernel::bindings::{
        device, work_struct, workqueue_struct, GFP_ATOMIC, GFP_KERNEL,
    };
}

pub use implementation::*;

ffi_export::export_symbol!(
    async_schedule_node_domain,
    async_schedule_node_domain,
    "GPL",
    ""
);
ffi_export::export_symbol!(async_schedule_node, async_schedule_node, "GPL", "");
ffi_export::export_symbol!(async_synchronize_full, async_synchronize_full, "GPL", "");
ffi_export::export_symbol!(
    async_synchronize_full_domain,
    async_synchronize_full_domain,
    "GPL",
    ""
);
ffi_export::export_symbol!(
    async_synchronize_cookie_domain,
    async_synchronize_cookie_domain,
    "GPL",
    ""
);
ffi_export::export_symbol!(
    async_synchronize_cookie,
    async_synchronize_cookie,
    "GPL",
    ""
);
ffi_export::export_symbol!(current_is_async, current_is_async, "GPL", "");
