// SPDX-License-Identifier: GPL-2.0
/*
 * kobject.c - library routines for handling generic kernel objects
 *
 * Copyright (c) 2002-2003 Patrick Mochel <mochel@osdl.org>
 * Copyright (c) 2006-2007 Greg Kroah-Hartman <greg@kroah.com>
 * Copyright (c) 2006-2007 Novell Inc.
 *
 * Please see the file Documentation/core-api/kobject.rst for critical information
 * about using the kobject interface.
 */

use core::ffi::{c_int, c_uint, c_void, CStr};
use core::iter::successors;
use core::mem::{offset_of, size_of};
use core::ptr::{null, null_mut};

use crate::layout::{
    attribute, attribute_group, c_char, kernfs_node, kgid_t, kobj_attribute,
    kobj_ns_type_operations, kobj_type, kobject, kset, kset_uevent_ops, kuid_t, ns_common,
    sysfs_ops, GFP_KERNEL,
};
use crate::list::{list_add_tail, list_del_init, ListHead};
use crate::refcount::Refcount;

type Gfp = c_uint;

const ENOENT: c_int = 2;
const EIO: isize = 5;
const ENOMEM: c_int = 12;
const EBUSY: c_int = 16;
const EINVAL: c_int = 22;

// `enum kobject_action`.
const KOBJ_ADD: c_uint = 0;
const KOBJ_REMOVE: c_uint = 1;
const KOBJ_MOVE: c_uint = 3;

/// `KOBJ_NS_TYPES`: the namespace types are above `KOBJ_NS_TYPE_NONE`, which is 0.
const NS_TYPES: usize = 2;

/// The messages in kobject_helpers.c.
#[repr(u32)]
enum Message {
    EmptyName,
    NoObject,
    NoType,
    InitTwice,
    KsetWithoutType,
    GetUninitialized,
    PutUninitialized,
}

/// The debug messages in kobject_helpers.c.
#[repr(u32)]
enum Debug {
    AutoRemove,
    Cleanup,
    NoRelease,
    AutoDel,
    Release,
    DynamicRelease,
    KsetRelease,
}

// The lockdep structures inside a kset are empty without lockdep.
#[allow(improper_ctypes)]
extern "C" {
    fn strlen(s: *const c_char) -> usize;
    fn strcmp(a: *const c_char, b: *const c_char) -> c_int;
    fn strchr(s: *const c_char, c: c_int) -> *mut c_char;
    fn strreplace(s: *mut c_char, old: c_char, new: c_char) -> *mut c_char;
    fn kstrdup(s: *const c_char, gfp: Gfp) -> *mut c_char;
    fn kstrdup_const(s: *const c_char, gfp: Gfp) -> *const c_char;
    fn kfree(p: *const c_void);
    fn kfree_const(p: *const c_void);

    fn sysfs_create_dir_ns(kobj: *mut kobject, ns: *const ns_common) -> c_int;
    fn sysfs_remove_dir(kobj: *mut kobject);
    fn sysfs_rename_dir_ns(
        kobj: *mut kobject,
        new_name: *const c_char,
        new_ns: *const ns_common,
    ) -> c_int;
    fn sysfs_move_dir_ns(
        kobj: *mut kobject,
        new_parent: *mut kobject,
        new_ns: *const ns_common,
    ) -> c_int;
    fn sysfs_create_groups(kobj: *mut kobject, groups: *mut *const attribute_group) -> c_int;
    fn sysfs_remove_groups(kobj: *mut kobject, groups: *mut *const attribute_group);
    fn kernfs_get(kn: *mut kernfs_node);
    fn kernfs_put(kn: *mut kernfs_node);

    fn kobject_uevent(kobj: *mut kobject, action: c_uint) -> c_int;
    fn kobject_uevent_env(kobj: *mut kobject, action: c_uint, envp: *mut *mut c_char) -> c_int;

    // The functions with a format, in kobject_helpers.c as well.
    fn kobject_add(
        kobj: *mut kobject,
        parent: *mut kobject,
        fmt: *const c_char,
        name: *const c_char,
    ) -> c_int;
    fn kobject_set_name(kobj: *mut kobject, fmt: *const c_char, name: *const c_char) -> c_int;

    // The allocator, the locks and the messages, in kobject_helpers.c.
    fn lupos_kobject_zalloc(size: usize, gfp: Gfp) -> *mut c_void;
    fn lupos_kobject_enable_ns(kn: *mut kernfs_node);
    fn lupos_kset_lock_init(k: *mut kset);
    fn lupos_kset_lock(k: *mut kset);
    fn lupos_kset_unlock(k: *mut kset);
    fn lupos_kobject_ns_lock();
    fn lupos_kobject_ns_unlock();
    fn lupos_kobject_bug_on(condition: bool);
    fn lupos_kobject_message(kobj: *const kobject, message: Message);
    fn lupos_kobject_debug(kobj: *const kobject, message: Debug);
    fn lupos_kobject_debug_name(name: *const c_char);
    fn lupos_kobject_debug_path(kobj: *const kobject, path: *const c_char);
    fn lupos_kobject_debug_add(kobj: *const kobject, parent: *const kobject);
    fn lupos_kobject_add_failed(kobj: *const kobject, parent: *const kobject, error: c_int);
    fn lupos_kobject_create_failed(error: c_int);
}

