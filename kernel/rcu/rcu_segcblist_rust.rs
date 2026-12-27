// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the callback lists of RCU.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../../lib/native_barrier.rs"]
mod barrier;
#[path = "rcu_segcblist.rs"]
mod implementation;

/// The structures of the C headers.
mod layout {
    pub(crate) use kernel::bindings::{callback_head, rcu_cblist, rcu_gp_seq, rcu_segcblist};
}

pub use implementation::*;
