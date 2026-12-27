// SPDX-License-Identifier: GPL-2.0+
/*
 * This file contains the jiffies based clocksource.
 *
 * Copyright (C) 2004, 2005 IBM, John Stultz (johnstul@us.ibm.com)
 */
use core::ffi::{c_int, c_long, c_void};

use crate::layout::ctl_table;

const HZ: usize = kernel::bindings::CONFIG_HZ as usize;
const NSEC_PER_SEC: u64 = 1_000_000_000;
#[cfg(CONFIG_SYSCTL)]
const MSEC_PER_SEC: usize = 1000;
/// As in tick-internal.h: larger can overflow 32 bits with a small HZ.
const JIFFIES_SHIFT: u32 = if HZ < 34 {
    6
} else if HZ < 67 {
    7
} else {
    8
};
#[cfg(not(CONFIG_SYSCTL))]
const ENOSYS: c_int = 38;

/// The `mult` of the refined jiffies clocksource, for a timer that runs at `cycles_per_second`.
#[no_mangle]
#[link_section = ".init.text"]
pub extern "C" fn lupos_jiffies_refined_mult(cycles_per_second: c_long) -> u32 {
    let hz = HZ as c_long;
    // Calc cycles per tick.
    let cycles_per_tick = cycles_per_second.wrapping_add(hz / 2) / hz;
    // shift_hz stores hz<<8 for extra accuracy.
    let mut shift_hz = (cycles_per_second as u64) << 8;
    shift_hz = shift_hz.wrapping_add((cycles_per_tick / 2) as u64);
    // do_div() takes a 32-bit divisor.
    shift_hz /= u64::from(cycles_per_tick as u32);
    // Calculate nsec_per_tick using shift_hz.
    let mut nsec_per_tick = NSEC_PER_SEC << 8;
    nsec_per_tick += u64::from(shift_hz as u32 / 2);
    nsec_per_tick /= u64::from(shift_hz as u32);

    (nsec_per_tick as u32) << JIFFIES_SHIFT
}

#[cfg(CONFIG_SYSCTL)]
mod conv {
    use super::{c_int, c_void, ctl_table, HZ, MSEC_PER_SEC};

    type UlongOp = unsafe extern "C" fn(usize) -> usize;
    type IntU2k = unsafe extern "C" fn(*const bool, *const usize, *mut c_int) -> c_int;
    type IntK2u = unsafe extern "C" fn(*mut bool, *mut usize, *const c_int) -> c_int;
    type UlongU2k = unsafe extern "C" fn(*const usize, *mut usize) -> c_int;
    type UlongK2u = unsafe extern "C" fn(*mut usize, *const usize) -> c_int;

    #[allow(improper_ctypes)]
    extern "C" {
        fn clock_t_to_jiffies(x: usize) -> usize;
        // It returns clock_t, a long.
        fn jiffies_to_clock_t(x: usize) -> isize;
        fn proc_int_u2k_conv_uop(
            u_ptr: *const usize,
            k_ptr: *mut c_int,
            negp: *const bool,
            u_ptr_op: UlongOp,
        ) -> c_int;
        fn proc_int_k2u_conv_kop(
            u_ptr: *mut usize,
            k_ptr: *const c_int,
            negp: *mut bool,
            k_ptr_op: UlongOp,
        ) -> c_int;
        pub(super) fn proc_dointvec_conv(
            table: *const ctl_table,
            dir: c_int,
            buffer: *mut c_void,
            lenp: *mut usize,
            ppos: *mut i64,
            conv: unsafe extern "C" fn(
                *mut bool,
                *mut usize,
                *mut c_int,
                c_int,
                *const ctl_table,
            ) -> c_int,
        ) -> c_int;
        pub(super) fn proc_doulongvec_conv(
            table: *const ctl_table,
            dir: c_int,
            buffer: *mut c_void,
            lenp: *mut usize,
            ppos: *mut i64,
            conv: unsafe extern "C" fn(
                *mut bool,
                *mut usize,
                *mut usize,
                c_int,
                *const ctl_table,
            ) -> c_int,
        ) -> c_int;
        fn proc_int_conv(
            negp: *mut bool,
            u_ptr: *mut usize,
            k_ptr: *mut c_int,
            dir: c_int,
            tbl: *const ctl_table,
            k_ptr_range_check: bool,
            user_to_kern: IntU2k,
            kern_to_user: IntK2u,
        ) -> c_int;
        fn proc_ulong_u2k_conv_uop(
            u_ptr: *const usize,
            k_ptr: *mut usize,
            u_ptr_op: UlongOp,
        ) -> c_int;
        fn proc_ulong_k2u_conv_kop(
            u_ptr: *mut usize,
            k_ptr: *const usize,
            k_ptr_op: UlongOp,
        ) -> c_int;
        fn proc_ulong_conv(
            u_ptr: *mut usize,
            k_ptr: *mut usize,
            dir: c_int,
            tbl: *const ctl_table,
            k_ptr_range_check: bool,
            user_to_kern: UlongU2k,
            kern_to_user: UlongK2u,
        ) -> c_int;
    }

