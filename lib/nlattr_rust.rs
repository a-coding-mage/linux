// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for netlink attributes.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../rust/ffi_export.rs"]
mod ffi_export;
#[path = "nlattr.rs"]
mod implementation;
#[path = "native_warn.rs"]
mod warn;

/// The structures and constants of the C headers.
mod layout {
    pub(crate) use kernel::bindings::{
        netlink_ext_ack, netlink_range_validation, netlink_range_validation_signed, nla_policy,
        nlattr, sk_buff,
    };
    pub(crate) use kernel::ffi::c_char;
}

pub use implementation::*;

ffi_export::export_symbol!(__nla_validate, __nla_validate, "", "");
ffi_export::export_symbol!(nla_policy_len, nla_policy_len, "", "");
ffi_export::export_symbol!(__nla_parse, __nla_parse, "", "");
ffi_export::export_symbol!(nla_find, nla_find, "", "");
ffi_export::export_symbol!(nla_strscpy, nla_strscpy, "", "");
ffi_export::export_symbol!(nla_strdup, nla_strdup, "", "");
ffi_export::export_symbol!(nla_memcpy, nla_memcpy, "", "");
ffi_export::export_symbol!(nla_memcmp, nla_memcmp, "", "");
ffi_export::export_symbol!(nla_strcmp, nla_strcmp, "", "");
ffi_export::export_symbol!(__nla_reserve, __nla_reserve, "", "");
ffi_export::export_symbol!(__nla_reserve_64bit, __nla_reserve_64bit, "", "");
ffi_export::export_symbol!(__nla_reserve_nohdr, __nla_reserve_nohdr, "", "");
ffi_export::export_symbol!(nla_reserve, nla_reserve, "", "");
ffi_export::export_symbol!(nla_reserve_64bit, nla_reserve_64bit, "", "");
ffi_export::export_symbol!(nla_reserve_nohdr, nla_reserve_nohdr, "", "");
ffi_export::export_symbol!(__nla_put, __nla_put, "", "");
ffi_export::export_symbol!(__nla_put_64bit, __nla_put_64bit, "", "");
ffi_export::export_symbol!(__nla_put_nohdr, __nla_put_nohdr, "", "");
ffi_export::export_symbol!(nla_put, nla_put, "", "");
ffi_export::export_symbol!(nla_put_64bit, nla_put_64bit, "", "");
ffi_export::export_symbol!(nla_put_nohdr, nla_put_nohdr, "", "");
ffi_export::export_symbol!(nla_append, nla_append, "", "");