/// Return the namespace tag of an object.
///
/// Returns namespace tag of `kobj` if its parent has namespace ops enabled
/// and thus `kobj` should have a namespace tag associated with it.  Returns
/// NULL otherwise.
///
/// # Safety
/// `kobj` is valid.
#[no_mangle]
pub unsafe extern "C" fn kobject_namespace(kobj: *const kobject) -> *const ns_common {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let ns_ops = kobj_ns_ops(kobj);

        if ns_ops.is_null() || (*ns_ops).type_ as c_uint == 0 {
            return null();
        }

        // An object whose parent has namespaces must have this function.
        match (*(*kobj).ktype).namespace {
            Some(namespace) => namespace(kobj),
            None => {
                lupos_kobject_bug_on(true);
                null()
            }
        }
    }
}

/// Get sysfs ownership data for an object.
///
/// Returns initial uid/gid pair that should be used when creating sysfs
/// representation of given kobject. Normally used to adjust ownership of
/// objects in a container.
///
/// # Safety
/// `kobj` is valid and has a type, and `uid` and `gid` are valid.
#[no_mangle]
pub unsafe extern "C" fn kobject_get_ownership(
    kobj: *const kobject,
    uid: *mut kuid_t,
    gid: *mut kgid_t,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        // GLOBAL_ROOT_UID and GLOBAL_ROOT_GID
        (*uid).val = 0;
        (*gid).val = 0;

        if let Some(get_ownership) = (*(*kobj).ktype).get_ownership {
            get_ownership(kobj, uid, gid);
        }
    }
}

/// `kobj_ns_type_is_valid()`.
fn ns_type_is_valid(kind: c_int) -> bool {
    kind > 0 && kind < NS_TYPES as c_int
}

/// `create_dir()`.
///
/// # Safety
/// `kobj` is valid and has a name.
unsafe fn create_dir(kobj: *mut kobject) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let ktype = (*kobj).ktype;

        let error = sysfs_create_dir_ns(kobj, kobject_namespace(kobj));
        if error != 0 {
            return error;
        }

        if !ktype.is_null() {
            let error = sysfs_create_groups(kobj, (*ktype).default_groups);
            if error != 0 {
                sysfs_remove_dir(kobj);
                return error;
            }
        }

        // kobj->sd may be deleted by an ancestor going away.  Hold an
        // extra reference so that it stays until the object is gone.
        kernfs_get((*kobj).sd);

        // If the object has ns_ops, its children need to be filtered based on
        // their namespace tags.  Enable namespace support on kobj->sd.
        let ops = kobj_child_ns_ops(kobj);
        if !ops.is_null() {
            let kind = (*ops).type_ as c_int;
            lupos_kobject_bug_on(!ns_type_is_valid(kind));
            lupos_kobject_bug_on(kobj_ns_type_registered(kind) == 0);

            lupos_kobject_enable_ns((*kobj).sd);
        }
    }
    0
}

/// The object and its ancestors.
///
/// # Safety
/// The objects are valid while the iterator is in use.
unsafe fn ancestors(kobj: *const kobject) -> impl Iterator<Item = *const kobject> {
    successors(Some(kobj), |kobj| {
        // SAFETY: Guaranteed by the caller.
        let parent = unsafe { (**kobj).parent };
        (!parent.is_null()).then_some(parent.cast_const())
    })
}

/// `get_kobj_path_length()`: 0 if an object has no name.
///
/// # Safety
/// `kobj` and its ancestors are valid.
unsafe fn path_length(kobj: *const kobject) -> c_int {
    let mut length: c_int = 1;

    // SAFETY: Guaranteed by the caller.
    unsafe {
        // Add 1 to strlen for leading '/' of each level.
        for parent in ancestors(kobj) {
            if (*parent).name.is_null() {
                return 0;
            }
            length = length.wrapping_add(strlen((*parent).name) as c_int + 1);
        }
    }
    length
}

