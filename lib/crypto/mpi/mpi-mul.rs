// SPDX-License-Identifier: GPL-2.0-or-later
/* mpi-mul.c  -  MPI functions
 * Copyright (C) 1994, 1996, 1998, 2001, 2002,
 *               2003 Free Software Foundation, Inc.
 *
 * This file is part of Libgcrypt.
 *
 * Note: This code is heavily based on the GNU MP Library.
 *	 Actually it's the same code with only minor changes in the
 *	 way the data is stored; this is to support the abstraction
 *	 of an optional secure memory allocation which may be used
 *	 to avoid revealing of sensitive data due to paging etc.
 */

use super::internal::*;
use super::{
    mpi_alloc_limb_space, mpi_assign_limb_space, mpi_free_limb_space, mpi_resize, mpi_tdiv_r,
    mpihelp_mul,
};
use core::ffi::{c_int, c_uint};
use core::ptr::null_mut;

/// W = U * V.
///
/// # Safety
/// All arguments are valid numbers and may be the same.
#[no_mangle]
pub unsafe extern "C" fn mpi_mul(w: Mpi, u: Mpi, v: Mpi) -> c_int {
    // SAFETY: Guaranteed by the caller; the product has USIZE + VSIZE limbs.
    unsafe {
        // Swap U and V if V is longer.
        let (u, v) = if (*u).nlimbs < (*v).nlimbs {
            (v, u)
        } else {
            (u, v)
        };
        let (usize, mut up) = ((*u).nlimbs, (*u).d);
        let (vsize, mut vp) = ((*v).nlimbs, (*v).d);
        let sign_product = (*u).sign ^ (*v).sign;
        let mut wp = (*w).d;
        let mut assign_wp = false;
        let mut tmp_limb = null_mut();

        // Ensure W has space enough to store the result.
        let mut wsize = usize + vsize;
        if (*w).alloced < wsize {
            if wp == up || wp == vp {
                wp = mpi_alloc_limb_space(wsize as c_uint);
                if wp.is_null() {
                    return -ENOMEM;
                }
                assign_wp = true;
            } else {
                let err = mpi_resize(w, wsize as c_uint);
                if err != 0 {
                    return err;
                }
                wp = (*w).d;
            }
        } else if wp == up {
            // W and U are identical. Allocate temporary space for U.
            tmp_limb = mpi_alloc_limb_space(usize as c_uint);
            if tmp_limb.is_null() {
                return -ENOMEM;
            }
            // Is V identical too? Keep it identical with U.
            if wp == vp {
                vp = tmp_limb;
            }
            up = tmp_limb;
            mpn_copy(up, wp, usize);
        } else if wp == vp {
            // W and V are identical. Allocate temporary space for V.
            tmp_limb = mpi_alloc_limb_space(vsize as c_uint);
            if tmp_limb.is_null() {
                return -ENOMEM;
            }
            vp = tmp_limb;
            mpn_copy(vp, wp, vsize);
        }

        if vsize == 0 {
            wsize = 0;
        } else {
            let mut cy = 0;
            let err = mpihelp_mul(wp, up, usize, vp, vsize, &mut cy);
            if err != 0 {
                if assign_wp {
                    mpi_free_limb_space(wp);
                }
                mpi_free_limb_space(tmp_limb);
                return err;
            }
            wsize -= (cy == 0) as Size;
        }

        if assign_wp {
            mpi_assign_limb_space(w, wp, wsize as c_uint);
        }
        (*w).nlimbs = wsize;
        (*w).sign = sign_product;
        mpi_free_limb_space(tmp_limb);
        0
    }
}

/// W = (U * V) mod M, rounding towards 0.
///
/// # Safety
/// All arguments are valid numbers and M is not 0.
#[no_mangle]
pub unsafe extern "C" fn mpi_mulm(w: Mpi, u: Mpi, v: Mpi, m: Mpi) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        match mpi_mul(w, u, v) {
            0 => mpi_tdiv_r(w, w, m),
            err => err,
        }
    }
}
