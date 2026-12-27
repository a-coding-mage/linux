// SPDX-License-Identifier: GPL-2.0-or-later
/* mpi-add.c  -  MPI functions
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

use super::inline::{mpihelp_add, mpihelp_sub};
use super::internal::*;
use super::{mpi_copy, mpi_free, mpi_mod, mpihelp_cmp, mpihelp_sub_n};
use core::ffi::{c_int, c_uint};

/// W = U + V.
///
/// # Safety
/// All arguments are valid numbers and may be the same.
#[no_mangle]
pub unsafe extern "C" fn mpi_add(w: Mpi, u: Mpi, v: Mpi) -> c_int {
    // SAFETY: Guaranteed by the caller; W gets room for the sum and a carry.
    unsafe {
        // Swap U and V if V is longer.
        let (u, v) = if (*u).nlimbs < (*v).nlimbs {
            (v, u)
        } else {
            (u, v)
        };
        let (usize, usign) = ((*u).nlimbs, (*u).sign);
        let (vsize, vsign) = ((*v).nlimbs, (*v).sign);
        let mut wsize = usize + 1;
        let mut wsign = 0;

        let err = resize_if_needed(w, wsize as c_uint);
        if err != 0 {
            return err;
        }
        // These must be after realloc (u or v may be the same as w).
        let (up, vp, wp) = ((*u).d, (*v).d, (*w).d);

        if vsize == 0 {
            mpn_copy(wp, up, usize);
            wsize = usize;
            wsign = usign;
        } else if usign != vsign {
            // This test is right since USIZE >= VSIZE.
            if usize != vsize {
                mpihelp_sub(wp, up, usize, vp, vsize);
                wsign = usign;
            } else if mpihelp_cmp(up, vp, usize) < 0 {
                mpihelp_sub_n(wp, vp, up, usize);
                if usign == 0 {
                    wsign = 1;
                }
            } else {
                mpihelp_sub_n(wp, up, vp, usize);
                if usign != 0 {
                    wsign = 1;
                }
            }
            wsize = mpn_normalize(wp, usize);
        } else {
            // U and V have the same sign. Add them.
            let cy = mpihelp_add(wp, up, usize, vp, vsize);
            *wp.offset(usize as isize) = cy;
            wsize = usize + cy as Size;
            if usign != 0 {
                wsign = 1;
            }
        }

        (*w).nlimbs = wsize;
        (*w).sign = wsign;
    }
    0
}

/// W = U - V.
///
/// # Safety
/// All arguments are valid numbers and may be the same.
#[no_mangle]
pub unsafe extern "C" fn mpi_sub(w: Mpi, u: Mpi, v: Mpi) -> c_int {
    // SAFETY: Guaranteed by the caller; the copy is private.
    unsafe {
        let vv = mpi_copy(v);
        if vv.is_null() {
            return -ENOMEM;
        }

        (*vv).sign = ((*vv).sign == 0) as c_int;
        let err = mpi_add(w, u, vv);
        mpi_free(vv);
        err
    }
}

/// W = (U + V) mod M.
///
/// # Safety
/// All arguments are valid numbers and M is not 0.
#[no_mangle]
pub unsafe extern "C" fn mpi_addm(w: Mpi, u: Mpi, v: Mpi, m: Mpi) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        match mpi_add(w, u, v) {
            0 => mpi_mod(w, w, m),
            err => err,
        }
    }
}

/// W = (U - V) mod M.
///
/// # Safety
/// All arguments are valid numbers and M is not 0.
#[no_mangle]
pub unsafe extern "C" fn mpi_subm(w: Mpi, u: Mpi, v: Mpi, m: Mpi) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        match mpi_sub(w, u, v) {
            0 => mpi_mod(w, w, m),
            err => err,
        }
    }
}
