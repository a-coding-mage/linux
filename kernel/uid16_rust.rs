// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the system calls with 16-bit IDs.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "uid16.rs"]
mod implementation;

/// The structures of the C headers.
mod layout {
    pub(crate) use kernel::bindings::{cred, group_info, kgid_t, kuid_t, user_namespace};
}

pub use implementation::*;