/// `fill_kobj_path()`: returns false if the names got longer.
///
/// # Safety
/// `kobj` and its ancestors are valid, and `path` has `length` zeroes.
unsafe fn fill_path(kobj: *const kobject, path: *mut c_char, mut length: c_int) -> bool {
    length -= 1;

    // SAFETY: Guaranteed by the caller.
    unsafe {
        for parent in ancestors(kobj) {
            let name = (*parent).name;
            let cur = strlen(name) as c_int;
            // back up enough to print this name with '/'
            length = length.wrapping_sub(cur);
            if length <= 0 {
                return false;
            }
            path.offset(length as isize)
                .copy_from_nonoverlapping(name, cur as usize);
            length -= 1;
            *path.offset(length as isize) = b'/' as c_char;
        }

        lupos_kobject_debug_path(kobj, path);
    }
    true
}

/// Allocate memory and fill in the path for an object.
///
/// Return: The newly allocated memory, caller must free with kfree().
///
/// # Safety
/// `kobj` and its ancestors are valid.
#[no_mangle]
pub unsafe extern "C" fn kobject_get_path(kobj: *const kobject, gfp_mask: Gfp) -> *mut c_char {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        loop {
            let len = path_length(kobj);
            if len == 0 {
                return null_mut();
            }
            let path = lupos_kobject_zalloc(len as usize, gfp_mask).cast::<c_char>();
            if path.is_null() || fill_path(kobj, path, len) {
                return path;
            }
            kfree(path.cast());
        }
    }
}

/// The entry of an object in the list of its kset.
///
/// # Safety
/// `kobj` is valid.
unsafe fn entry(kobj: *mut kobject) -> *mut ListHead {
    // SAFETY: Guaranteed by the caller.
    unsafe { (&raw mut (*kobj).entry).cast() }
}

/// `kobj_kset_join()`: add the object to its kset's list.
///
/// # Safety
/// `kobj` is valid.
unsafe fn kset_join(kobj: *mut kobject) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let kset = (*kobj).kset;
        if kset.is_null() {
            return;
        }

        kobject_get(&raw mut (*kset).kobj);
        lupos_kset_lock(kset);
        list_add_tail(entry(kobj), (&raw mut (*kset).list).cast());
        lupos_kset_unlock(kset);
    }
}

/// `kobj_kset_leave()`: remove the object from its kset's list.
///
/// # Safety
/// `kobj` is valid.
unsafe fn kset_leave(kobj: *mut kobject) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let kset = (*kobj).kset;
        if kset.is_null() {
            return;
        }

        lupos_kset_lock(kset);
        list_del_init(entry(kobj));
        lupos_kset_unlock(kset);
        kobject_put(&raw mut (*kset).kobj);
    }
}

/// `kobject_init_internal()`.
///
/// # Safety
/// `kobj` is valid.
unsafe fn init_internal(kobj: *mut kobject) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        Refcount::new(&raw mut (*kobj).kref).set(1);
        let entry = entry(kobj);
        (*entry).next = entry;
        (*entry).prev = entry;
        (*kobj).set_state_in_sysfs(0);
        (*kobj).set_state_add_uevent_sent(0);
        (*kobj).set_state_remove_uevent_sent(0);
        (*kobj).set_state_initialized(1);
    }
}

/// `kobject_add_internal()`, for the functions with a format as well.
///
/// # Safety
/// `kobj` is null or valid.
#[no_mangle]
pub(crate) unsafe extern "C" fn lupos_kobject_add_internal(kobj: *mut kobject) -> c_int {
    if kobj.is_null() {
        return -ENOENT;
    }

    // SAFETY: Guaranteed by the caller.
    unsafe {
        if (*kobj).name.is_null() || *(*kobj).name == 0 {
            lupos_kobject_message(kobj, Message::EmptyName);
            return -EINVAL;
        }

        let mut parent = kobject_get((*kobj).parent);

        // join kset if set, use it as parent if we do not already have one
        let kset = (*kobj).kset;
        if !kset.is_null() {
            if parent.is_null() {
                parent = kobject_get(&raw mut (*kset).kobj);
            }
            kset_join(kobj);
            (*kobj).parent = parent;
        }

        lupos_kobject_debug_add(kobj, parent);

        let error = create_dir(kobj);
        if error != 0 {
            kset_leave(kobj);
            kobject_put(parent);
            (*kobj).parent = null_mut();

            // be noisy on error issues
            lupos_kobject_add_failed(kobj, parent, error);
        } else {
            (*kobj).set_state_in_sysfs(1);
        }
        error
    }
}

