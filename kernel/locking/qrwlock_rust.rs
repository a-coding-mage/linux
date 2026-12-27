// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the slow paths of the queued rwlock.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../../rust/ffi_export.rs"]
mod ffi_export;
#[path = "qrwlock.rs"]
mod implementation;

/// The structures of the C headers.
mod layout {
    pub(crate) use kernel::bindings::qrwlock;
}

pub use implementation::*;

ffi_export::export_symbol!(queued_read_lock_slowpath, queued_read_lock_slowpath, "", "");
ffi_export::export_symbol!(
    queued_write_lock_slowpath,
    queued_write_lock_slowpath,
    "",
    ""
);