    extern "C" fn mult_hz(val: usize) -> usize {
        if val >= usize::MAX / HZ {
            return usize::MAX;
        }
        val * HZ
    }

    extern "C" fn div_hz(val: usize) -> usize {
        val / HZ
    }

    extern "C" fn to_clock_t(val: usize) -> usize {
        // SAFETY: Only calculates.
        unsafe { jiffies_to_clock_t(val) as usize }
    }

    // Calc ms <-> jiffies conversions for sysctls in unsigned long arithmetic. Think hard about
    // using the non-sysctl converters (msecs_to_jiffies & jiffies_to_msecs) as the interaction
    // between ulong and uint is not trivial.
    extern "C" fn msecs_to_jiffies(val: usize) -> usize {
        let secs = val / MSEC_PER_SEC;

        if secs >= usize::MAX / HZ {
            return usize::MAX;
        }
        (secs * HZ).wrapping_add(((val % MSEC_PER_SEC) * HZ).div_ceil(MSEC_PER_SEC))
    }

    extern "C" fn jiffies_to_msecs(val: usize) -> usize {
        let secs = val / HZ;

        if secs >= usize::MAX / MSEC_PER_SEC {
            return usize::MAX;
        }
        (secs * MSEC_PER_SEC).wrapping_add((val % HZ) * MSEC_PER_SEC / HZ)
    }

    /// The two callbacks that convert an int with the given functions.
    macro_rules! int_converters {
        ($to_kernel:ident, $to_user:ident, $user_op:path, $kernel_op:path) => {
            unsafe extern "C" fn $to_kernel(
                negp: *const bool,
                u_ptr: *const usize,
                k_ptr: *mut c_int,
            ) -> c_int {
                // SAFETY: proc_int_conv() passes valid pointers.
                unsafe { proc_int_u2k_conv_uop(u_ptr, k_ptr, negp, $user_op) }
            }

            unsafe extern "C" fn $to_user(
                negp: *mut bool,
                u_ptr: *mut usize,
                k_ptr: *const c_int,
            ) -> c_int {
                // SAFETY: proc_int_conv() passes valid pointers.
                unsafe { proc_int_k2u_conv_kop(u_ptr, k_ptr, negp, $kernel_op) }
            }
        };
    }

    int_converters!(hz_to_kernel, hz_to_user, mult_hz, div_hz);
    int_converters!(
        userhz_to_kernel,
        userhz_to_user,
        clock_t_to_jiffies,
        to_clock_t
    );
    int_converters!(ms_to_kernel, ms_to_user, msecs_to_jiffies, jiffies_to_msecs);

    /// The callback for one value of a vector of ints.
    macro_rules! int_conv {
        ($name:ident, $check:literal, $to_kernel:ident, $to_user:ident) => {
            pub(super) unsafe extern "C" fn $name(
                negp: *mut bool,
                u_ptr: *mut usize,
                k_ptr: *mut c_int,
                dir: c_int,
                tbl: *const ctl_table,
            ) -> c_int {
                // SAFETY: proc_dointvec_conv() passes valid pointers.
                unsafe { proc_int_conv(negp, u_ptr, k_ptr, dir, tbl, $check, $to_kernel, $to_user) }
            }
        };
    }