/// The end of `kobject_set_name_vargs()`: take over the formatted name `s`, or fail if it
/// is null.
///
/// # Safety
/// `kobj` is valid, and `s` is null or from `kvasprintf_const()`.
#[no_mangle]
pub(crate) unsafe extern "C" fn lupos_kobject_take_name(
    kobj: *mut kobject,
    mut s: *const c_char,
) -> c_int {
    if s.is_null() {
        return -ENOMEM;
    }

    // SAFETY: Guaranteed by the caller.
    unsafe {
        // ewww... some of these buggers have '/' in the name ... If
        // that's the case, we need to make sure we have an actual
        // allocated copy to modify, since kvasprintf_const may have
        // returned something from .rodata.
        if !strchr(s, c_int::from(b'/')).is_null() {
            let t = kstrdup(s, GFP_KERNEL);
            kfree_const(s.cast());
            if t.is_null() {
                return -ENOMEM;
            }
            s = strreplace(t, b'/' as c_char, b'!' as c_char);
        }
        kfree_const((*kobj).name.cast());
        (*kobj).name = s;
    }
    0
}

/// Initialize a kobject structure.
///
/// This function will properly initialize a kobject such that it can then
/// be passed to the kobject_add() call.
///
/// After this function is called, the kobject MUST be cleaned up by a call
/// to kobject_put(), not by a call to kfree directly to ensure that all of
/// the memory is cleaned up properly.
///
/// # Safety
/// `kobj` is null or valid, and `ktype` null or a type.
#[no_mangle]
pub unsafe extern "C" fn kobject_init(kobj: *mut kobject, ktype: *const kobj_type) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if kobj.is_null() {
            lupos_kobject_message(kobj, Message::NoObject);
            return;
        }
        if ktype.is_null() {
            lupos_kobject_message(kobj, Message::NoType);
            return;
        }
        if (*kobj).state_initialized() != 0 {
            // do not error out as sometimes we can recover
            lupos_kobject_message(kobj, Message::InitTwice);
        }

        init_internal(kobj);
        (*kobj).ktype = ktype;
    }
}

/// The old path of an object for a uevent: `DEVPATH_OLD=<path>`, or null without memory.
///
/// # Safety
/// `kobj` and its ancestors are valid.
unsafe fn old_path(kobj: *const kobject) -> *mut c_char {
    const PREFIX: &CStr = c"DEVPATH_OLD=";

    // SAFETY: Guaranteed by the caller. Both strings fit, with the NUL.
    unsafe {
        let devpath = kobject_get_path(kobj, GFP_KERNEL);
        if devpath.is_null() {
            return null_mut();
        }

        let prefix = PREFIX.count_bytes();
        let len = strlen(devpath);
        let string = lupos_kobject_zalloc(len + 15, GFP_KERNEL).cast::<c_char>();
        if !string.is_null() {
            string.copy_from_nonoverlapping(PREFIX.as_ptr().cast(), prefix);
            string
                .add(prefix)
                .copy_from_nonoverlapping(devpath, len + 1);
        }
        kfree(devpath.cast());
        string
    }
}

/// Tell user space that an object was moved from its old path.
///
/// # Safety
/// `kobj` is valid and `old_path` is from `old_path()`.
unsafe fn uevent_move(kobj: *mut kobject, old_path: *mut c_char) {
    let mut envp = [old_path, null_mut()];

    // SAFETY: Guaranteed by the caller.
    unsafe { kobject_uevent_env(kobj, KOBJ_MOVE, envp.as_mut_ptr()) };
}

/// Change the name of an object.
///
/// It is the responsibility of the caller to provide mutual
/// exclusion between two different calls of kobject_rename
/// on the same kobject and to ensure that new_name is valid and
/// won't conflict with other kobjects.
///
/// # Safety
/// `kobj` is null or valid, and `new_name` is a string.
#[no_mangle]
pub unsafe extern "C" fn kobject_rename(kobj: *mut kobject, new_name: *const c_char) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if kobject_get(kobj).is_null() {
            return -EINVAL;
        }
        if (*kobj).parent.is_null() {
            kobject_put(kobj);
            return -EINVAL;
        }

        let mut error = -ENOMEM;
        let mut dup_name = null();
        let devpath = old_path(kobj);
        if !devpath.is_null() {
            let name = kstrdup_const(new_name, GFP_KERNEL);
            if !name.is_null() {
                dup_name = name;
                error = sysfs_rename_dir_ns(kobj, new_name, kobject_namespace(kobj));
                if error == 0 {
                    // Install the new kobject name
                    dup_name = (*kobj).name;
                    (*kobj).name = name;

                    // This function is mostly/only used for network interface.
                    // Some hotplug package track interfaces by their name and
                    // therefore want to know when the name is changed by the user.
                    uevent_move(kobj, devpath);
                }
            }
        }

        kfree_const(dup_name.cast());
        kfree(devpath.cast());
        kobject_put(kobj);
        error
    }
}

