// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the state of a task that execve() replaces.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "exec_state.rs"]
mod implementation;
#[path = "../lib/native_warn.rs"]
mod warn;

/// The structures of the C headers.
mod layout {
    pub(crate) use kernel::bindings::{
        callback_head, kmem_cache, refcount_t, task_struct, user_namespace,
    };
}

pub use implementation::*;
