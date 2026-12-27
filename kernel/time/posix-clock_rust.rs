// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for dynamic POSIX clocks.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../../rust/ffi_export.rs"]
mod ffi_export;
#[path = "posix-clock.rs"]
mod implementation;

/// The structures of the C headers.
mod layout {
    pub(crate) use kernel::bindings::{__kernel_timex, device, file, inode, poll_table_struct, posix_clock, posix_clock_context, rw_semaphore, timespec64};
}

pub use implementation::*;

ffi_export::export_symbol!(posix_clock_register, posix_clock_register, "GPL", "");
ffi_export::export_symbol!(posix_clock_unregister, posix_clock_unregister, "GPL", "");
