// SPDX-License-Identifier: GPL-2.0-or-later
/* mpi-div.c  -  MPI functions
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
    mpi_add, mpi_alloc_limb_space, mpi_copy, mpi_free, mpi_free_limb_space, mpi_resize,
    mpihelp_divmod_1, mpihelp_divrem, mpihelp_lshift, mpihelp_mod_1, mpihelp_rshift,
};
use core::ffi::{c_int, c_uint};
use core::ptr::null_mut;

/// The remainder of a division that rounds down.
///
/// # Safety
/// All arguments are valid numbers and the divisor is not 0.
#[no_mangle]
pub unsafe extern "C" fn mpi_fdiv_r(rem: Mpi, dividend: Mpi, mut divisor: Mpi) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let signs_differ = ((*divisor).sign != 0) != ((*dividend).sign != 0);
        let mut temp_divisor = null_mut();

        // We need the original value of the divisor after the remainder has
        // been preliminary calculated. We have to copy it to temporary space
        // if it's the same variable as REM.
        if rem == divisor {
            temp_divisor = mpi_copy(divisor);
            if temp_divisor.is_null() {
                return -ENOMEM;
            }
            divisor = temp_divisor;
        }

        let mut err = mpi_tdiv_r(rem, dividend, divisor);
        if err == 0 && signs_differ && (*rem).nlimbs != 0 {
            err = mpi_add(rem, rem, divisor);
        }

        mpi_free(temp_divisor);
        err
    }
}

/// The remainder of a division that rounds towards 0.
///
/// # Safety
/// All arguments are valid numbers and the divisor is not 0.
#[no_mangle]
pub unsafe extern "C" fn mpi_tdiv_r(rem: Mpi, num: Mpi, den: Mpi) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe { mpi_tdiv_qr(null_mut(), rem, num, den) }
}

/// Copy `n` limbs to temporary space, which the caller frees; null on failure.
///
/// # Safety
/// `s` has `n` limbs.
unsafe fn duplicate(s: *const Limb, n: Size) -> LimbPtr {
    let p = mpi_alloc_limb_space(n as c_uint);
    if !p.is_null() {
        // SAFETY: Both areas have n limbs.
        unsafe { mpn_copy(p, s, n) };
    }
    p
}

/// Divide NUM by DEN, rounding towards 0. QUOT may be null.
///
/// If den == quot, den needs temporary storage.
/// If den == rem, den needs temporary storage.
/// If num == quot, num needs temporary storage.
/// If den has temporary storage, it can be normalized while being copied,
///   i.e no extra storage should be allocated.
///
/// # Safety
/// All arguments but QUOT are valid numbers and DEN is not 0.
#[no_mangle]
pub unsafe extern "C" fn mpi_tdiv_qr(quot: Mpi, rem: Mpi, num: Mpi, den: Mpi) -> c_int {
    // SAFETY: Guaranteed by the caller; sizes are explained at each step.
    unsafe {
        let nsize = (*num).nlimbs;
        let dsize = (*den).nlimbs;
        let sign_remainder = (*num).sign;
        let sign_quotient = (*num).sign ^ (*den).sign;

        // Ensure space is enough for quotient and remainder.
        // We need space for an extra limb in the remainder, because it's
        // up-shifted (normalized) below.
        let mut rsize = nsize + 1;
        let err = mpi_resize(rem, rsize as c_uint);
        if err != 0 {
            return err;
        }

        let mut qsize = rsize - dsize; // qsize cannot be bigger than this.
        if qsize <= 0 {
            if num != rem {
                (*rem).nlimbs = (*num).nlimbs;
                (*rem).sign = (*num).sign;
                mpn_copy((*rem).d, (*num).d, nsize);
            }
            if !quot.is_null() {
                // This needs to follow the assignment to rem, in case the
                // numerator and quotient are the same.
                (*quot).nlimbs = 0;
                (*quot).sign = 0;
            }
            return 0;
        }

        if !quot.is_null() {
            let err = mpi_resize(quot, qsize as c_uint);
            if err != 0 {
                return err;
            }
        }

        // Read pointers here, when reallocation is finished.
        let mut np = (*num).d;
        let mut dp = (*den).d;
        let rp = (*rem).d;

        // Optimize division by a single-limb divisor.
        if dsize == 1 {
            let rlimb;
            if !quot.is_null() {
                let qp = (*quot).d;
                rlimb = mpihelp_divmod_1(qp, np, nsize, *dp);
                qsize -= (*qp.offset(qsize as isize - 1) == 0) as Size;
                (*quot).nlimbs = qsize;
                (*quot).sign = sign_quotient;
            } else {
                rlimb = mpihelp_mod_1(np, nsize, *dp);
            }
            *rp = rlimb;
            (*rem).nlimbs = (rlimb != 0) as c_int;
            (*rem).sign = sign_remainder;
            return 0;
        }

        let mut np_marker = null_mut();
        let qp;
        if !quot.is_null() {
            qp = (*quot).d;
            // Make sure QP and NP point to different objects. Otherwise the
            // numerator would be gradually overwritten by the quotient limbs.
            if qp == np {
                np_marker = duplicate(np, nsize);
                if np_marker.is_null() {
                    return -ENOMEM;
                }
                np = np_marker;
            }
        } else {
            // Put quotient at top of remainder.
            qp = rp.offset(dsize as isize);
        }

        // Normalize the denominator, i.e. make its most significant bit set by
        // shifting it NORMALIZATION_STEPS bits to the left. Also shift the
        // numerator the same number of steps (to keep the quotient the same!).
        let normalization_steps = (*dp.offset(dsize as isize - 1)).leading_zeros();
        let mut dp_marker = null_mut();
        rsize = nsize;

        // Use temporary storage not to clobber the original contents of the
        // denominator, or if it overlaps with the quotient or remainder.
        if normalization_steps != 0 || dp == rp || (!quot.is_null() && dp == qp) {
            dp_marker = duplicate(dp, dsize);
            if dp_marker.is_null() {
                mpi_free_limb_space(np_marker);
                return -ENOMEM;
            }
            dp = dp_marker;
        }

        // Move the numerator to the remainder.
        if normalization_steps != 0 {
            mpihelp_lshift(dp, dp, dsize, normalization_steps);

            // Possibly introduces a new most significant word.
            let nlimb = mpihelp_lshift(rp, np, nsize, normalization_steps);
            if nlimb != 0 {
                *rp.offset(nsize as isize) = nlimb;
                rsize = nsize + 1;
            }
        } else if rp != np {
            mpn_copy(rp, np, nsize);
        }

        let q_limb = mpihelp_divrem(qp, 0, rp, rsize, dp, dsize);

        if !quot.is_null() {
            qsize = rsize - dsize;
            if q_limb != 0 {
                *qp.offset(qsize as isize) = q_limb;
                qsize += 1;
            }
            (*quot).nlimbs = qsize;
            (*quot).sign = sign_quotient;
        }

        rsize = mpn_normalize(rp, dsize);
        if normalization_steps != 0 && rsize != 0 {
            mpihelp_rshift(rp, rp, rsize, normalization_steps);
            rsize -= (*rp.offset(rsize as isize - 1) == 0) as Size;
        }

        (*rem).nlimbs = rsize;
        (*rem).sign = sign_remainder;

        mpi_free_limb_space(dp_marker);
        mpi_free_limb_space(np_marker);
        0
    }
}
