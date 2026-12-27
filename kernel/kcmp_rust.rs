// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the comparison of what tasks have.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "kcmp.rs"]
mod implementation;

/// The structures of the C headers.
mod layout {
    pub(crate) use kernel::bindings::{file, rw_semaphore, task_struct};
}
