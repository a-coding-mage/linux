// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the attributes in /sys/kernel.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../rust/ffi_export.rs"]
mod ffi_export;
#[path = "ksysfs.rs"]
mod implementation;

/// The structures of the C headers.
mod layout {
    pub(crate) use kernel::bindings::{atomic64_t, attribute_group, bin_attribute, kobj_attribute, kobject};
}

pub use implementation::*;

ffi_export::export_symbol!(kernel_kobj, kernel_kobj, "GPL", "");
