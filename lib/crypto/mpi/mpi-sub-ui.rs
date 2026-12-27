// SPDX-License-Identifier: GPL-2.0-or-later
/* mpi-sub-ui.c - Subtract an unsigned integer from an MPI.
 *
 * Copyright 1991, 1993, 1994, 1996, 1999-2002, 2004, 2012, 2013, 2015
 * Free Software Foundation, Inc.
 *
 * This file was based on the GNU MP Library source file:
 * https://gmplib.org/repo/gmp-6.2/file/510b83519d1c/mpz/aors_ui.h
 *
 * The GNU MP Library is free software; you can redistribute it and/or modify
 * it under the terms of either:
 *
 *   * the GNU Lesser General Public License as published by the Free
 *     Software Foundation; either version 3 of the License, or (at your
 *     option) any later version.
 *
 * or
 *
 *   * the GNU General Public License as published by the Free Software
 *     Foundation; either version 2 of the License, or (at your option) any
 *     later version.
 *
 * or both in parallel, as here.
 *
 * The GNU MP Library is distributed in the hope that it will be useful, but
 * WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY
 * or FITNESS FOR A PARTICULAR PURPOSE.  See the GNU General Public License
 * for more details.
 *
 * You should have received copies of the GNU General Public License and the
 * GNU Lesser General Public License along with the GNU MP Library.  If not,
 * see https://www.gnu.org/licenses/.
 */

use super::inline::{mpihelp_add_1, mpihelp_sub_1};
use super::internal::*;
use super::{mpi_normalize, mpi_resize};
use core::ffi::{c_int, c_uint, c_ulong};

/// W = U - VVAL.
///
/// # Safety
/// Both arguments are valid numbers and may be the same.
#[no_mangle]
pub unsafe extern "C" fn mpi_sub_ui(w: Mpi, u: Mpi, vval: c_ulong) -> c_int {
    // SAFETY: Guaranteed by the caller; W gets room for U and a carry.
    unsafe {
        let usize = (*u).nlimbs;

        if usize == 0 {
            if mpi_resize(w, 1) < 0 {
                return -ENOMEM;
            }
            *(*w).d = vval;
            (*w).nlimbs = (vval != 0) as c_int;
            (*w).sign = (vval != 0) as c_int;
            return 0;
        }

        // If not space for W (and possible carry), increase space.
        if mpi_resize(w, usize as c_uint + 1) != 0 {
            return -ENOMEM;
        }
        // After the resize, because U may be the same as W.
        let (up, wp) = ((*u).d, (*w).d);

        if (*u).sign != 0 {
            let cy = mpihelp_add_1(wp, up, usize, vval);
            *wp.offset(usize as isize) = cy;
            (*w).nlimbs = usize + cy as c_int;
            (*w).sign = 1;
        } else if usize == 1 && *up < vval {
            // The signs are different. Need exact comparison to determine
            // which operand to subtract from which.
            *wp = vval - *up;
            (*w).nlimbs = 1;
            (*w).sign = 1;
        } else {
            mpihelp_sub_1(wp, up, usize, vval);
            // Size can decrease with at most one limb.
            (*w).nlimbs = usize - (*wp.offset(usize as isize - 1) == 0) as c_int;
            (*w).sign = 0;
        }

        mpi_normalize(w);
    }
    0
}
