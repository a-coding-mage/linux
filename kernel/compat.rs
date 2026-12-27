// SPDX-License-Identifier: GPL-2.0-only
/*
 *  linux/kernel/compat.c
 *
 *  Kernel compatibililty routines for e.g. 32 bit syscall support
 *  on 64 bit kernels.
 *
 *  Copyright (C) 2002-2003 Stephen Rothwell, IBM Corporation
 */
use core::ffi::{c_int, c_long, c_void};

use crate::layout::{cpumask, rusage, sigevent, sigset_t, task_struct};

const EFAULT: c_int = 14;
const ENOMEM: c_int = 12;
const EINVAL: c_int = 22;

const SIG_BLOCK: c_int = 0;
const SIG_UNBLOCK: c_int = 1;
const SIG_SETMASK: c_int = 2;
/// `sigmask(SIGKILL) | sigmask(SIGSTOP)`
const UNBLOCKABLE: usize = 1 << (9 - 1) | 1 << (19 - 1);

const BITS_PER_COMPAT_LONG: usize = 32;

#[allow(improper_ctypes)]
extern "C" {
    static nr_cpu_ids: u32;

    fn set_current_blocked(set: *mut sigset_t);
    fn sched_setaffinity(pid: c_int, mask: *const cpumask) -> c_long;
    fn sched_getaffinity(pid: c_int, mask: *mut cpumask) -> c_long;

    // Access to user space and inline functions, in compat_helpers.c.
    fn lupos_compat_current() -> *mut task_struct;
    fn lupos_compat_access_ok(address: *const c_void, size: usize) -> bool;
    fn lupos_compat_get(value: *mut u32, from: *const u32) -> bool;
    fn lupos_compat_put(value: u32, to: *mut u32) -> bool;
    fn lupos_compat_copy_from(to: *mut c_void, from: *const c_void, size: usize) -> bool;
    fn lupos_compat_copy_to(to: *mut c_void, from: *const c_void, size: usize) -> bool;
    fn lupos_compat_cpumask_size() -> u32;
    fn lupos_compat_cpumask_alloc() -> *mut cpumask;
    fn lupos_compat_cpumask_free(mask: *mut cpumask);
}

/// sigprocmask() of 32-bit programs.
///
/// # Safety
/// Called from the system call. The addresses are checked when they are used.
#[no_mangle]
pub unsafe extern "C" fn lupos_compat_sigprocmask(
    how: c_int,
    nset: *const u32,
    oset: *mut u32,
) -> c_long {
    // SAFETY: Guaranteed by the caller; only the task itself changes its blocked signals.
    unsafe {
        let blocked = (*lupos_compat_current()).blocked;

        if !nset.is_null() {
            let mut word = 0;
            if !lupos_compat_get(&mut word, nset) {
                return -c_long::from(EFAULT);
            }
            let set = word as usize & !UNBLOCKABLE;

            let mut new = blocked;
            match how {
                SIG_BLOCK => new.sig[0] |= set,
                SIG_UNBLOCK => new.sig[0] &= !set,
                // sys_sigprocmask SIG_SETMASK sets the first (compat) word of the
                // blocked set of signals to the supplied signal set
                SIG_SETMASK => new.sig.as_mut_ptr().cast::<u32>().write(set as u32),
                _ => return -c_long::from(EINVAL),
            }

            set_current_blocked(&mut new);
        }

        if !oset.is_null() && !lupos_compat_put(blocked.sig[0] as u32, oset) {
            return -c_long::from(EFAULT);
        }
    }
    0
}

/// Copy resource usage to a 32-bit program.
///
/// # Safety
/// `usage` is valid. `to` is checked when it is used.
#[no_mangle]
pub unsafe extern "C" fn put_compat_rusage(usage: *const rusage, to: *mut c_void) -> c_int {
    // Both structures are sequences of numbers, long and int; compat_helpers.c checks it.
    const FIELDS: usize = size_of::<rusage>() / size_of::<c_long>();

    // SAFETY: Guaranteed by the caller.
    unsafe {
        let from: *const c_long = usage.cast();
        let short: [c_int; FIELDS] = core::array::from_fn(|i| *from.add(i) as c_int);
        if lupos_compat_copy_to(to, short.as_ptr().cast(), size_of_val(&short)) {
            0
        } else {
            -EFAULT
        }
    }
}

/// # Safety
/// `mask` is valid. `from` is checked when it is used.
unsafe fn get_user_cpu_mask(from: *const u32, mut len: u32, mask: *mut cpumask) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let size = lupos_compat_cpumask_size();
        if len < size {
            mask.cast::<u8>().write_bytes(0, size as usize);
        } else {
            len = size;
        }
        compat_get_bitmap(mask.cast(), from, len.wrapping_mul(8) as usize) as c_int
    }
}

/// sched_setaffinity() of 32-bit programs.
///
/// # Safety
/// Called from the system call. `from` is checked when it is used.
#[no_mangle]
pub unsafe extern "C" fn lupos_compat_setaffinity(
    pid: c_int,
    len: u32,
    from: *const u32,
) -> c_long {
    // SAFETY: Guaranteed by the caller; the mask is ours.
    unsafe {
        let mask = lupos_compat_cpumask_alloc();
        if mask.is_null() {
            return -c_long::from(ENOMEM);
        }

        let mut ret = get_user_cpu_mask(from, len, mask);
        if ret == 0 {
            ret = sched_setaffinity(pid, mask) as c_int;
        }
        lupos_compat_cpumask_free(mask);
        c_long::from(ret)
    }
}

