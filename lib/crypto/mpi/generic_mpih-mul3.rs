// SPDX-License-Identifier: GPL-2.0-or-later
/*
 * MPI helper functions
 *
 * Copyright (C) 1994, 1996, 1998, 1999, 2000 Free Software Foundation, Inc.
 *
 * This file is part of GnuPG.
 */

use core::ffi::{c_int, c_ulong};

/// Subtracts the product with one limb and returns the most significant limb.
///
/// # Safety
/// Both areas have `s1_size` limbs; they may be the same area.
#[no_mangle]
pub unsafe extern "C" fn mpihelp_submul_1(
    res_ptr: *mut c_ulong,
    s1_ptr: *const c_ulong,
    s1_size: c_int,
    s2_limb: c_ulong,
) -> c_ulong {
    let mut cy_limb = 0;

    for j in 0..s1_size as usize {
        // SAFETY: j < s1_size.
        unsafe {
            let product = u128::from(*s1_ptr.add(j)) * u128::from(s2_limb);
            let prod_high = (product >> c_ulong::BITS) as c_ulong;
            let (prod_low, carry) = (product as c_ulong).overflowing_add(cy_limb);
            cy_limb = prod_high.wrapping_add(carry.into());

            let (rest, carry) = (*res_ptr.add(j)).overflowing_sub(prod_low);
            cy_limb = cy_limb.wrapping_add(carry.into());
            *res_ptr.add(j) = rest;
        }
    }

    cy_limb
}
