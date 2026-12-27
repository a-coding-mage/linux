// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the priority-sorted list.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "plist.rs"]
mod implementation;
#[path = "native_list.rs"]
mod list;

pub use implementation::*;

/// `WARN_ON()`.
fn warn_on(condition: bool) -> bool {
    #[cfg(CONFIG_BUG)]
    if condition {
        kernel::warn_on!(true);
    }
    condition
}
