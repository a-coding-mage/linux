// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the resending of interrupts.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[cfg(CONFIG_GENERIC_IRQ_INJECTION)]
#[path = "../../rust/ffi_export.rs"]
mod ffi_export;
#[path = "resend.rs"]
mod implementation;

/// The structures of the C headers.
mod layout {
    pub(crate) use kernel::bindings::{hlist_node, irq_data, irq_desc};
}

pub use implementation::*;

#[cfg(CONFIG_GENERIC_IRQ_INJECTION)]
ffi_export::export_symbol!(irq_inject_interrupt, irq_inject_interrupt, "GPL", "");
