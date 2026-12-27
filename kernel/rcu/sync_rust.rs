// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the RCU-based reader-writer synchronization.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "sync.rs"]
mod implementation;
#[path = "../../lib/native_warn.rs"]
mod warn;

/// The structures of the C headers.
mod layout {
    pub(crate) use kernel::bindings::{callback_head, rcu_sync};
}

pub use implementation::*;