/// Move object to another parent, which can be NULL.
///
/// # Safety
/// The objects are null or valid.
#[no_mangle]
pub unsafe extern "C" fn kobject_move(kobj: *mut kobject, new_parent: *mut kobject) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if kobject_get(kobj).is_null() {
            return -EINVAL;
        }
        let mut new_parent = kobject_get(new_parent);
        if new_parent.is_null() && !(*kobj).kset.is_null() {
            new_parent = kobject_get(&raw mut (*(*kobj).kset).kobj);
        }

        // old object path
        let mut error = -ENOMEM;
        let devpath = old_path(kobj);
        if !devpath.is_null() {
            error = sysfs_move_dir_ns(kobj, new_parent, kobject_namespace(kobj));
            if error == 0 {
                let old_parent = (*kobj).parent;
                (*kobj).parent = new_parent;
                new_parent = null_mut();
                kobject_put(old_parent);
                uevent_move(kobj, devpath);
            }
        }

        kobject_put(new_parent);
        kobject_put(kobj);
        kfree(devpath.cast());
        error
    }
}

/// `__kobject_del()`.
///
/// # Safety
/// `kobj` is valid.
unsafe fn del(kobj: *mut kobject) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let sd = (*kobj).sd;
        let ktype = (*kobj).ktype;

        if !ktype.is_null() {
            sysfs_remove_groups(kobj, (*ktype).default_groups);
        }

        // send "remove" if the caller did not do it but sent "add"
        if (*kobj).state_add_uevent_sent() != 0 && (*kobj).state_remove_uevent_sent() == 0 {
            lupos_kobject_debug(kobj, Debug::AutoRemove);
            kobject_uevent(kobj, KOBJ_REMOVE);
        }

        sysfs_remove_dir(kobj);
        kernfs_put(sd);

        (*kobj).set_state_in_sysfs(0);
        kset_leave(kobj);
        (*kobj).parent = null_mut();
    }
}

/// Unlink kobject from hierarchy.
///
/// This is the function that should be called to delete an object
/// successfully added via kobject_add().
///
/// # Safety
/// `kobj` is null or valid.
#[no_mangle]
pub unsafe extern "C" fn kobject_del(kobj: *mut kobject) {
    if kobj.is_null() {
        return;
    }

    // SAFETY: Guaranteed by the caller.
    unsafe {
        let parent = (*kobj).parent;
        del(kobj);
        kobject_put(parent);
    }
}

/// Increment refcount for object.
///
/// # Safety
/// `kobj` is null or valid.
#[no_mangle]
pub unsafe extern "C" fn kobject_get(kobj: *mut kobject) -> *mut kobject {
    if !kobj.is_null() {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            if (*kobj).state_initialized() == 0 {
                lupos_kobject_message(kobj, Message::GetUninitialized);
            }
            Refcount::new(&raw mut (*kobj).kref).inc();
        }
    }
    kobj
}

/// Increment refcount for object unless it is zero.
///
/// # Safety
/// `kobj` is null or valid.
#[no_mangle]
pub unsafe extern "C" fn kobject_get_unless_zero(kobj: *mut kobject) -> *mut kobject {
    // SAFETY: Guaranteed by the caller.
    if kobj.is_null() || !unsafe { Refcount::new(&raw mut (*kobj).kref).inc_not_zero() } {
        return null_mut();
    }
    kobj
}

/// `kobject_cleanup()`: free kobject resources. Returns the parent, whose reference the
/// caller must put.
///
/// # Safety
/// `kobj` is valid and has no references.
unsafe fn cleanup(kobj: *mut kobject) -> *mut kobject {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let mut parent = (*kobj).parent;
        let t = (*kobj).ktype;
        let name = (*kobj).name;
        let release = if t.is_null() { None } else { (*t).release };

        lupos_kobject_debug(kobj, Debug::Cleanup);

        if !t.is_null() && release.is_none() {
            lupos_kobject_debug(kobj, Debug::NoRelease);
        }

        // remove from sysfs if the caller did not do it
        if (*kobj).state_in_sysfs() != 0 {
            lupos_kobject_debug(kobj, Debug::AutoDel);
            del(kobj);
        } else {
            // avoid dropping the parent reference unnecessarily
            parent = null_mut();
        }

        if let Some(release) = release {
            lupos_kobject_debug(kobj, Debug::Release);
            release(kobj);
        }

        // free name if we allocated it
        if !name.is_null() {
            lupos_kobject_debug_name(name);
            kfree_const(name.cast());
        }
        parent
    }
}

