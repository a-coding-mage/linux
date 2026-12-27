// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for kernel objects.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../rust/ffi_export.rs"]
mod ffi_export;
#[path = "kobject.rs"]
mod implementation;
#[allow(dead_code)]
#[path = "native_list.rs"]
mod list;
#[path = "native_refcount.rs"]
mod refcount;

/// The structures and constants of the C headers.
mod layout {
    pub(crate) use kernel::bindings::{
        attribute, attribute_group, kernfs_node, kgid_t, kobj_attribute, kobj_ns_type_operations,
        kobj_type, kobject, kset, kset_uevent_ops, kuid_t, ns_common, sysfs_ops, GFP_KERNEL,
    };
    pub(crate) use kernel::ffi::c_char;
}

pub use implementation::*;

ffi_export::export_symbol!(kobject_get_path, kobject_get_path, "GPL", "");
ffi_export::export_symbol!(kobject_init, kobject_init, "", "");
ffi_export::export_symbol!(kobject_rename, kobject_rename, "GPL", "");
ffi_export::export_symbol!(kobject_move, kobject_move, "GPL", "");
ffi_export::export_symbol!(kobject_del, kobject_del, "", "");
ffi_export::export_symbol!(kobject_get, kobject_get, "", "");
ffi_export::export_symbol!(kobject_get_unless_zero, kobject_get_unless_zero, "", "");
ffi_export::export_symbol!(kobject_put, kobject_put, "", "");
ffi_export::export_symbol!(kobject_create_and_add, kobject_create_and_add, "GPL", "");
ffi_export::export_symbol!(kobj_sysfs_ops, kobj_sysfs_ops, "GPL", "");
ffi_export::export_symbol!(kset_register, kset_register, "", "");
ffi_export::export_symbol!(kset_unregister, kset_unregister, "", "");
ffi_export::export_symbol!(kset_find_obj, kset_find_obj, "GPL", "");
ffi_export::export_symbol!(kset_create_and_add, kset_create_and_add, "GPL", "");
ffi_export::export_symbol!(kobj_ns_grab_current, kobj_ns_grab_current, "GPL", "");
ffi_export::export_symbol!(kobj_ns_drop, kobj_ns_drop, "GPL", "");
