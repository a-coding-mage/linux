// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the interrupts of managed devices.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../../rust/ffi_export.rs"]
mod ffi_export;
#[path = "devres.rs"]
mod implementation;
#[path = "../../lib/native_warn.rs"]
#[allow(unused_macros, unused_imports)]
mod warn;

/// The structures of the C headers.
mod layout {
    pub(crate) use kernel::bindings::{device, irq_affinity_desc, module};
    #[cfg(CONFIG_GENERIC_IRQ_CHIP)]
    pub(crate) use kernel::bindings::{irq_chip_generic, irq_chip_type, irq_flow_handler_t};
    #[cfg(CONFIG_IRQ_DOMAIN)]
    pub(crate) use kernel::bindings::{irq_domain, irq_domain_info};
}

pub use implementation::*;

ffi_export::export_symbol!(devm_request_threaded_irq, devm_request_threaded_irq, "", "");
ffi_export::export_symbol!(
    devm_request_any_context_irq,
    devm_request_any_context_irq,
    "",
    ""
);
ffi_export::export_symbol!(devm_free_irq, devm_free_irq, "", "");
ffi_export::export_symbol!(__devm_irq_alloc_descs, __devm_irq_alloc_descs, "GPL", "");
#[cfg(CONFIG_GENERIC_IRQ_CHIP)]
ffi_export::export_symbol!(
    devm_irq_alloc_generic_chip,
    devm_irq_alloc_generic_chip,
    "GPL",
    ""
);
#[cfg(CONFIG_GENERIC_IRQ_CHIP)]
ffi_export::export_symbol!(
    devm_irq_setup_generic_chip,
    devm_irq_setup_generic_chip,
    "GPL",
    ""
);
#[cfg(CONFIG_IRQ_DOMAIN)]
ffi_export::export_symbol!(
    devm_irq_domain_instantiate,
    devm_irq_domain_instantiate,
    "GPL",
    ""
);
