// SPDX-License-Identifier: GPL-2.0
/*
 *	Wrapper functions for 16bit uid back compatibility. All nicely tied
 *	together in the faint hope we can take the out in five years time.
 */
use core::ffi::{c_int, c_long};

use crate::layout::{cred, group_info, kgid_t, kuid_t, user_namespace};

const EPERM: c_long = 1;
const ENOMEM: c_long = 12;
const EFAULT: c_long = 14;
const EINVAL: c_long = 22;
const NGROUPS_MAX: u32 = 65536;

/// A 16-bit ID, `old_uid_t` or `old_gid_t`.
type OldId = u16;

#[allow(improper_ctypes)]
extern "C" {
    static overflowuid: c_int;
    static overflowgid: c_int;

    fn __sys_setuid(uid: u32) -> c_long;
    fn __sys_setgid(gid: u32) -> c_long;
    fn __sys_setreuid(ruid: u32, euid: u32) -> c_long;
    fn __sys_setregid(rgid: u32, egid: u32) -> c_long;
    fn __sys_setresuid(ruid: u32, euid: u32, suid: u32) -> c_long;
    fn __sys_setresgid(rgid: u32, egid: u32, sgid: u32) -> c_long;
    fn __sys_setfsuid(uid: u32) -> c_long;
    fn __sys_setfsgid(gid: u32) -> c_long;
    fn ksys_fchown(fd: u32, user: u32, group: u32) -> c_int;

    fn from_kuid_munged(ns: *mut user_namespace, uid: kuid_t) -> u32;
    fn from_kgid_munged(ns: *mut user_namespace, gid: kgid_t) -> u32;
    fn make_kgid(ns: *mut user_namespace, gid: u32) -> kgid_t;
    fn may_setgroups() -> bool;
    fn groups_alloc(count: c_int) -> *mut group_info;
    fn groups_sort(info: *mut group_info);
    fn set_current_groups(info: *mut group_info) -> c_int;

    // Inline functions of C, in uid16_helpers.c.
    fn lupos_uid16_chown(name: *const u8, user: u32, group: u32, follow: bool) -> c_long;
    fn lupos_uid16_cred() -> *const cred;
    fn lupos_uid16_put(id: OldId, to: *mut OldId) -> c_int;
    fn lupos_uid16_get(id: *mut OldId, from: *const OldId) -> c_int;
    fn lupos_uid16_put_groups(info: *mut group_info);
}

/// `low2highuid()` and `low2highgid()`: -1 is different in 16 bits than it is in 32 bits.
fn widen(id: OldId) -> u32 {
    if id == OldId::MAX {
        u32::MAX
    } else {
        u32::from(id)
    }
}

fn narrow(id: u32, overflow: *const c_int) -> OldId {
    match OldId::try_from(id) {
        Ok(id) => id,
        // SAFETY: One of the two sysctls, which can change at any time.
        Err(_) => unsafe { overflow.read_volatile() as OldId },
    }
}

/// `high2lowuid(from_kuid_munged())`.
///
/// # Safety
/// `ns` is valid.
unsafe fn low_uid(ns: *mut user_namespace, uid: kuid_t) -> OldId {
    // SAFETY: Guaranteed by the caller.
    unsafe { narrow(from_kuid_munged(ns, uid), &raw const overflowuid) }
}

/// `high2lowgid(from_kgid_munged())`.
///
/// # Safety
/// `ns` is valid.
unsafe fn low_gid(ns: *mut user_namespace, gid: kgid_t) -> OldId {
    // SAFETY: Guaranteed by the caller.
    unsafe { narrow(from_kgid_munged(ns, gid), &raw const overflowgid) }
}

/// Write three IDs to user space, up to the first error.
///
/// # Safety
/// Called from a system call.
unsafe fn put_three(ids: [OldId; 3], to: [*mut OldId; 3]) -> c_long {
    for (id, to) in ids.into_iter().zip(to) {
        // SAFETY: Guaranteed by the caller; the leaf checks the address.
        let err = unsafe { lupos_uid16_put(id, to) };
        if err != 0 {
            return c_long::from(err);
        }
    }
    0
}