/// Decrement refcount for object.
///
/// Decrement the refcount, and if 0, call kobject_cleanup().
///
/// # Safety
/// `kobj` is null or valid.
#[no_mangle]
pub unsafe extern "C" fn kobject_put(mut kobj: *mut kobject) {
    // The C recurses for the parent.
    while !kobj.is_null() {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            if (*kobj).state_initialized() == 0 {
                lupos_kobject_message(kobj, Message::PutUninitialized);
            }
            if !Refcount::new(&raw mut (*kobj).kref).dec_and_test() {
                return;
            }
            kobj = cleanup(kobj);
        }
    }
}

/// A type of objects that is never written.
#[repr(transparent)]
struct ConstType(kobj_type);

// SAFETY: The type and what it points to are never written.
unsafe impl Sync for ConstType {}

unsafe extern "C" fn dynamic_release(kobj: *mut kobject) {
    // SAFETY: The object is from kobject_create_and_add().
    unsafe {
        lupos_kobject_debug(kobj, Debug::DynamicRelease);
        kfree(kobj.cast());
    }
}

static DYNAMIC_TYPE: ConstType = ConstType(kobj_type {
    release: Some(dynamic_release),
    sysfs_ops: &raw const kobj_sysfs_ops,
    default_groups: null_mut(),
    child_ns_type: None,
    namespace: None,
    get_ownership: None,
});

/// Create a struct kobject dynamically and register it with sysfs.
///
/// This function creates a kobject structure dynamically and registers it
/// with sysfs.  When you are finished with this structure, call
/// kobject_put() and the structure will be dynamically freed when
/// it is no longer being used.
///
/// If the kobject was not able to be created, NULL will be returned.
///
/// # Safety
/// `name` is a string and `parent` is null or valid.
#[no_mangle]
pub unsafe extern "C" fn kobject_create_and_add(
    name: *const c_char,
    parent: *mut kobject,
) -> *mut kobject {
    // SAFETY: Guaranteed by the caller. The object is new.
    unsafe {
        let kobj = lupos_kobject_zalloc(size_of::<kobject>(), GFP_KERNEL).cast::<kobject>();
        if kobj.is_null() {
            return null_mut();
        }
        kobject_init(kobj, &raw const DYNAMIC_TYPE.0);

        let retval = kobject_add(kobj, parent, c"%s".as_ptr().cast(), name);
        if retval != 0 {
            lupos_kobject_create_failed(retval);
            kobject_put(kobj);
            return null_mut();
        }
        kobj
    }
}

/// Initialize a kset for use.
///
/// # Safety
/// `k` is valid.
#[no_mangle]
pub unsafe extern "C" fn kset_init(k: *mut kset) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        init_internal(&raw mut (*k).kobj);
        let list = (&raw mut (*k).list).cast::<ListHead>();
        (*list).next = list;
        (*list).prev = list;
        lupos_kset_lock_init(k);
    }
}

// default kobject attribute operations

unsafe extern "C" fn attr_show(
    kobj: *mut kobject,
    attr: *mut attribute,
    buf: *mut c_char,
) -> isize {
    const { assert!(offset_of!(kobj_attribute, attr) == 0) };
    let kattr = attr.cast::<kobj_attribute>();

    // SAFETY: sysfs passes an attribute that belongs to a kobj_attribute. The function
    // for a const attribute has the same address and the same arguments.
    unsafe {
        match (*kattr).__bindgen_anon_1.show {
            Some(show) => show(kobj, kattr, buf),
            None => -EIO,
        }
    }
}

unsafe extern "C" fn attr_store(
    kobj: *mut kobject,
    attr: *mut attribute,
    buf: *const c_char,
    count: usize,
) -> isize {
    let kattr = attr.cast::<kobj_attribute>();

    // SAFETY: As above.
    unsafe {
        match (*kattr).__bindgen_anon_2.store {
            Some(store) => store(kobj, kattr, buf, count),
            None => -EIO,
        }
    }
}

/// The operations of attributes that are a `struct kobj_attribute`.
#[no_mangle]
pub static kobj_sysfs_ops: sysfs_ops = sysfs_ops {
    show: Some(attr_show),
    store: Some(attr_store),
};

