// SPDX-License-Identifier: GPL-2.0-or-later
/*
 * MPI helper functions
 *
 * Copyright (C) 1994, 1996, 1998, 1999, 2000 Free Software Foundation, Inc.
 *
 * This file is part of GnuPG.
 */

use core::ffi::{c_int, c_ulong};

/// Subtracts the second number from the first and returns the carry.
///
/// # Safety
/// The areas have `size` limbs. The result may be the same area as an operand.
#[no_mangle]
pub unsafe extern "C" fn mpihelp_sub_n(
    res_ptr: *mut c_ulong,
    s1_ptr: *const c_ulong,
    s2_ptr: *const c_ulong,
    size: c_int,
) -> c_ulong {
    let mut cy = 0;

    for j in 0..size as usize {
        // SAFETY: j < size.
        unsafe {
            let x = *s1_ptr.add(j);
            /* add previous carry to one operand */
            let (y, c1) = (*s2_ptr.add(j)).overflowing_add(cy);
            let (y, c2) = x.overflowing_sub(y);
            cy = c_ulong::from(c1) + c_ulong::from(c2);
            *res_ptr.add(j) = y;
        }
    }

    cy
}