/// chown16() and lchown16().
///
/// # Safety
/// Called from the system calls. `name` is checked when it is used.
#[no_mangle]
pub unsafe extern "C" fn lupos_chown16(
    name: *const u8,
    user: OldId,
    group: OldId,
    follow: bool,
) -> c_long {
    // SAFETY: Guaranteed by the caller.
    unsafe { lupos_uid16_chown(name, widen(user), widen(group), follow) }
}

/// fchown16().
#[no_mangle]
pub extern "C" fn lupos_fchown16(fd: u32, user: OldId, group: OldId) -> c_long {
    // SAFETY: Takes any descriptor.
    unsafe { c_long::from(ksys_fchown(fd, widen(user), widen(group))) }
}

/// setregid16().
#[no_mangle]
pub extern "C" fn lupos_setregid16(rgid: OldId, egid: OldId) -> c_long {
    // SAFETY: Takes any IDs.
    unsafe { __sys_setregid(widen(rgid), widen(egid)) }
}

/// setgid16().
#[no_mangle]
pub extern "C" fn lupos_setgid16(gid: OldId) -> c_long {
    // SAFETY: Takes any ID.
    unsafe { __sys_setgid(widen(gid)) }
}

/// setreuid16().
#[no_mangle]
pub extern "C" fn lupos_setreuid16(ruid: OldId, euid: OldId) -> c_long {
    // SAFETY: Takes any IDs.
    unsafe { __sys_setreuid(widen(ruid), widen(euid)) }
}

/// setuid16().
#[no_mangle]
pub extern "C" fn lupos_setuid16(uid: OldId) -> c_long {
    // SAFETY: Takes any ID.
    unsafe { __sys_setuid(widen(uid)) }
}

/// setresuid16().
#[no_mangle]
pub extern "C" fn lupos_setresuid16(ruid: OldId, euid: OldId, suid: OldId) -> c_long {
    // SAFETY: Takes any IDs.
    unsafe { __sys_setresuid(widen(ruid), widen(euid), widen(suid)) }
}

/// getresuid16().
///
/// # Safety
/// Called from the system call. The addresses are checked when they are used.
#[no_mangle]
pub unsafe extern "C" fn lupos_getresuid16(
    ruidp: *mut OldId,
    euidp: *mut OldId,
    suidp: *mut OldId,
) -> c_long {
    // SAFETY: The credentials of the current task stay valid.
    unsafe {
        let cred = lupos_uid16_cred();
        let ns = (*cred).user_ns;
        put_three(
            [
                low_uid(ns, (*cred).uid),
                low_uid(ns, (*cred).euid),
                low_uid(ns, (*cred).suid),
            ],
            [ruidp, euidp, suidp],
        )
    }
}

/// setresgid16().
#[no_mangle]
pub extern "C" fn lupos_setresgid16(rgid: OldId, egid: OldId, sgid: OldId) -> c_long {
    // SAFETY: Takes any IDs.
    unsafe { __sys_setresgid(widen(rgid), widen(egid), widen(sgid)) }
}

/// getresgid16().
///
/// # Safety
/// Called from the system call. The addresses are checked when they are used.
#[no_mangle]
pub unsafe extern "C" fn lupos_getresgid16(
    rgidp: *mut OldId,
    egidp: *mut OldId,
    sgidp: *mut OldId,
) -> c_long {
    // SAFETY: The credentials of the current task stay valid.
    unsafe {
        let cred = lupos_uid16_cred();
        let ns = (*cred).user_ns;
        put_three(
            [
                low_gid(ns, (*cred).gid),
                low_gid(ns, (*cred).egid),
                low_gid(ns, (*cred).sgid),
            ],
            [rgidp, egidp, sgidp],
        )
    }
}

/// setfsuid16().
#[no_mangle]
pub extern "C" fn lupos_setfsuid16(uid: OldId) -> c_long {
    // SAFETY: Takes any ID.
    unsafe { __sys_setfsuid(widen(uid)) }
}

