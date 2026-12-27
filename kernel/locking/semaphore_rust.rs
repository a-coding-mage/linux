// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for counting semaphores.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../../rust/ffi_export.rs"]
mod ffi_export;
#[path = "semaphore.rs"]
mod implementation;
#[allow(dead_code)]
#[path = "../../lib/native_list.rs"]
mod list;

/// The structures of the C headers.
mod layout {
    pub(crate) use kernel::bindings::{semaphore, task_struct};
}

pub use implementation::*;

ffi_export::export_symbol!(down, down, "", "");
ffi_export::export_symbol!(down_interruptible, down_interruptible, "", "");
ffi_export::export_symbol!(down_killable, down_killable, "", "");
ffi_export::export_symbol!(down_trylock, down_trylock, "", "");
ffi_export::export_symbol!(down_timeout, down_timeout, "", "");
ffi_export::export_symbol!(up, up, "", "");
