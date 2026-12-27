// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the UCS-2 string functions.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../rust/ffi_export.rs"]
mod ffi_export;
#[path = "ucs2_string.rs"]
mod implementation;

pub use implementation::*;

ffi_export::export_symbol!(ucs2_strnlen, ucs2_strnlen, "", "");
ffi_export::export_symbol!(ucs2_strlen, ucs2_strlen, "", "");
ffi_export::export_symbol!(ucs2_strsize, ucs2_strsize, "", "");
ffi_export::export_symbol!(ucs2_strscpy, ucs2_strscpy, "", "");
ffi_export::export_symbol!(ucs2_strncmp, ucs2_strncmp, "", "");
ffi_export::export_symbol!(ucs2_utf8size, ucs2_utf8size, "", "");
ffi_export::export_symbol!(ucs2_as_utf8, ucs2_as_utf8, "", "");

// As in C, .modinfo is a sequence of NUL-terminated strings.
#[used]
#[link_section = ".modinfo"]
static MODINFO: [u8; 105] = *b"ucs2_string.description=UCS2 string handling\0ucs2_string.file=lib/ucs2_string\0ucs2_string.license=GPL v2\0";

/// `WARN_ON_ONCE()`.
fn warn_on_once(condition: bool) -> bool {
    static WARNED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

    if condition && !WARNED.swap(true, core::sync::atomic::Ordering::Relaxed) {
        #[cfg(CONFIG_BUG)]
        kernel::warn_on!(true);
    }
    condition
}
