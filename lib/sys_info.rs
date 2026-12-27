// SPDX-License-Identifier: GPL-2.0-only

use core::ffi::{c_char, c_int, c_ulong, c_void, CStr};
use core::sync::atomic::{AtomicU64, Ordering::Relaxed};

const ENOMEM: c_int = 12;

extern "C" {
    fn strsep(s: *mut *mut c_char, delimiters: *const c_char) -> *mut c_char;

    // The reports, in sys_info_helpers.c.
    fn lupos_sys_info_tasks();
    fn lupos_sys_info_mem();
    fn lupos_sys_info_timers();
    fn lupos_sys_info_locks();
    fn lupos_sys_info_ftrace();
    fn lupos_sys_info_all_bt();
    fn lupos_sys_info_blocked_tasks();
}

/// The name of each SYS_INFO_* bit and its report. SYS_INFO_PANIC_CONSOLE_REPLAY is
/// only for panic().
static REPORTS: [(&CStr, Option<unsafe extern "C" fn()>); 8] = [
    (c"tasks", Some(lupos_sys_info_tasks)),
    (c"mem", Some(lupos_sys_info_mem)),
    (c"timers", Some(lupos_sys_info_timers)),
    (c"locks", Some(lupos_sys_info_locks)),
    (c"ftrace", Some(lupos_sys_info_ftrace)),
    (c"", None),
    (c"all_bt", Some(lupos_sys_info_all_bt)),
    (c"blocked_tasks", Some(lupos_sys_info_blocked_tasks)),
];

/// Default kernel sys_info mask.
/// If a kernel module calls sys_info() with "parameter == 0", then
/// this mask will be used.
#[no_mangle]
pub static lupos_kernel_si_mask: AtomicU64 = AtomicU64::new(0);

/// Expecting string like "xxx_sys_info=tasks,mem,timers,locks,ftrace,..."
///
/// # Safety
/// `str` is null or a string that may be changed.
#[no_mangle]
pub unsafe extern "C" fn sys_info_parse_param(mut str: *mut c_char) -> c_ulong {
    let mut si_bits = 0;

    loop {
        // SAFETY: Guaranteed by the caller; the name ends at the comma.
        let name = unsafe {
            let name = strsep(&mut str, c",".as_ptr());
            if name.is_null() || *name == 0 {
                return si_bits;
            }
            CStr::from_ptr(name)
        };
        if let Some(i) = REPORTS.iter().position(|report| report.0 == name) {
            si_bits |= 1 << i;
        }
    }
}

#[cfg(CONFIG_SYSCTL)]
pub use sysctl::*;

#[cfg(CONFIG_SYSCTL)]
mod sysctl {
    use super::*;

    /// `struct ctl_table`.
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct Table {
        procname: *const c_char,
        data: *mut c_void,
        maxlen: c_int,
        mode: u16,
        proc_handler: *const c_void,
        poll: *mut c_void,
        extra1: *mut c_void,
        extra2: *mut c_void,
    }

    extern "C" {
        fn kfree(p: *const c_void);
        fn proc_dostring(
            table: *const Table,
            write: c_int,
            buffer: *mut c_void,
            lenp: *mut usize,
            ppos: *mut i64,
        ) -> c_int;
        fn lupos_sys_info_alloc(size: usize) -> *mut c_void;
    }

    /// Room for all names, each with a comma or the final zero.
    const MAXLEN: usize = {
        let mut len = 0;
        let mut i = 0;

        while i < REPORTS_LEN.len() {
            len += REPORTS_LEN[i] + 1;
            i += 1;
        }
        len
    };
    /// The lengths of the names in `REPORTS`.
    const REPORTS_LEN: [usize; 8] = [5, 3, 6, 5, 6, 0, 6, 13];

    /// Write the names of the bits in `si_bits`.
    fn format(si_bits: c_ulong, names: &mut [u8]) {
        let mut len = 0;

        for (i, (name, _)) in REPORTS.iter().enumerate() {
            let name = name.to_bytes();

            if si_bits & 1 << i == 0 || name.is_empty() {
                continue;
            }
            if len != 0 {
                names[len] = b',';
                len += 1;
            }
            names[len..len + name.len()].copy_from_slice(name);
            len += name.len();
        }
    }

    /// # Safety
    /// `ro_table->data` is an `unsigned long`, and the other arguments are those of
    /// a sysctl handler.
    #[no_mangle]
    pub unsafe extern "C" fn sysctl_sys_info_handler(
        ro_table: *const Table,
        write: c_int,
        buffer: *mut c_void,
        lenp: *mut usize,
        ppos: *mut i64,
    ) -> c_int {
        // SAFETY: Guaranteed by the caller. The new buffer is zeroed and has `MAXLEN`
        // bytes, and proc_dostring() ends the string in it. The access to the global
        // value is not synchronized.
        unsafe {
            let names = lupos_sys_info_alloc(MAXLEN);
            if names.is_null() {
                return -ENOMEM;
            }

            let table = Table {
                data: names,
                maxlen: MAXLEN as c_int,
                ..*ro_table
            };
            let si_bits_global = &*(*ro_table).data.cast::<AtomicU64>();

            let ret;
            if write != 0 {
                ret = proc_dostring(&table, 1, buffer, lenp, ppos);
                if ret == 0 {
                    let si_bits = sys_info_parse_param(names.cast());
                    si_bits_global.store(si_bits as u64, Relaxed);
                }
            } else {
                let si_bits = si_bits_global.load(Relaxed) as c_ulong;
                format(
                    si_bits,
                    core::slice::from_raw_parts_mut(names.cast(), MAXLEN),
                );
                ret = proc_dostring(&table, 0, buffer, lenp, ppos);
            }

            kfree(names);
            ret
        }
    }
}

/// Print the reports in `si_mask`, or in the default mask if that is 0.
#[no_mangle]
pub extern "C" fn sys_info(mut si_mask: c_ulong) {
    if si_mask == 0 {
        si_mask = lupos_kernel_si_mask.load(Relaxed) as c_ulong;
    }

    for (i, (_, report)) in REPORTS.iter().enumerate() {
        if let Some(report) = report.filter(|_| si_mask & 1 << i != 0) {
            // SAFETY: The reports have no conditions.
            unsafe { report() };
        }
    }
}