/// sched_getaffinity() of 32-bit programs.
///
/// # Safety
/// Called from the system call. `to` is checked when it is used.
#[no_mangle]
pub unsafe extern "C" fn lupos_compat_getaffinity(pid: c_int, len: u32, to: *mut u32) -> c_long {
    // SAFETY: Guaranteed by the caller; the mask is ours.
    unsafe {
        if len.wrapping_mul(8) < nr_cpu_ids || len & 3 != 0 {
            return -c_long::from(EINVAL);
        }

        let mask = lupos_compat_cpumask_alloc();
        if mask.is_null() {
            return -c_long::from(ENOMEM);
        }

        let mut ret = sched_getaffinity(pid, mask) as c_int;
        if ret == 0 {
            let length = len.min(lupos_compat_cpumask_size());
            ret = if compat_put_bitmap(to, mask.cast(), length as usize * 8) != 0 {
                -EFAULT
            } else {
                length as c_int
            };
        }
        lupos_compat_cpumask_free(mask);
        c_long::from(ret)
    }
}

/// We currently only need the following fields from the sigevent
/// structure: sigev_value, sigev_signo, sig_notify and (sometimes
/// sigev_notify_thread_id).  The others are handled in user mode.
/// We also assume that copying sigev_value.sival_int is sufficient
/// to keep all the bits of sigev_value.sival_ptr intact.
///
/// # Safety
/// `event` is valid. `from` is checked when it is used.
#[no_mangle]
pub unsafe extern "C" fn get_compat_sigevent(event: *mut sigevent, from: *const u32) -> c_int {
    /// `sizeof(struct compat_sigevent)`; its first four fields are ints.
    const SIZE: usize = 64;

    // SAFETY: Guaranteed by the caller.
    unsafe {
        event.write_bytes(0, 1);
        if lupos_compat_access_ok(from.cast(), SIZE)
            && lupos_compat_get((&raw mut (*event).sigev_value).cast(), from)
            && lupos_compat_get((&raw mut (*event).sigev_signo).cast(), from.wrapping_add(1))
            && lupos_compat_get(
                (&raw mut (*event).sigev_notify).cast(),
                from.wrapping_add(2),
            )
            && lupos_compat_get((&raw mut (*event)._sigev_un).cast(), from.wrapping_add(3))
        {
            0
        } else {
            -EFAULT
        }
    }
}

/// The number of 32-bit words of a bitmap.
fn compat_longs(bits: usize) -> usize {
    bits.wrapping_add(BITS_PER_COMPAT_LONG - 1) / BITS_PER_COMPAT_LONG
}

/// Read a bitmap of a 32-bit program. An odd last word clears the rest of its long.
///
/// # Safety
/// `mask` has room for `bits` bits. `from` is checked when it is used.
#[no_mangle]
pub unsafe extern "C" fn compat_get_bitmap(
    mask: *mut usize,
    from: *const u32,
    bits: usize,
) -> c_long {
    let count = compat_longs(bits);

    // SAFETY: Guaranteed by the caller.
    unsafe {
        if !lupos_compat_access_ok(from.cast(), count * 4) {
            return -c_long::from(EFAULT);
        }

        for i in 0..count.div_ceil(2) {
            let (mut low, mut high) = (0, 0);
            if !lupos_compat_get(&mut low, from.wrapping_add(2 * i))
                || 2 * i + 1 < count && !lupos_compat_get(&mut high, from.wrapping_add(2 * i + 1))
            {
                return -c_long::from(EFAULT);
            }
            mask.add(i)
                .write((high as usize) << BITS_PER_COMPAT_LONG | low as usize);
        }
    }
    0
}

/// Write a bitmap to a 32-bit program.
///
/// # Safety
/// `mask` has `bits` bits. `to` is checked when it is used.
#[no_mangle]
pub unsafe extern "C" fn compat_put_bitmap(
    to: *mut u32,
    mask: *const usize,
    bits: usize,
) -> c_long {
    let count = compat_longs(bits);

    // SAFETY: Guaranteed by the caller.
    unsafe {
        if !lupos_compat_access_ok(to.cast(), count * 4) {
            return -c_long::from(EFAULT);
        }

        for i in 0..count {
            let word = *mask.add(i / 2) >> (i % 2 * BITS_PER_COMPAT_LONG);
            if !lupos_compat_put(word as u32, to.wrapping_add(i)) {
                return -c_long::from(EFAULT);
            }
        }
    }
    0
}

/// Read a set of signals of a 32-bit program.
///
/// # Safety
/// `set` is valid. `from` is checked when it is used.
#[no_mangle]
pub unsafe extern "C" fn get_compat_sigset(set: *mut sigset_t, from: *const c_void) -> c_int {
    // SAFETY: Guaranteed by the caller. Both sets have the same bytes on little endian.
    if unsafe { lupos_compat_copy_from(set.cast(), from, size_of::<sigset_t>()) } {
        0
    } else {
        -EFAULT
    }
}