    int_conv!(int_hz, false, hz_to_kernel, hz_to_user);
    int_conv!(int_userhz, false, userhz_to_kernel, userhz_to_user);
    int_conv!(int_ms, false, ms_to_kernel, ms_to_user);
    int_conv!(int_ms_minmax, true, ms_to_kernel, ms_to_user);

    unsafe extern "C" fn ulong_ms_to_kernel(u_ptr: *const usize, k_ptr: *mut usize) -> c_int {
        // SAFETY: proc_ulong_conv() passes valid pointers.
        unsafe { proc_ulong_u2k_conv_uop(u_ptr, k_ptr, msecs_to_jiffies) }
    }

    unsafe extern "C" fn ulong_ms_to_user(u_ptr: *mut usize, k_ptr: *const usize) -> c_int {
        // SAFETY: proc_ulong_conv() passes valid pointers.
        unsafe { proc_ulong_k2u_conv_kop(u_ptr, k_ptr, jiffies_to_msecs) }
    }

    pub(super) unsafe extern "C" fn ulong_ms_minmax(
        _negp: *mut bool,
        u_ptr: *mut usize,
        k_ptr: *mut usize,
        dir: c_int,
        tbl: *const ctl_table,
    ) -> c_int {
        // SAFETY: proc_doulongvec_conv() passes valid pointers.
        unsafe {
            proc_ulong_conv(
                u_ptr,
                k_ptr,
                dir,
                tbl,
                true,
                ulong_ms_to_kernel,
                ulong_ms_to_user,
            )
        }
    }
}

/// A `/proc/sys` handler that reads and writes a vector with a converter.
macro_rules! handler {
    ($(#[$doc:meta])* $name:ident, $vec:ident, $conv:ident) => {
        $(#[$doc])*
        ///
        /// Returns 0 on success.
        ///
        /// # Safety
        ///
        /// Must be called like a `proc_handler`, with a valid table, buffer, length and position.
        #[no_mangle]
        pub unsafe extern "C" fn $name(
            table: *const ctl_table,
            dir: c_int,
            buffer: *mut c_void,
            lenp: *mut usize,
            ppos: *mut i64,
        ) -> c_int {
            #[cfg(CONFIG_SYSCTL)]
            // SAFETY: As the caller promises.
            return unsafe { conv::$vec(table, dir, buffer, lenp, ppos, conv::$conv) };
            #[cfg(not(CONFIG_SYSCTL))]
            {
                let _ = (table, dir, buffer, lenp, ppos);
                -ENOSYS
            }
        }
    };
}

handler!(
    /// Read or write a vector of integers in seconds, kept in jiffies.
    proc_dointvec_jiffies,
    proc_dointvec_conv,
    int_hz
);
handler!(
    /// Read or write a vector of integers in 1/USER_HZ seconds, kept in jiffies.
    proc_dointvec_userhz_jiffies,
    proc_dointvec_conv,
    int_userhz
);
handler!(
    /// Read or write a vector of integers in milliseconds, kept in jiffies.
    proc_dointvec_ms_jiffies,
    proc_dointvec_conv,
    int_ms
);
handler!(
    /// Read or write a vector of integers in milliseconds, kept in jiffies.
    ///
    /// The values must be within the range of `extra1` (min) and `extra2` (max) of the table.
    proc_dointvec_ms_jiffies_minmax,
    proc_dointvec_conv,
    int_ms_minmax
);
handler!(
    /// Read or write a vector of unsigned longs in milliseconds, kept in jiffies.
    ///
    /// The values must be within the range of `extra1` (min) and `extra2` (max) of the table.
    proc_doulongvec_ms_jiffies_minmax,
    proc_doulongvec_conv,
    ulong_ms_minmax
);
