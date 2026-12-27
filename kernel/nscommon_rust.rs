// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the common part of namespaces.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "nscommon.rs"]
mod implementation;
#[cfg(CONFIG_DEBUG_VFS)]
#[path = "../lib/native_warn.rs"]
mod warn;

/// The structures of the C headers.
mod layout {
    pub(crate) use kernel::bindings::{
        ns_common, ns_tree, pid_namespace, proc_ns_operations, task_struct, user_namespace,
    };
}

pub use implementation::*;
