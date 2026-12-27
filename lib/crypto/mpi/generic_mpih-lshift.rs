// SPDX-License-Identifier: GPL-2.0-or-later
/*
 * MPI helper functions
 *
 * Copyright (C) 1994, 1996, 1998, 1999, 2000 Free Software Foundation, Inc.
 *
 * This file is part of GnuPG.
 */

use core::ffi::{c_int, c_uint, c_ulong};

/// Shift U (pointed to by UP and USIZE digits long) CNT bits to the left
/// and store the USIZE least significant digits of the result at WP.
/// Return the bits shifted out from the most significant digit.
///
/// Argument constraints:
/// 1. 0 < CNT < BITS_PER_MP_LIMB
/// 2. If the result is to be written over the input, WP must be >= UP.
///
/// # Safety
/// Both areas have `usize_` limbs, at least 1, within the constraints above.
#[no_mangle]
pub unsafe extern "C" fn mpihelp_lshift(
    wp: *mut c_ulong,
    up: *const c_ulong,
    usize_: c_int,
    cnt: c_uint,
) -> c_ulong {
    let sh_2 = c_ulong::BITS.wrapping_sub(cnt);

    // SAFETY: every index is below usize_. Going down keeps an overlapping
    // result from overwriting limbs that are still to be read.
    unsafe {
        let mut i = usize_ as usize - 1;
        let mut high_limb = *up.add(i);
        let retval = high_limb.wrapping_shr(sh_2);
        while i > 0 {
            let low_limb = *up.add(i - 1);
            *wp.add(i) = high_limb.wrapping_shl(cnt) | low_limb.wrapping_shr(sh_2);
            high_limb = low_limb;
            i -= 1;
        }
        *wp = high_limb.wrapping_shl(cnt);

        retval
    }
}
