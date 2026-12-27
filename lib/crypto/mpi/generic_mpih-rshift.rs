// SPDX-License-Identifier: GPL-2.0-or-later
/*
 * MPI helper functions
 *
 * Copyright (C) 1994, 1996, 1998, 1999, 2000 Free Software Foundation, Inc.
 *
 * This file is part of GnuPG.
 */

use core::ffi::{c_int, c_uint, c_ulong};

/// Shift U (pointed to by UP and USIZE limbs long) CNT bits to the right
/// and store the USIZE least significant limbs of the result at WP.
/// The bits shifted out to the right are returned.
///
/// Argument constraints:
/// 1. 0 < CNT < BITS_PER_MP_LIMB
/// 2. If the result is to be written over the input, WP must be <= UP.
///
/// # Safety
/// Both areas have `usize_` limbs, at least 1, within the constraints above.
#[no_mangle]
pub unsafe extern "C" fn mpihelp_rshift(
    wp: *mut c_ulong,
    up: *const c_ulong,
    usize_: c_int,
    cnt: c_uint,
) -> c_ulong {
    let sh_2 = c_ulong::BITS.wrapping_sub(cnt);

    // SAFETY: every index is below usize_. Going up keeps an overlapping
    // result from overwriting limbs that are still to be read.
    unsafe {
        let mut low_limb = *up;
        let retval = low_limb.wrapping_shl(sh_2);
        let mut i = 1;
        while i < usize_ as usize {
            let high_limb = *up.add(i);
            *wp.add(i - 1) = low_limb.wrapping_shr(cnt) | high_limb.wrapping_shl(sh_2);
            low_limb = high_limb;
            i += 1;
        }
        *wp.add(i - 1) = low_limb.wrapping_shr(cnt);

        retval
    }
}
