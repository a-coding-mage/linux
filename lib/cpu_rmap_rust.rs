// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for CPU affinity maps.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../rust/ffi_export.rs"]
mod ffi_export;
#[path = "cpu_rmap.rs"]
mod implementation;
#[allow(dead_code)]
#[path = "native_percpu.rs"]
mod percpu;

/// The structures of the C headers.
mod layout {
    pub(crate) use kernel::bindings::irq_affinity_notify;
}

pub use implementation::*;

ffi_export::export_symbol!(alloc_cpu_rmap, alloc_cpu_rmap, "", "");
ffi_export::export_symbol!(cpu_rmap_put, cpu_rmap_put, "", "");
ffi_export::export_symbol!(cpu_rmap_add, cpu_rmap_add, "", "");
ffi_export::export_symbol!(cpu_rmap_update, cpu_rmap_update, "", "");
ffi_export::export_symbol!(free_irq_cpu_rmap, free_irq_cpu_rmap, "", "");
ffi_export::export_symbol!(irq_cpu_rmap_remove, irq_cpu_rmap_remove, "", "");
ffi_export::export_symbol!(irq_cpu_rmap_add, irq_cpu_rmap_add, "", "");
