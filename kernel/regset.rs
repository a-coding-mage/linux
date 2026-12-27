// SPDX-License-Identifier: GPL-2.0-only
//! Access to the register sets of a thread.

use core::ffi::{c_char, c_int, c_uint, c_void};
use core::ptr::null_mut;

const ENOMEM: c_int = 12;
const EFAULT: c_int = 14;
const EOPNOTSUPP: c_int = 95;

/// `struct task_struct`, only for the callbacks.
#[repr(C)]
pub struct Task {
    _opaque: [u8; 0],
}

/// `struct membuf`.
#[repr(C)]
struct Membuf {
    p: *mut c_void,
    left: usize,
}

type Get = Option<unsafe extern "C" fn(*mut Task, *const Regset, Membuf) -> c_int>;

/// `struct user_regset`. The callbacks that this file does not use have no type.
#[repr(C)]
pub struct Regset {
    regset_get: Get,
    set: *const c_void,
    active: *const c_void,
    writeback: *const c_void,
    n: c_uint,
    size: c_uint,
    align: c_uint,
    bias: c_uint,
    core_note_type: c_uint,
    core_note_name: *const c_char,
}

/// The first fields of `struct user_regset_view`.
#[repr(C)]
pub struct View {
    name: *const c_char,
    regsets: *const Regset,
}

extern "C" {
    fn kvfree(p: *const c_void);

    // kvzalloc() and copy_to_user(), in regset_helpers.c.
    fn lupos_regset_alloc(size: usize) -> *mut c_void;
    fn lupos_regset_copy_to_user(to: *mut c_void, from: *const c_void, n: usize) -> usize;
}

/// Read the registers into `*data`, or into a new buffer if that is null.
///
/// # Safety
/// `target` and `regset` are valid and the buffer in `data` has `size` bytes.
unsafe fn get(target: *mut Task, regset: &Regset, size: c_uint, data: &mut *mut c_void) -> c_int {
    let Some(regset_get) = regset.regset_get else {
        return -EOPNOTSUPP;
    };
    let size = size.min(regset.n.wrapping_mul(regset.size));
    let mut p = *data;
    let mut to_free = null_mut();

    // SAFETY: Guaranteed by the caller; a new buffer has `size` bytes too.
    unsafe {
        if p.is_null() {
            p = lupos_regset_alloc(size as usize);
            to_free = p;
            if p.is_null() {
                return -ENOMEM;
            }
        }
        let left = size as usize;
        let res = regset_get(target, regset, Membuf { p, left });
        if res < 0 {
            kvfree(to_free);
            return res;
        }
        *data = p;
        size.wrapping_sub(res as c_uint) as c_int
    }
}

/// # Safety
/// `target` and `regset` are valid and `data` has `size` bytes.
#[no_mangle]
pub unsafe extern "C" fn regset_get(
    target: *mut Task,
    regset: *const Regset,
    size: c_uint,
    mut data: *mut c_void,
) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe { get(target, &*regset, size, &mut data) }
}

/// # Safety
/// `target` and `regset` are valid and `data` is valid for writes. The caller frees
/// the buffer.
#[no_mangle]
pub unsafe extern "C" fn regset_get_alloc(
    target: *mut Task,
    regset: *const Regset,
    size: c_uint,
    data: *mut *mut c_void,
) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        *data = null_mut();
        get(target, &*regset, size, &mut *data)
    }
}

/// Fetch a thread's user_regset data into user memory. `view` describes the user
/// thread's machine state, and `setno` is the index in `view->regsets`. `data` is
/// the user-mode pointer to copy into.
///
/// # Safety
/// `target` and `view` are valid and the view has the regset `setno`.
#[no_mangle]
pub unsafe extern "C" fn copy_regset_to_user(
    target: *mut Task,
    view: *const View,
    setno: c_uint,
    _offset: c_uint,
    size: c_uint,
    data: *mut c_void,
) -> c_int {
    let mut buf = null_mut();

    // SAFETY: Guaranteed by the caller. The buffer has the bytes that were read.
    unsafe {
        let regset = (*view).regsets.add(setno as usize);
        let mut ret = regset_get_alloc(target, regset, size, &mut buf);

        if ret > 0 {
            ret = if lupos_regset_copy_to_user(data, buf, ret as usize) != 0 {
                -EFAULT
            } else {
                0
            };
        }
        kvfree(buf);
        ret
    }
}
