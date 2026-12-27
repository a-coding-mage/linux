// SPDX-License-Identifier: GPL-2.0+
/*
 * Support for dynamic clock devices
 *
 * Copyright (C) 2010 OMICRON electronics GmbH
 */
use core::ffi::{c_int, c_long, c_void};
use core::mem::offset_of;
use core::ptr::null_mut;

use crate::layout::{
    __kernel_timex, device, file, inode, poll_table_struct, posix_clock, posix_clock_context,
    rw_semaphore, timespec64,
};

const ENODEV: c_int = 19;
const ENOMEM: c_int = 12;
const EACCES: c_int = 13;
const EINVAL: c_int = 22;
const ENOTTY: c_int = 25;
const EOPNOTSUPP: c_int = 95;
const EPOLLERR: u32 = 8;
const FMODE_WRITE: u32 = 2;

#[allow(improper_ctypes)]
extern "C" {
    fn down_read(sem: *mut rw_semaphore);
    fn up_read(sem: *mut rw_semaphore);
    fn down_write(sem: *mut rw_semaphore);
    fn up_write(sem: *mut rw_semaphore);
    fn get_device(dev: *mut device) -> *mut device;
    fn put_device(dev: *mut device);
    fn kfree(object: *const c_void);
    fn fget(fd: u32) -> *mut file;
    fn fput(file: *mut file);

    // In posix-clock_helpers.c.
    fn lupos_posix_clock_alloc() -> *mut posix_clock_context;
    fn lupos_posix_clock_add(clk: *mut posix_clock, dev: *mut device) -> c_int;
    fn lupos_posix_clock_del(clk: *mut posix_clock);
    fn lupos_posix_clock_is_clock(fp: *mut file) -> bool;
    fn lupos_posix_clock_valid_time(ts: *const timespec64) -> bool;
}

/// Lock the clock for reading. Returns NULL if the posix_clock instance attached to
/// `context` is old and stale.
///
/// # Safety
/// `context` is that of an open file.
unsafe fn get_posix_clock(context: *mut posix_clock_context) -> *mut posix_clock {
    // SAFETY: Guaranteed by the caller; the file has a reference to the clock.
    unsafe {
        let clk = (*context).clk;

        down_read(&raw mut (*clk).rwsem);
        if !(*clk).zombie {
            return clk;
        }
        up_read(&raw mut (*clk).rwsem);
    }
    null_mut()
}

/// # Safety
/// Follows a successful `get_posix_clock()`.
unsafe fn put_posix_clock(clk: *mut posix_clock) {
    // SAFETY: Guaranteed by the caller.
    unsafe { up_read(&raw mut (*clk).rwsem) }
}

/// # Safety
/// A file operation, only called for files that `lupos_posix_clock_open()` opened.
#[no_mangle]
pub unsafe extern "C" fn lupos_posix_clock_read(
    fp: *mut file,
    buf: *mut u8,
    count: usize,
) -> isize {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let context: *mut posix_clock_context = (*fp).private_data.cast();
        let clk = get_posix_clock(context);
        if clk.is_null() {
            return -ENODEV as isize;
        }

        // An int in C, too.
        let err = match (*clk).ops.read {
            Some(read) => read(context, (*fp).f_flags, buf, count) as c_int,
            None => -EINVAL,
        };
        put_posix_clock(clk);
        err as isize
    }
}

/// # Safety
/// As for `lupos_posix_clock_read()`.
#[no_mangle]
pub unsafe extern "C" fn lupos_posix_clock_poll(
    fp: *mut file,
    wait: *mut poll_table_struct,
) -> u32 {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let context: *mut posix_clock_context = (*fp).private_data.cast();
        let clk = get_posix_clock(context);
        if clk.is_null() {
            return EPOLLERR;
        }

        let result = match (*clk).ops.poll {
            Some(poll) => poll(context, fp, wait),
            None => 0,
        };
        put_posix_clock(clk);
        result
    }
}

/// # Safety
/// As for `lupos_posix_clock_read()`.
#[no_mangle]
pub unsafe extern "C" fn lupos_posix_clock_ioctl(fp: *mut file, cmd: u32, arg: usize) -> c_long {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let context: *mut posix_clock_context = (*fp).private_data.cast();
        let clk = get_posix_clock(context);
        if clk.is_null() {
            return -ENODEV as c_long;
        }

        // An int in C, too.
        let err = match (*clk).ops.ioctl {
            Some(ioctl) => ioctl(context, cmd, arg) as c_int,
            None => -ENOTTY,
        };
        put_posix_clock(clk);
        err as c_long
    }
}

/// # Safety
/// A file operation of the character device in a `posix_clock`.
#[no_mangle]
pub unsafe extern "C" fn lupos_posix_clock_open(inode: *mut inode, fp: *mut file) -> c_int {
    // SAFETY: Guaranteed by the caller; the open device keeps the clock.
    unsafe {
        let clk: *mut posix_clock = (*inode)
            .__bindgen_anon_5
            .i_cdev
            .wrapping_byte_sub(offset_of!(posix_clock, cdev))
            .cast();

        down_read(&raw mut (*clk).rwsem);
        let err = open_locked(clk, fp);
        up_read(&raw mut (*clk).rwsem);
        err
    }
}

