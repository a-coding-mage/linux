// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the system calls of 32-bit programs.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../rust/ffi_export.rs"]
mod ffi_export;
#[path = "compat.rs"]
mod implementation;

/// The structures of the C headers.
mod layout {
    pub(crate) use kernel::bindings::{cpumask, rusage, sigevent, sigset_t, task_struct};
}

pub use implementation::*;

ffi_export::export_symbol!(get_compat_sigset, get_compat_sigset, "GPL", "");
