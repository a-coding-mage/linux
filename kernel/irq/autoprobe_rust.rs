// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the autodetection of interrupts.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../../rust/ffi_export.rs"]
mod ffi_export;
#[path = "autoprobe.rs"]
mod implementation;

/// The structures of the C headers.
mod layout {
    pub(crate) use kernel::bindings::irq_desc;
}

pub use implementation::*;

ffi_export::export_symbol!(probe_irq_on, probe_irq_on, "", "");
ffi_export::export_symbol!(probe_irq_mask, probe_irq_mask, "", "");
ffi_export::export_symbol!(probe_irq_off, probe_irq_off, "", "");