/// # Safety
/// `clk` is valid and locked, and `fp` is being opened.
unsafe fn open_locked(clk: *mut posix_clock, fp: *mut file) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if (*clk).zombie {
            return -ENODEV;
        }
        let context = lupos_posix_clock_alloc();
        if context.is_null() {
            return -ENOMEM;
        }
        (*context).clk = clk;
        (*context).fp = fp;
        if let Some(open) = (*clk).ops.open {
            let err = open(context, (*fp).f_mode);
            if err != 0 {
                kfree(context.cast());
                return err;
            }
        }

        (*fp).private_data = context.cast();
        get_device((*clk).dev);
    }
    0
}

/// # Safety
/// As for `lupos_posix_clock_read()`; the last use of the file.
#[no_mangle]
pub unsafe extern "C" fn lupos_posix_clock_release(fp: *mut file) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let context: *mut posix_clock_context = (*fp).private_data.cast();
        if context.is_null() {
            return -ENODEV;
        }
        let clk = (*context).clk;

        let err = match (*clk).ops.release {
            Some(release) => release(context),
            None => 0,
        };

        put_device((*clk).dev);

        kfree(context.cast());
        (*fp).private_data = null_mut();
        err
    }
}

/// Register a new clock with its device.
///
/// # Safety
/// `clk` has its operations and is not in use. `dev` is initialized, and stays valid
/// until `posix_clock_unregister()`.
#[no_mangle]
pub unsafe extern "C" fn posix_clock_register(clk: *mut posix_clock, dev: *mut device) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let err = lupos_posix_clock_add(clk, dev);
        if err != 0 {
            return err;
        }
        (*clk).cdev.owner = (*clk).ops.owner;
        (*clk).dev = dev;
    }
    0
}

/// Unregister a clock. Files that are still open get errors.
///
/// # Safety
/// `clk` was registered, and the caller can sleep.
#[no_mangle]
pub unsafe extern "C" fn posix_clock_unregister(clk: *mut posix_clock) {
    // SAFETY: Guaranteed by the caller; the reference to the device is dropped last.
    unsafe {
        lupos_posix_clock_del(clk);

        down_write(&raw mut (*clk).rwsem);
        (*clk).zombie = true;
        up_write(&raw mut (*clk).rwsem);

        put_device((*clk).dev);
    }
}

/// `clockid_to_fd()`.
fn clockid_to_fd(id: c_int) -> u32 {
    !(id >> 3) as u32
}

/// Call `f` with the file and the clock that `id` stands for.
///
/// # Safety
/// Called from a system call.
unsafe fn with_clock(id: c_int, f: impl FnOnce(*mut file, *mut posix_clock) -> c_int) -> c_int {
    // SAFETY: Guaranteed by the caller; the reference to the file keeps the clock.
    unsafe {
        let fp = fget(clockid_to_fd(id));
        if fp.is_null() {
            return -EINVAL;
        }

        let mut err = -EINVAL;
        if lupos_posix_clock_is_clock(fp) && !(*fp).private_data.is_null() {
            let clk = get_posix_clock((*fp).private_data.cast());
            if clk.is_null() {
                err = -ENODEV;
            } else {
                err = f(fp, clk);
                put_posix_clock(clk);
            }
        }
        fput(fp);
        err
    }
}

/// clock_adjtime() of a dynamic clock.
///
/// # Safety
/// Called from the system call, with a valid `tx`.
#[no_mangle]
pub unsafe extern "C" fn lupos_pc_clock_adjtime(id: c_int, tx: *mut __kernel_timex) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        with_clock(id, |fp, clk| {
            if (*tx).modes != 0 && (*fp).f_mode & FMODE_WRITE == 0 {
                return -EACCES;
            }
            match (*clk).ops.clock_adjtime {
                Some(adjtime) => adjtime(clk, tx),
                None => -EOPNOTSUPP,
            }
        })
    }
}

/// clock_gettime() of a dynamic clock.
///
/// # Safety
/// Called from the system call, with a valid `ts`.
#[no_mangle]
pub unsafe extern "C" fn lupos_pc_clock_gettime(id: c_int, ts: *mut timespec64) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        with_clock(id, |_, clk| match (*clk).ops.clock_gettime {
            Some(gettime) => gettime(clk, ts),
            None => -EOPNOTSUPP,
        })
    }
}

/// clock_getres() of a dynamic clock.
///
/// # Safety
/// Called from the system call, with a valid `ts`.
#[no_mangle]
pub unsafe extern "C" fn lupos_pc_clock_getres(id: c_int, ts: *mut timespec64) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        with_clock(id, |_, clk| match (*clk).ops.clock_getres {
            Some(getres) => getres(clk, ts),
            None => -EOPNOTSUPP,
        })
    }
}

/// clock_settime() of a dynamic clock.
///
/// # Safety
/// Called from the system call, with a valid `ts`.
#[no_mangle]
pub unsafe extern "C" fn lupos_pc_clock_settime(id: c_int, ts: *const timespec64) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if !lupos_posix_clock_valid_time(ts) {
            return -EINVAL;
        }
        with_clock(id, |fp, clk| {
            if (*fp).f_mode & FMODE_WRITE == 0 {
                return -EACCES;
            }
            match (*clk).ops.clock_settime {
                Some(settime) => settime(clk, ts),
                None => -EOPNOTSUPP,
            }
        })
    }
}
