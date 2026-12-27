// SPDX-License-Identifier: GPL-2.0

use core::ffi::{c_int, c_long, c_uint, c_void};
use core::mem::size_of_val;
use core::ptr::null_mut;

use crate::layout::{file, rw_semaphore, task_struct};

const EPERM: c_int = 1;
const ESRCH: c_int = 3;
const EBADF: c_int = 9;
const EFAULT: c_int = 14;
const EINVAL: c_int = 22;
const EOPNOTSUPP: c_int = 95;

// `enum kcmp_type`.
const FILE: c_int = 0;
const VM: c_int = 1;
const FILES: c_int = 2;
const FS: c_int = 3;
const SIGHAND: c_int = 4;
const IO: c_int = 5;
const SYSVSEM: c_int = 6;
const EPOLL_TFD: c_int = 7;
const TYPES: usize = 8;

/// `struct kcmp_epoll_slot`.
#[repr(C)]
#[derive(Default)]
struct EpollSlot {
    /// epoll file descriptor
    efd: u32,
    /// target file number
    tfd: u32,
    /// target offset within same numbered sequence
    toff: u32,
}

// The locks inside a task have empty structures without lockdep.
#[allow(improper_ctypes)]
extern "C" {
    fn fget_task(task: *mut task_struct, fd: c_uint) -> *mut file;
    fn fput(file: *mut file);
    fn down_read_killable(sem: *mut rw_semaphore) -> c_int;
    fn up_read(sem: *mut rw_semaphore);
    fn find_task_by_vpid(nr: c_int) -> *mut task_struct;

    // References, permissions and user memory, in kcmp_helpers.c.
    fn lupos_kcmp_rcu_lock();
    fn lupos_kcmp_rcu_unlock();
    fn lupos_kcmp_get_task(task: *mut task_struct);
    fn lupos_kcmp_put_task(task: *mut task_struct);
    fn lupos_kcmp_exec_lock(task: *mut task_struct) -> *mut rw_semaphore;
    fn lupos_kcmp_down_read_nested(sem: *mut rw_semaphore) -> c_int;
    fn lupos_kcmp_may_access(task: *mut task_struct) -> bool;
    fn lupos_kcmp_sem_undo(task: *mut task_struct, undo: *mut *mut c_void) -> bool;
    fn lupos_kcmp_copy_slot(slot: *mut EpollSlot, uslot: usize) -> bool;
    fn lupos_kcmp_epoll_target(epoll: *mut file, tfd: c_int, toff: usize) -> *mut file;
    fn lupos_kcmp_random(bytes: *mut c_void, len: usize);
}

/// We don't expose the real in-memory order of objects for security reasons.
/// But still the comparison results should be suitable for sorting. So we
/// obfuscate kernel pointers values and compare the production instead.
///
/// The obfuscation is done in two steps. First we xor the kernel pointer with
/// a random value, which puts pointer into a new position in a reordered space.
/// Secondly we multiply the xor production with a large odd random number to
/// permute its bits even more (the odd multiplier guarantees that the product
/// is unique ever after the high bits are truncated, since any odd number is
/// relative prime to 2^n).
///
/// Note also that the obfuscation itself is invisible to userspace and if needed
/// it can be changed to an alternate scheme.
///
/// Only written at boot.
static mut COOKIES: [[usize; 2]; TYPES] = [[0; 2]; TYPES];

/// `kptr_obfuscate()`.
fn obfuscate(v: *const c_void, ty: c_int) -> c_long {
    // SAFETY: No one writes the cookies after boot.
    let [mask, factor] = unsafe { COOKIES[ty as usize] };

    ((v as usize ^ mask).wrapping_mul(factor)) as c_long
}

/// `kcmp_ptr()`.
///
/// 0 - equal, i.e. v1 = v2
/// 1 - less than, i.e. v1 < v2
/// 2 - greater than, i.e. v1 > v2
/// 3 - not equal but ordering unavailable (reserved for future)
fn compare<T>(v1: *const T, v2: *const T, ty: c_int) -> c_int {
    let t1 = obfuscate(v1.cast(), ty);
    let t2 = obfuscate(v2.cast(), ty);

    c_int::from(t1 < t2) | c_int::from(t1 > t2) << 1
}

/// `get_file_raw_ptr()`: only to compare the pointer.
///
/// # Safety
/// The caller must have pinned the task
unsafe fn raw_file(task: *mut task_struct, idx: usize) -> *mut file {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let file = fget_task(task, idx as c_uint);
        if !file.is_null() {
            fput(file);
        }
        file
    }
}

/// `kcmp_unlock()`.
///
/// # Safety
/// `lock()` succeeded with these.
unsafe fn unlock(l1: *mut rw_semaphore, l2: *mut rw_semaphore) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if l2 != l1 {
            up_read(l2);
        }
        up_read(l1);
    }
}

