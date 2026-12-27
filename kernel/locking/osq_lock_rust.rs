// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the queue of optimistic spinners.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "osq_lock.rs"]
mod implementation;
#[allow(dead_code)]
#[path = "../../lib/native_percpu.rs"]
mod percpu;

/// The structures of the C headers.
mod layout {
    pub(crate) use kernel::bindings::optimistic_spin_queue;
}

pub use implementation::*;
