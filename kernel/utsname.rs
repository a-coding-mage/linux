// SPDX-License-Identifier: GPL-2.0-only
/*
 *  Copyright (C) 2004 IBM Corporation
 *
 *  Author: Serge Hallyn <serue@us.ibm.com>
 */

use core::ffi::c_int;
use core::ptr::null_mut;

use crate::layout::{
    ns_common, nsproxy, nsset, task_struct, ucounts, user_namespace, uts_namespace,
};

const EPERM: c_int = 1;
const ENOMEM: c_int = 12;
const ENOSPC: c_int = 28;

const CLONE_NEWUTS: u64 = 0x0400_0000;

// The locks inside a task have empty structures without lockdep.
#[allow(improper_ctypes)]
extern "C" {
    // The allocator, the names, references and permissions, in utsname_helpers.c.
    fn lupos_utsname_inc(ns: *mut user_namespace) -> *mut ucounts;
    fn lupos_utsname_dec(ucounts: *mut ucounts);
    fn lupos_utsname_alloc() -> *mut uts_namespace;
    fn lupos_utsname_free(ns: *mut uts_namespace);
    fn lupos_utsname_init_common(ns: *mut uts_namespace) -> c_int;
    fn lupos_utsname_set(
        ns: *mut uts_namespace,
        ucounts: *mut ucounts,
        user_ns: *mut user_namespace,
        old_ns: *mut uts_namespace,
    );
    fn lupos_utsname_tree_add(ns: *mut uts_namespace);
    fn lupos_utsname_tree_remove(ns: *mut uts_namespace);
    fn lupos_utsname_get(ns: *mut uts_namespace);
    fn lupos_utsname_put(ns: *mut uts_namespace);
    fn lupos_utsname_ucounts(ns: *mut uts_namespace) -> *mut ucounts;
    fn lupos_utsname_user_ns(ns: *mut uts_namespace) -> *mut user_namespace;
    fn lupos_utsname_release(ns: *mut uts_namespace);
    fn lupos_utsname_common(ns: *mut uts_namespace) -> *mut ns_common;
    fn lupos_utsname_from_common(ns: *mut ns_common) -> *mut uts_namespace;
    fn lupos_utsname_lock_task(task: *mut task_struct) -> *mut nsproxy;
    fn lupos_utsname_unlock_task(task: *mut task_struct);
    fn lupos_utsname_admin(ns: *mut user_namespace) -> bool;
    fn lupos_utsname_nsset_user_ns(nsset: *mut nsset) -> *mut user_namespace;
    fn lupos_utsname_bug() -> !;
}

/// `ERR_PTR()`.
fn err_ptr<T>(error: c_int) -> *mut T {
    core::ptr::without_provenance_mut(error as isize as usize)
}

/// `clone_uts_ns()`.
///
/// Clone a new ns copying an original utsname, setting refcount to 1
/// Return ERR_PTR(-ENOMEM) on error (failure to allocate), new ns otherwise
///
/// # Safety
/// Both are valid.
unsafe fn clone(user_ns: *mut user_namespace, old_ns: *mut uts_namespace) -> *mut uts_namespace {
    // SAFETY: Guaranteed by the caller. The namespace is private until it is in the tree.
    unsafe {
        let ucounts = lupos_utsname_inc(user_ns);
        if ucounts.is_null() {
            return err_ptr(-ENOSPC);
        }

        let ns = lupos_utsname_alloc();
        if ns.is_null() {
            lupos_utsname_dec(ucounts);
            return err_ptr(-ENOMEM);
        }

        let err = lupos_utsname_init_common(ns);
        if err != 0 {
            lupos_utsname_free(ns);
            lupos_utsname_dec(ucounts);
            return err_ptr(err);
        }

        lupos_utsname_set(ns, ucounts, user_ns, old_ns);
        lupos_utsname_tree_add(ns);
        ns
    }
}

/// Copy task tsk's utsname namespace, or clone it if flags
/// specifies CLONE_NEWUTS.  In latter case, changes to the
/// utsname of this process won't be seen by parent, and vice
/// versa.
///
/// # Safety
/// `user_ns` is valid, and so is `old_ns` unless it is null, which is a bug.
#[no_mangle]
pub unsafe extern "C" fn copy_utsname(
    flags: u64,
    user_ns: *mut user_namespace,
    old_ns: *mut uts_namespace,
) -> *mut uts_namespace {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if old_ns.is_null() {
            lupos_utsname_bug();
        }
        lupos_utsname_get(old_ns);

        if flags & CLONE_NEWUTS == 0 {
            return old_ns;
        }

        let new_ns = clone(user_ns, old_ns);

        lupos_utsname_put(old_ns);
        new_ns
    }
}

/// Free a namespace after its last reference.
///
/// # Safety
/// `ns` has no reference any more.
#[no_mangle]
pub unsafe extern "C" fn free_uts_ns(ns: *mut uts_namespace) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        lupos_utsname_tree_remove(ns);
        lupos_utsname_dec(lupos_utsname_ucounts(ns));
        // Concurrent nstree traversal depends on a grace period.
        lupos_utsname_release(ns);
    }
}

/// `utsns_get()`, for the table in utsname_helpers.c.
///
/// # Safety
/// `task` is valid.
#[no_mangle]
pub(crate) unsafe extern "C" fn lupos_utsns_get(task: *mut task_struct) -> *mut ns_common {
    let mut ns = null_mut();

    // SAFETY: Guaranteed by the caller. The lock keeps the proxy.
    unsafe {
        let nsproxy = lupos_utsname_lock_task(task);
        if !nsproxy.is_null() {
            ns = (*nsproxy).uts_ns;
            lupos_utsname_get(ns);
        }
        lupos_utsname_unlock_task(task);

        if ns.is_null() {
            null_mut()
        } else {
            lupos_utsname_common(ns)
        }
    }
}

/// `utsns_put()`, for the table in utsname_helpers.c.
///
/// # Safety
/// The caller has a reference.
#[no_mangle]
pub(crate) unsafe extern "C" fn lupos_utsns_put(ns: *mut ns_common) {
    // SAFETY: Guaranteed by the caller.
    unsafe { lupos_utsname_put(lupos_utsname_from_common(ns)) };
}

/// `utsns_install()`, for the table in utsname_helpers.c.
///
/// # Safety
/// Both are valid, and `new` is an UTS namespace.
#[no_mangle]
pub(crate) unsafe extern "C" fn lupos_utsns_install(
    nsset: *mut nsset,
    new: *mut ns_common,
) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let nsproxy = (*nsset).nsproxy;
        let ns = lupos_utsname_from_common(new);

        if !lupos_utsname_admin(lupos_utsname_user_ns(ns))
            || !lupos_utsname_admin(lupos_utsname_nsset_user_ns(nsset))
        {
            return -EPERM;
        }

        lupos_utsname_get(ns);
        lupos_utsname_put((*nsproxy).uts_ns);
        (*nsproxy).uts_ns = ns;
    }
    0
}

/// `utsns_owner()`, for the table in utsname_helpers.c.
///
/// # Safety
/// `ns` is valid, and an UTS namespace.
#[no_mangle]
pub(crate) unsafe extern "C" fn lupos_utsns_owner(ns: *mut ns_common) -> *mut user_namespace {
    // SAFETY: Guaranteed by the caller.
    unsafe { lupos_utsname_user_ns(lupos_utsname_from_common(ns)) }
}