/// `kcmp_lock()`.
///
/// # Safety
/// Both are valid and the caller may sleep.
unsafe fn lock(l1: *mut rw_semaphore, l2: *mut rw_semaphore) -> c_int {
    let (l1, l2) = if l2 > l1 { (l2, l1) } else { (l1, l2) };

    // SAFETY: Guaranteed by the caller.
    unsafe {
        let mut err = down_read_killable(l1);
        if err == 0 && l1 != l2 {
            err = lupos_kcmp_down_read_nested(l2);
            if err != 0 {
                up_read(l1);
            }
        }
        err
    }
}

/// `kcmp_epoll_target()`.
///
/// # Safety
/// The caller must have pinned the tasks
unsafe fn epoll_target(
    task1: *mut task_struct,
    task2: *mut task_struct,
    idx1: usize,
    uslot: usize,
) -> c_int {
    if !cfg!(CONFIG_EPOLL) {
        return -EOPNOTSUPP;
    }

    let mut slot = EpollSlot::default();

    // SAFETY: Guaranteed by the caller. The reference keeps the epoll file.
    unsafe {
        if !lupos_kcmp_copy_slot(&mut slot, uslot) {
            return -EFAULT;
        }

        let file = raw_file(task1, idx1);
        if file.is_null() {
            return -EBADF;
        }

        let epoll = fget_task(task2, slot.efd);
        if epoll.is_null() {
            return -EBADF;
        }

        let target = lupos_kcmp_epoll_target(epoll, slot.tfd as c_int, slot.toff as usize);
        fput(epoll);

        // IS_ERR()
        if target as usize >= -4095_isize as usize {
            return target as usize as c_int;
        }

        compare(file, target, FILE)
    }
}

/// Compare what two tasks have.
///
/// # Safety
/// The caller must have pinned the tasks, and may access them.
unsafe fn compare_tasks(
    task1: *mut task_struct,
    task2: *mut task_struct,
    ty: c_int,
    idx1: usize,
    idx2: usize,
) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        match ty {
            FILE => {
                let file1 = raw_file(task1, idx1);
                let file2 = raw_file(task2, idx2);

                if file1.is_null() || file2.is_null() {
                    -EBADF
                } else {
                    compare(file1, file2, ty)
                }
            }
            VM => compare((*task1).mm, (*task2).mm, ty),
            FILES => compare((*task1).files, (*task2).files, ty),
            FS => compare((*task1).real_fs, (*task2).real_fs, ty),
            SIGHAND => compare((*task1).sighand, (*task2).sighand, ty),
            IO => compare((*task1).io_context, (*task2).io_context, ty),
            SYSVSEM => {
                let (mut undo1, mut undo2) = (null_mut(), null_mut());

                if lupos_kcmp_sem_undo(task1, &mut undo1) && lupos_kcmp_sem_undo(task2, &mut undo2)
                {
                    compare(undo1, undo2, ty)
                } else {
                    -EOPNOTSUPP
                }
            }
            EPOLL_TFD => epoll_target(task1, task2, idx1, idx2),
            _ => -EINVAL,
        }
    }
}

/// `sys_kcmp()`, for the system call in kcmp_helpers.c.
#[no_mangle]
pub(crate) extern "C" fn lupos_kcmp(
    pid1: c_int,
    pid2: c_int,
    ty: c_int,
    idx1: usize,
    idx2: usize,
) -> c_int {
    // SAFETY: RCU keeps the tasks until they are pinned.
    unsafe {
        lupos_kcmp_rcu_lock();

        // Tasks are looked up in caller's PID namespace only.
        let task1 = find_task_by_vpid(pid1);
        let task2 = find_task_by_vpid(pid2);
        if task1.is_null() || task2.is_null() {
            lupos_kcmp_rcu_unlock();
            return -ESRCH;
        }

        lupos_kcmp_get_task(task1);
        lupos_kcmp_get_task(task2);

        lupos_kcmp_rcu_unlock();

        // One should have enough rights to inspect task details.
        let (lock1, lock2) = (lupos_kcmp_exec_lock(task1), lupos_kcmp_exec_lock(task2));
        let mut ret = lock(lock1, lock2);
        if ret == 0 {
            ret = if lupos_kcmp_may_access(task1) && lupos_kcmp_may_access(task2) {
                compare_tasks(task1, task2, ty, idx1, idx2)
            } else {
                -EPERM
            };
            unlock(lock1, lock2);
        }

        lupos_kcmp_put_task(task1);
        lupos_kcmp_put_task(task2);

        ret
    }
}

/// `kcmp_cookies_init()`, for the initcall in kcmp_helpers.c.
#[no_mangle]
#[link_section = ".init.text"]
pub(crate) extern "C" fn lupos_kcmp_init() -> c_int {
    // SAFETY: Called once at boot, before there are processes.
    unsafe {
        let cookies = &mut *(&raw mut COOKIES);

        lupos_kcmp_random(cookies.as_mut_ptr().cast(), size_of_val(cookies));

        for [_, factor] in cookies {
            *factor |= 1 << (usize::BITS - 1) | 1;
        }
    }
    0
}
