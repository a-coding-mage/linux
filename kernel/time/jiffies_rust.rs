// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the jiffies clocksource and the sysctls that use jiffies.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../../rust/ffi_export.rs"]
mod ffi_export;
#[path = "jiffies.rs"]
mod implementation;

/// The structures of the C headers.
mod layout {
    pub(crate) use kernel::bindings::ctl_table;
}

pub use implementation::*;

ffi_export::export_symbol!(proc_dointvec_jiffies, proc_dointvec_jiffies, "", "");
ffi_export::export_symbol!(
    proc_dointvec_userhz_jiffies,
    proc_dointvec_userhz_jiffies,
    "",
    ""
);
ffi_export::export_symbol!(proc_dointvec_ms_jiffies, proc_dointvec_ms_jiffies, "", "");
ffi_export::export_symbol!(
    proc_doulongvec_ms_jiffies_minmax,
    proc_doulongvec_ms_jiffies_minmax,
    "",
    ""
);
