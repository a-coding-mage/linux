// SPDX-License-Identifier: GPL-2.0-only
/* Copyright (c) 2025 Christian Brauner <brauner@kernel.org> */
use core::ffi::{c_int, c_uint};
use core::ptr::null_mut;
use core::sync::atomic::{AtomicI32, Ordering};

use crate::layout::{
    ns_common, ns_tree, pid_namespace, proc_ns_operations, task_struct, user_namespace,
};

/// `NS_LAST_INIT_ID`: the initial namespaces have the IDs up to it.
const NS_LAST_INIT_ID: u64 = 8;
/// `MNT_NS_INIT_INO`, the first inode number of an initial namespace.
const MNT_NS_INIT_INO: c_uint = 0xEFFF_FFF8;
/// `IPC_NS_INIT_INO`, the last inode number of an initial namespace.
const IPC_NS_INIT_INO: c_uint = 0xEFFF_FFFF;
const CAP_SYS_ADMIN: c_int = 21;

#[allow(improper_ctypes)]
extern "C" {
    static mut init_pid_ns: pid_namespace;
    static mut init_user_ns: user_namespace;

    fn proc_alloc_inum(inum: *mut c_uint) -> c_int;
    fn proc_free_inum(inum: c_uint);
    fn task_active_pid_ns(task: *mut task_struct) -> *mut pid_namespace;
    fn ns_capable_noaudit(ns: *mut user_namespace, cap: c_int) -> bool;

    // In nscommon_helpers.c.
    fn lupos_ns_current() -> *mut task_struct;
    fn lupos_ns_init_trees(ns: *mut ns_common);
    fn lupos_ns_call_owner(ns: *mut ns_common) -> *mut user_namespace;
    #[cfg(CONFIG_DEBUG_VFS)]
    fn lupos_ns_debug(ns: *mut ns_common, ops: *const proc_ns_operations);
}

/// `VFS_WARN_ON_ONCE()`: nothing is evaluated without CONFIG_DEBUG_VFS.
macro_rules! vfs_warn_on_once {
    ($condition:expr) => {{
        #[cfg(CONFIG_DEBUG_VFS)]
        crate::warn::warn_on_once!($condition);
    }};
}

/// The part of a namespace that is in the trees.
///
/// # Safety
/// `ns` is valid.
unsafe fn tree(ns: *mut ns_common) -> *mut ns_tree {
    // SAFETY: Guaranteed by the caller.
    unsafe { &raw mut (*ns).__bindgen_anon_2.__bindgen_anon_1.rust_ns_tree }
}

/// The number of active uses.
///
/// # Safety
/// `ns` is valid, for as long as the result is used.
unsafe fn active<'a>(ns: *mut ns_common) -> &'a AtomicI32 {
    // SAFETY: Guaranteed by the caller.
    unsafe { AtomicI32::from_ptr(&raw mut (*tree(ns)).__ns_ref_active.counter) }
}

/// # Safety
/// `ns` is valid.
unsafe fn is_ns_init_id(ns: *mut ns_common) -> bool {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        vfs_warn_on_once!((*tree(ns)).ns_id == 0);
        (*tree(ns)).ns_id <= NS_LAST_INIT_ID
    }
}

/// Initialize the common part of a namespace. Without `inum` it gets a new number.
///
/// # Safety
/// `ns` is not in use yet, and `ops` are those of its type.
#[no_mangle]
pub unsafe extern "C" fn __ns_common_init(
    ns: *mut ns_common,
    ns_type: u32,
    ops: *const proc_ns_operations,
    inum: c_int,
) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        (*ns).__bindgen_anon_1.__ns_ref.refs.counter = 1;
        (*ns).stashed = null_mut();
        (*ns).ops = ops;
        (*tree(ns)).ns_id = 0;
        (*ns).ns_type = ns_type;
        lupos_ns_init_trees(ns);

        #[cfg(CONFIG_DEBUG_VFS)]
        lupos_ns_debug(ns, ops);

        if inum != 0 {
            (*ns).inum = inum as c_uint;
        } else {
            let ret = proc_alloc_inum(&raw mut (*ns).inum);
            if ret != 0 {
                return ret;
            }
        }

        // Tree ref starts at 0. It's incremented when namespace enters
        // active use (installed in nsproxy) and decremented when all
        // active uses are gone. Initial namespaces are always active.
        vfs_warn_on_once!((*ns).inum == 0);
        let initial = (MNT_NS_INIT_INO..=IPC_NS_INIT_INO).contains(&(*ns).inum);
        active(ns).store(c_int::from(initial), Ordering::Relaxed);
    }
    0
}

/// Free the number of a namespace.
///
/// # Safety
/// `ns` is valid and will not be used any more.
#[no_mangle]
pub unsafe extern "C" fn __ns_common_free(ns: *mut ns_common) {
    // SAFETY: Guaranteed by the caller.
    unsafe { proc_free_inum((*ns).inum) }
}

