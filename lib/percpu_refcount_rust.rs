// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for per-CPU reference counts.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../rust/ffi_export.rs"]
mod ffi_export;
#[path = "percpu-refcount.rs"]
mod implementation;
#[allow(dead_code)]
#[path = "native_percpu.rs"]
mod percpu;
#[path = "native_warn.rs"]
mod warn;

pub use implementation::*;

ffi_export::export_symbol!(percpu_ref_init, percpu_ref_init, "GPL", "");
ffi_export::export_symbol!(percpu_ref_exit, percpu_ref_exit, "GPL", "");
ffi_export::export_symbol!(
    percpu_ref_switch_to_atomic,
    percpu_ref_switch_to_atomic,
    "GPL",
    ""
);
ffi_export::export_symbol!(
    percpu_ref_switch_to_atomic_sync,
    percpu_ref_switch_to_atomic_sync,
    "GPL",
    ""
);
ffi_export::export_symbol!(
    percpu_ref_switch_to_percpu,
    percpu_ref_switch_to_percpu,
    "GPL",
    ""
);
ffi_export::export_symbol!(
    percpu_ref_kill_and_confirm,
    percpu_ref_kill_and_confirm,
    "GPL",
    ""
);
ffi_export::export_symbol!(percpu_ref_is_zero, percpu_ref_is_zero, "GPL", "");
ffi_export::export_symbol!(percpu_ref_reinit, percpu_ref_reinit, "GPL", "");
ffi_export::export_symbol!(percpu_ref_resurrect, percpu_ref_resurrect, "GPL", "");