/// setfsgid16().
#[no_mangle]
pub extern "C" fn lupos_setfsgid16(gid: OldId) -> c_long {
    // SAFETY: Takes any ID.
    unsafe { __sys_setfsgid(widen(gid)) }
}

/// getgroups16().
///
/// # Safety
/// Called from the system call. `list` is checked when it is used.
#[no_mangle]
pub unsafe extern "C" fn lupos_getgroups16(size: c_int, list: *mut OldId) -> c_long {
    if size < 0 {
        return -EINVAL;
    }

    // SAFETY: The credentials of the current task and their groups stay valid.
    unsafe {
        let cred = lupos_uid16_cred();
        let info = (*cred).group_info;
        let count = (*info).ngroups;
        if size != 0 {
            if count > size {
                return -EINVAL;
            }
            let gids: *const kgid_t = (&raw const (*info).gid).cast();
            for i in 0..count as usize {
                let group = low_gid((*cred).user_ns, *gids.add(i));
                if lupos_uid16_put(group, list.wrapping_add(i)) != 0 {
                    return -EFAULT;
                }
            }
        }
        c_long::from(count)
    }
}

/// # Safety
/// `info` has room for its groups and is not shared yet.
unsafe fn groups_from_user(info: *mut group_info, list: *const OldId) -> c_long {
    // SAFETY: Guaranteed by the caller; the leaf checks the addresses of user space.
    unsafe {
        let ns = (*lupos_uid16_cred()).user_ns;
        let gids: *mut kgid_t = (&raw mut (*info).gid).cast();
        for i in 0..(*info).ngroups as usize {
            let mut group = 0;
            if lupos_uid16_get(&mut group, list.wrapping_add(i)) != 0 {
                return -EFAULT;
            }

            let kgid = make_kgid(ns, widen(group));
            if kgid.val == u32::MAX {
                return -EINVAL;
            }
            gids.add(i).write(kgid);
        }
    }
    0
}

/// setgroups16().
///
/// # Safety
/// Called from the system call. `list` is checked when it is used.
#[no_mangle]
pub unsafe extern "C" fn lupos_setgroups16(size: c_int, list: *const OldId) -> c_long {
    // SAFETY: The groups are ours until they are installed, which takes another reference.
    unsafe {
        if !may_setgroups() {
            return -EPERM;
        }
        if size as u32 > NGROUPS_MAX {
            return -EINVAL;
        }

        let info = groups_alloc(size);
        if info.is_null() {
            return -ENOMEM;
        }
        let mut ret = groups_from_user(info, list);
        if ret == 0 {
            groups_sort(info);
            ret = c_long::from(set_current_groups(info));
        }
        lupos_uid16_put_groups(info);
        ret
    }
}

/// getuid16().
#[no_mangle]
pub extern "C" fn lupos_getuid16() -> c_long {
    // SAFETY: The credentials of the current task stay valid.
    unsafe {
        let cred = lupos_uid16_cred();
        c_long::from(low_uid((*cred).user_ns, (*cred).uid))
    }
}

/// geteuid16().
#[no_mangle]
pub extern "C" fn lupos_geteuid16() -> c_long {
    // SAFETY: The credentials of the current task stay valid.
    unsafe {
        let cred = lupos_uid16_cred();
        c_long::from(low_uid((*cred).user_ns, (*cred).euid))
    }
}

/// getgid16().
#[no_mangle]
pub extern "C" fn lupos_getgid16() -> c_long {
    // SAFETY: The credentials of the current task stay valid.
    unsafe {
        let cred = lupos_uid16_cred();
        c_long::from(low_gid((*cred).user_ns, (*cred).gid))
    }
}

/// getegid16().
#[no_mangle]
pub extern "C" fn lupos_getegid16() -> c_long {
    // SAFETY: The credentials of the current task stay valid.
    unsafe {
        let cred = lupos_uid16_cred();
        c_long::from(low_gid((*cred).user_ns, (*cred).egid))
    }
}
