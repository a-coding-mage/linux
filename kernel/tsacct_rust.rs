// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for system accounting.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "tsacct.rs"]
mod implementation;

/// The structures of the C headers.
mod layout {
    pub(crate) use kernel::bindings::{
        mm_struct, pid_namespace, task_struct, taskstats, user_namespace, PAGE_SIZE,
    };
}

pub use implementation::*;