/// The user namespace that owns `ns`, or NULL if that is the initial one.
///
/// # Safety
/// `ns` is valid.
#[no_mangle]
pub unsafe extern "C" fn ns_owner(ns: *mut ns_common) -> *mut ns_common {
    // SAFETY: Guaranteed by the caller; a namespace has a reference to its owner.
    unsafe {
        if (*ns).ops.is_null() {
            return null_mut();
        }
        let owner = lupos_ns_call_owner(ns);
        vfs_warn_on_once!(owner.is_null() && ns != &raw mut init_user_ns.ns);
        // Skip init_user_ns as it's always active
        if owner.is_null() || owner == &raw mut init_user_ns {
            return null_mut();
        }
        &raw mut (*owner).ns
    }
}

/// Drop an active reference. Returns whether it was the last one.
///
/// # Safety
/// `ns` is valid and the caller has an active reference.
unsafe fn put_active(ns: *mut ns_common) -> bool {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let last = active(ns).fetch_sub(1, Ordering::SeqCst) == 1;
        vfs_warn_on_once!(!last && active(ns).load(Ordering::Relaxed) < 0);
        last
    }
}

/// Take an active reference. Returns whether it is the first one.
///
/// # Safety
/// `ns` is valid.
unsafe fn get_active(ns: *mut ns_common) -> bool {
    // SAFETY: Guaranteed by the caller.
    let prev = unsafe { active(ns) }.fetch_add(1, Ordering::SeqCst);
    vfs_warn_on_once!(prev < 0);
    prev == 0
}

/// The active reference count works by having each namespace that gets
/// created take a single active reference on its owning user namespace.
/// That single reference is only released once the child namespace's
/// active count itself goes down.
///
/// A regular namespace tree might look as follows:
///
/// ```text
/// Legend:
/// + : adding active reference
/// - : dropping active reference
/// x : always active (initial namespace)
///
///                  net_ns          pid_ns
///                        \        /
///                         +      +
///                         user_ns1 (2)
///                             |
///                  ipc_ns     |     uts_ns
///                        \    |    /
///                         +   +   +
///                         user_ns2 (3)
///                             |
///             cgroup_ns       |       mnt_ns
///                      \      |      /
///                       x     x     x
///                       init_user_ns (1)
/// ```
///
/// If both net_ns and pid_ns put their last active reference on
/// themselves it will cascade to user_ns1 dropping its own active
/// reference and dropping one active reference on user_ns2, and so on.
///
/// # Safety
/// `ns` is valid and the caller has an active reference.
#[no_mangle]
pub unsafe extern "C" fn __ns_ref_active_put(mut ns: *mut ns_common) {
    // SAFETY: Guaranteed by the caller; an active namespace keeps its owner active.
    unsafe {
        // Initial namespaces are always active.
        if is_ns_init_id(ns) || !put_active(ns) {
            return;
        }

        vfs_warn_on_once!(is_ns_init_id(ns));
        vfs_warn_on_once!((*ns).__bindgen_anon_1.__ns_ref.refs.counter == 0);

        loop {
            ns = ns_owner(ns);
            if ns.is_null() {
                return;
            }
            vfs_warn_on_once!(is_ns_init_id(ns));
            if !put_active(ns) {
                return;
            }
        }
    }
}

/// Take an active reference. The namespace can have been inactive, and still be
/// reachable, for example by a file descriptor or by SIOCGSKNS on a socket. Then its
/// owners become active again, too: walk the hierarchy upwards until one is active.
///
/// # Safety
/// `ns` is valid.
#[no_mangle]
pub unsafe extern "C" fn __ns_ref_active_get(mut ns: *mut ns_common) {
    // SAFETY: Guaranteed by the caller; a namespace has a reference to its owner.
    unsafe {
        // Initial namespaces are always active.
        // If we didn't resurrect the namespace we're done.
        if is_ns_init_id(ns) || !get_active(ns) {
            return;
        }

        // We did resurrect it. Walk the ownership hierarchy upwards
        // until we found an owning user namespace that is active.
        loop {
            ns = ns_owner(ns);
            if ns.is_null() {
                return;
            }

            vfs_warn_on_once!(is_ns_init_id(ns));
            if !get_active(ns) {
                return;
            }
        }
    }
}

/// Whether the current task can see all namespaces.
#[no_mangle]
pub extern "C" fn may_see_all_namespaces() -> bool {
    // SAFETY: The current task and the initial namespace stay.
    unsafe {
        task_active_pid_ns(lupos_ns_current()) == &raw mut init_pid_ns
            && ns_capable_noaudit(init_pid_ns.user_ns, CAP_SYS_ADMIN)
    }
}