/// Initialize and add a kset.
///
/// NOTE: On error, the kset.kobj.name allocated by() kobj_set_name()
/// is freed, it can not be used any more.
///
/// # Safety
/// `k` is null or valid.
#[no_mangle]
pub unsafe extern "C" fn kset_register(k: *mut kset) -> c_int {
    if k.is_null() {
        return -EINVAL;
    }

    // SAFETY: Guaranteed by the caller.
    unsafe {
        let kobj = &raw mut (*k).kobj;
        if (*kobj).ktype.is_null() {
            lupos_kobject_message(kobj, Message::KsetWithoutType);
            return -EINVAL;
        }

        kset_init(k);
        let err = lupos_kobject_add_internal(kobj);
        if err != 0 {
            kfree_const((*kobj).name.cast());
            // Set it to NULL to avoid accessing bad pointer in callers.
            (*kobj).name = null();
            return err;
        }
        kobject_uevent(kobj, KOBJ_ADD);
    }
    0
}

/// Remove a kset.
///
/// # Safety
/// `k` is null or valid.
#[no_mangle]
pub unsafe extern "C" fn kset_unregister(k: *mut kset) {
    if k.is_null() {
        return;
    }

    // SAFETY: Guaranteed by the caller.
    unsafe {
        kobject_del(&raw mut (*k).kobj);
        kobject_put(&raw mut (*k).kobj);
    }
}

/// Search for object in kset.
///
/// Lock the kset and iterate over its list,
/// looking for a matching kobject. If matching object is found
/// take a reference and return the object.
///
/// # Safety
/// `kset` is valid and `name` is a string.
#[no_mangle]
pub unsafe extern "C" fn kset_find_obj(kset: *mut kset, name: *const c_char) -> *mut kobject {
    let mut ret = null_mut();

    // SAFETY: Guaranteed by the caller. The lock keeps the objects on the list.
    unsafe {
        lupos_kset_lock(kset);

        let head = (&raw const (*kset).list).cast::<ListHead>();
        let mut next = (*head).next.cast_const();
        while next != head {
            let k = next
                .wrapping_byte_sub(offset_of!(kobject, entry))
                .cast_mut()
                .cast::<kobject>();
            if !(*k).name.is_null() && strcmp((*k).name, name) == 0 {
                ret = kobject_get_unless_zero(k);
                break;
            }
            next = (*next).next;
        }

        lupos_kset_unlock(kset);
    }
    ret
}

unsafe extern "C" fn kset_release(kobj: *mut kobject) {
    // SAFETY: The object is that of a kset from kset_create_and_add().
    unsafe {
        lupos_kobject_debug(kobj, Debug::KsetRelease);
        let kset = kobj.wrapping_byte_sub(offset_of!(kset, kobj));
        kfree(kset.cast());
    }
}

unsafe extern "C" fn kset_get_ownership(kobj: *const kobject, uid: *mut kuid_t, gid: *mut kgid_t) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if !(*kobj).parent.is_null() {
            kobject_get_ownership((*kobj).parent, uid, gid);
        }
    }
}

static KSET_TYPE: ConstType = ConstType(kobj_type {
    release: Some(kset_release),
    sysfs_ops: &raw const kobj_sysfs_ops,
    default_groups: null_mut(),
    child_ns_type: None,
    namespace: None,
    get_ownership: Some(kset_get_ownership),
});

/// Create a struct kset dynamically and add it to sysfs.
///
/// This function creates a kset structure dynamically and registers it
/// with sysfs.  When you are finished with this structure, call
/// kset_unregister() and the structure will be dynamically freed when it
/// is no longer being used.
///
/// If the kset was not able to be created, NULL will be returned.
///
/// # Safety
/// `name` is a string, and `uevent_ops` and `parent_kobj` are null or valid.
#[no_mangle]
pub unsafe extern "C" fn kset_create_and_add(
    name: *const c_char,
    uevent_ops: *const kset_uevent_ops,
    parent_kobj: *mut kobject,
) -> *mut kset {
    // SAFETY: Guaranteed by the caller. The kset is new.
    unsafe {
        let kset = lupos_kobject_zalloc(size_of::<kset>(), GFP_KERNEL).cast::<kset>();
        if kset.is_null() {
            return null_mut();
        }
        let kobj = &raw mut (*kset).kobj;
        if kobject_set_name(kobj, c"%s".as_ptr().cast(), name) != 0 {
            kfree(kset.cast());
            return null_mut();
        }
        (*kset).uevent_ops = uevent_ops;
        (*kobj).parent = parent_kobj;

        // The kobject of this kset will have a type of kset_ktype and belong to
        // no kset itself.  That way we can properly free it when it is
        // finished being used.
        (*kobj).ktype = &raw const KSET_TYPE.0;
        (*kobj).kset = null_mut();

        if kset_register(kset) != 0 {
            kfree(kset.cast());
            return null_mut();
        }
        kset
    }
}

