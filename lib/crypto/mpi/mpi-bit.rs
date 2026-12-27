// SPDX-License-Identifier: GPL-2.0-or-later
/* mpi-bit.c  -  MPI bit level functions
 * Copyright (C) 1998, 1999 Free Software Foundation, Inc.
 *
 * This file is part of GnuPG.
 *
 * GnuPG is free software; you can redistribute it and/or modify
 * it under the terms of the GNU General Public License as published by
 * the Free Software Foundation; either version 2 of the License, or
 * (at your option) any later version.
 *
 * GnuPG is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU General Public License for more details.
 *
 * You should have received a copy of the GNU General Public License
 * along with this program; if not, write to the Free Software
 * Foundation, Inc., 59 Temple Place - Suite 330, Boston, MA 02111-1307, USA
 */

use super::internal::*;
use super::{mpi_resize, mpihelp_rshift};
use core::ffi::{c_int, c_uint};

/// Remove the most significant limbs which are 0.
///
/// # Safety
/// `a` is a valid number.
#[no_mangle]
pub unsafe extern "C" fn mpi_normalize(a: Mpi) {
    // SAFETY: Guaranteed by the caller.
    unsafe { (*a).nlimbs = mpn_normalize((*a).d, (*a).nlimbs) };
}

/// Return the number of bits in A.
///
/// # Safety
/// `a` is a valid number.
#[no_mangle]
pub unsafe extern "C" fn mpi_get_nbits(a: Mpi) -> c_uint {
    // SAFETY: Guaranteed by the caller; the top limb exists if there are any.
    unsafe {
        mpi_normalize(a);

        let n = (*a).nlimbs;
        if n == 0 {
            return 0;
        }
        let alimb = *(*a).d.offset(n as isize - 1);
        (n as c_uint).wrapping_mul(BITS_PER_LIMB) - alimb.leading_zeros()
    }
}

/// Test whether bit N is set.
///
/// # Safety
/// `a` is a valid number.
#[no_mangle]
pub unsafe extern "C" fn mpi_test_bit(a: Mpi, n: c_uint) -> c_int {
    let limbno = n / BITS_PER_LIMB;
    let bitno = n % BITS_PER_LIMB;

    // SAFETY: `a` is valid and limbno < nlimbs when the limb is read.
    unsafe {
        if limbno >= (*a).nlimbs as c_uint {
            return 0; // Too far left: this is a 0.
        }
        ((*(*a).d.add(limbno as usize) >> bitno) & 1) as c_int
    }
}

/// Set bit N of A.
///
/// # Safety
/// `a` is a valid number.
#[no_mangle]
pub unsafe extern "C" fn mpi_set_bit(a: Mpi, n: c_uint) -> c_int {
    let limbno = n / BITS_PER_LIMB;
    let bitno = n % BITS_PER_LIMB;

    // SAFETY: `a` is valid and gets room for limb limbno.
    unsafe {
        if limbno >= (*a).nlimbs as c_uint {
            for i in (*a).nlimbs..(*a).alloced {
                *(*a).d.offset(i as isize) = 0;
            }
            let err = mpi_resize(a, limbno + 1);
            if err != 0 {
                return err;
            }
            (*a).nlimbs = limbno as c_int + 1;
        }
        *(*a).d.add(limbno as usize) |= 1 << bitno;
    }
    0
}

/// Drop the lowest `nlimbs` limbs, fewer than X has.
///
/// # Safety
/// `x` is a valid number and 0 < nlimbs < x->nlimbs.
unsafe fn drop_limbs(x: Mpi, nlimbs: c_uint) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let n = (*x).nlimbs - nlimbs as c_int;
        mpn_copy((*x).d, (*x).d.add(nlimbs as usize), n);
        *(*x).d.offset(n as isize) = 0;
        (*x).nlimbs = n;
    }
}

/// Shift A by N bits to the right.
///
/// # Safety
/// Both arguments are valid numbers and may be the same.
#[no_mangle]
pub unsafe extern "C" fn mpi_rshift(x: Mpi, a: Mpi, n: c_uint) -> c_int {
    let nlimbs = n / BITS_PER_LIMB;
    let nbits = n % BITS_PER_LIMB;

    // SAFETY: Both are valid and X gets room for all limbs of A.
    unsafe {
        if x != a {
            let xsize = (*a).nlimbs;
            (*x).sign = (*a).sign;
            let err = resize_if_needed(x, xsize as c_uint);
            if err != 0 {
                return err;
            }
            (*x).nlimbs = xsize;
            mpn_copy((*x).d, (*a).d, xsize);
        }

        if nlimbs != 0 || x == a {
            if nlimbs >= (*x).nlimbs as c_uint {
                (*x).nlimbs = 0;
                return 0;
            }
            if nlimbs != 0 {
                drop_limbs(x, nlimbs);
            }
        }
        // The rshift helper is not specified for 0 bits.
        if (*x).nlimbs != 0 && nbits != 0 {
            mpihelp_rshift((*x).d, (*x).d, (*x).nlimbs, nbits);
        }
        (*x).nlimbs = mpn_normalize((*x).d, (*x).nlimbs);
    }
    0
}
