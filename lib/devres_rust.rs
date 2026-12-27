// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for managed I/O memory.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../rust/ffi_export.rs"]
mod ffi_export;
#[path = "devres.rs"]
mod implementation;
#[path = "native_warn.rs"]
#[allow(unused_macros, unused_imports)]
mod warn;

/// The structures and constants of the C headers.
mod layout {
    pub(crate) use kernel::bindings::{
        device, iomem_resource, resource, GFP_KERNEL, IORESOURCE_MEM, IORESOURCE_MEM_NONPOSTED,
        IORESOURCE_TYPE_BITS,
    };
}

pub use implementation::*;

ffi_export::export_symbol!(devm_ioremap, devm_ioremap, "", "");
ffi_export::export_symbol!(devm_ioremap_uc, devm_ioremap_uc, "GPL", "");
ffi_export::export_symbol!(devm_ioremap_wc, devm_ioremap_wc, "", "");
ffi_export::export_symbol!(devm_iounmap, devm_iounmap, "", "");
ffi_export::export_symbol!(devm_ioremap_resource, devm_ioremap_resource, "", "");
ffi_export::export_symbol!(devm_ioremap_resource_wc, devm_ioremap_resource_wc, "", "");
ffi_export::export_symbol!(devm_of_iomap, devm_of_iomap, "", "");
#[cfg(CONFIG_HAS_IOPORT_MAP)]
ffi_export::export_symbol!(devm_ioport_map, devm_ioport_map, "", "");
#[cfg(CONFIG_HAS_IOPORT_MAP)]
ffi_export::export_symbol!(devm_ioport_unmap, devm_ioport_unmap, "", "");
ffi_export::export_symbol!(devm_arch_phys_wc_add, devm_arch_phys_wc_add, "", "");
ffi_export::export_symbol!(
    devm_arch_io_reserve_memtype_wc,
    devm_arch_io_reserve_memtype_wc,
    "",
    ""
);