/// `kobj_ns_ops_tbl`, which the lock in kobject_helpers.c protects.
static mut NS_OPS: [*const kobj_ns_type_operations; NS_TYPES] = [null(); NS_TYPES];

/// Call `f` with the entry of the table for this type, if it is valid, under the lock.
fn with_ns_ops<R>(
    kind: c_int,
    f: impl FnOnce(Option<&mut *const kobj_ns_type_operations>) -> R,
) -> R {
    // SAFETY: The lock excludes other users of the table.
    unsafe {
        lupos_kobject_ns_lock();
        let ops = if ns_type_is_valid(kind) {
            Some(&mut *(&raw mut NS_OPS[kind as usize]))
        } else {
            None
        };
        let ret = f(ops);
        lupos_kobject_ns_unlock();
        ret
    }
}

/// Register the operations of a namespace type.
///
/// # Safety
/// `ops` stays valid.
#[no_mangle]
pub unsafe extern "C" fn kobj_ns_type_register(ops: *const kobj_ns_type_operations) -> c_int {
    // SAFETY: Guaranteed by the caller.
    let kind = unsafe { (*ops).type_ } as c_int;

    with_ns_ops(kind, |entry| match entry {
        None => -EINVAL,
        Some(entry) if !entry.is_null() => -EBUSY,
        Some(entry) => {
            *entry = ops;
            0
        }
    })
}

/// Whether a namespace type is registered.
#[no_mangle]
pub extern "C" fn kobj_ns_type_registered(kind: c_int) -> c_int {
    with_ns_ops(kind, |entry| {
        c_int::from(entry.is_some_and(|ops| !ops.is_null()))
    })
}

/// The namespace operations for the children of an object, or null.
///
/// # Safety
/// `parent` is null or valid.
#[no_mangle]
pub unsafe extern "C" fn kobj_child_ns_ops(
    parent: *const kobject,
) -> *const kobj_ns_type_operations {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if parent.is_null() || (*parent).ktype.is_null() {
            return null();
        }
        match (*(*parent).ktype).child_ns_type {
            Some(child_ns_type) => child_ns_type(parent),
            None => null(),
        }
    }
}

/// The namespace operations of an object, or null.
///
/// # Safety
/// `kobj` is valid.
#[no_mangle]
pub unsafe extern "C" fn kobj_ns_ops(kobj: *const kobject) -> *const kobj_ns_type_operations {
    // SAFETY: Guaranteed by the caller.
    unsafe { kobj_child_ns_ops((*kobj).parent) }
}

/// Whether the current task may mount a file system for its namespace.
#[no_mangle]
pub extern "C" fn kobj_ns_current_may_mount(kind: c_int) -> bool {
    with_ns_ops(kind, |entry| {
        // SAFETY: Registered operations stay valid.
        let ops = entry.and_then(|ops| unsafe { ops.as_ref() });
        // SAFETY: The function has no requirements. All operations have it.
        ops.and_then(|ops| ops.current_may_mount)
            .is_none_or(|current_may_mount| unsafe { current_may_mount() })
    })
}

/// Take a reference to the namespace of the current task, or null.
#[no_mangle]
pub extern "C" fn kobj_ns_grab_current(kind: c_int) -> *mut ns_common {
    with_ns_ops(kind, |entry| {
        // SAFETY: Registered operations stay valid.
        let ops = entry.and_then(|ops| unsafe { ops.as_ref() });
        // SAFETY: The function has no requirements. All operations have it.
        ops.and_then(|ops| ops.grab_current_ns)
            .map_or(null_mut(), |grab_current_ns| unsafe { grab_current_ns() })
    })
}

/// Drop a reference to a namespace.
///
/// # Safety
/// `ns` is from `kobj_ns_grab_current()`.
#[no_mangle]
pub unsafe extern "C" fn kobj_ns_drop(kind: c_int, ns: *mut ns_common) {
    with_ns_ops(kind, |entry| {
        // SAFETY: Registered operations stay valid.
        let ops = entry.and_then(|ops| unsafe { ops.as_ref() });
        if let Some(drop_ns) = ops.and_then(|ops| ops.drop_ns) {
            // SAFETY: Guaranteed by the caller.
            unsafe { drop_ns(ns) };
        }
    });
}
