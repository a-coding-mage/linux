// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for UTS namespaces.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "utsname.rs"]
mod implementation;

/// The structures of the C headers.
mod layout {
    pub(crate) use kernel::bindings::{
        ns_common, nsproxy, nsset, task_struct, ucounts, user_namespace, uts_namespace,
    };
}

pub use implementation::*;
