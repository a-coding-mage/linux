// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for per-CPU counters.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../rust/ffi_export.rs"]
mod ffi_export;
#[path = "percpu_counter.rs"]
mod implementation;
#[allow(dead_code)]
#[path = "native_list.rs"]
mod list;
#[allow(dead_code)]
#[path = "native_percpu.rs"]
mod percpu;
#[path = "native_warn.rs"]
mod warn;

/// The structures of the C headers.
mod layout {
    pub(crate) use kernel::bindings::percpu_counter;
}

pub use implementation::*;

ffi_export::export_symbol!(percpu_counter_set, percpu_counter_set, "", "");
ffi_export::export_symbol!(percpu_counter_add_batch, percpu_counter_add_batch, "", "");
ffi_export::export_symbol!(percpu_counter_sync, percpu_counter_sync, "", "");
ffi_export::export_symbol!(__percpu_counter_sum, __percpu_counter_sum, "", "");
ffi_export::export_symbol!(
    __percpu_counter_init_many,
    __percpu_counter_init_many,
    "",
    ""
);
ffi_export::export_symbol!(
    percpu_counter_destroy_many,
    percpu_counter_destroy_many,
    "",
    ""
);
ffi_export::export_symbol!(__percpu_counter_compare, __percpu_counter_compare, "", "");
