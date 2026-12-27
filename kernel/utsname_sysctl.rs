// SPDX-License-Identifier: GPL-2.0-only
/*
 *  Copyright (C) 2007
 *
 *  Author: Eric Biederman <ebiederm@xmision.com>
 */
use core::ffi::{c_int, c_void};

use crate::layout::{ctl_table, rw_semaphore, uts_namespace};

/// `__NEW_UTS_LEN + 1`, the size of each name.
const LENGTH: usize = 65;

#[allow(improper_ctypes)]
extern "C" {
    static mut init_uts_ns: uts_namespace;
    static mut uts_sem: rw_semaphore;

    fn down_read(sem: *mut rw_semaphore);
    fn up_read(sem: *mut rw_semaphore);
    fn down_write(sem: *mut rw_semaphore);
    fn up_write(sem: *mut rw_semaphore);
    fn proc_dostring(
        table: *const ctl_table,
        write: c_int,
        buffer: *mut c_void,
        lenp: *mut usize,
        ppos: *mut i64,
    ) -> c_int;
    fn add_device_randomness(buf: *const c_void, len: usize);

    // In utsname_sysctl_helpers.c.
    fn lupos_uts_current() -> *mut uts_namespace;
    fn lupos_uts_poll_notify(table: *const ctl_table);
}

/// The name of the current namespace that an entry stands for. The table has the names of
/// the first namespace.
///
/// # Safety
/// `table` is an entry of the table.
unsafe fn get_uts(table: *const ctl_table) -> *mut [u8; LENGTH] {
    // SAFETY: Guaranteed by the caller; the namespace of the current task stays.
    unsafe {
        let offset = (*table).data as usize - &raw const init_uts_ns as usize;
        lupos_uts_current().wrapping_byte_add(offset).cast()
    }
}

/// Special case of dostring for the UTS structure. This has locks
/// to observe. Should this be in kernel/sys.c ????
///
/// # Safety
/// The handler of the entries of the table.
#[no_mangle]
pub unsafe extern "C" fn lupos_uts_string(
    table: *const ctl_table,
    write: c_int,
    buffer: *mut c_void,
    lenp: *mut usize,
    ppos: *mut i64,
) -> c_int {
    // SAFETY: Guaranteed by the caller; the names are used with the lock held.
    unsafe {
        // Buffer the value in name so that proc_dostring() can be called
        // without holding any locks.
        // We also need to read the original value in the write==1 case to
        // support partial writes.
        down_read(&raw mut uts_sem);
        let mut name = *get_uts(table);
        up_read(&raw mut uts_sem);

        let mut copy = table.read();
        copy.data = (&raw mut name).cast();
        let ret = proc_dostring(&copy, write, buffer, lenp, ppos);

        if write != 0 {
            // Write back the new value.
            // Note that, since we dropped uts_sem, the result can
            // theoretically be incorrect if there are two parallel writes
            // at non-zero offsets to the same sysctl.
            add_device_randomness((&raw const name).cast(), LENGTH);
            down_write(&raw mut uts_sem);
            *get_uts(table) = name;
            up_write(&raw mut uts_sem);
            lupos_uts_poll_notify(table);
        }
        ret
    }
}
