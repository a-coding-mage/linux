// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the ChaCha block function.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../../rust/ffi_export.rs"]
mod ffi_export;
#[path = "chacha-block-generic.rs"]
mod implementation;
#[path = "memzero.rs"]
mod memzero;

pub use implementation::*;

ffi_export::export_symbol!(chacha_block_generic, chacha_block_generic, "", "");
ffi_export::export_symbol!(hchacha_block_generic, hchacha_block_generic, "", "");

/// `WARN_ON_ONCE()`.
fn warn_on_once(condition: bool) {
    static WARNED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

    if condition && !WARNED.swap(true, core::sync::atomic::Ordering::Relaxed) {
        #[cfg(CONFIG_BUG)]
        kernel::warn_on!(true);
    }
}
