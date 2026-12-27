// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the grouping of CPUs.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../rust/ffi_export.rs"]
mod ffi_export;
#[path = "group_cpus.rs"]
mod implementation;
#[path = "native_warn.rs"]
mod warn;

/// The structures and constants of the C headers.
mod layout {
    pub(crate) use kernel::bindings::{cpumask, nodemask_t};
}

pub use implementation::*;

ffi_export::export_symbol!(group_cpus_evenly, group_cpus_evenly, "GPL", "");
