// SPDX-License-Identifier: GPL-2.0-or-later
/* mpihelp-div.c  -  MPI helper functions
 *	Copyright (C) 1994, 1996 Free Software Foundation, Inc.
 *	Copyright (C) 1998, 1999 Free Software Foundation, Inc.
 *
 * This file is part of GnuPG.
 *
 * Note: This code is heavily based on the GNU MP Library.
 *	 Actually it's the same code with only minor changes in the
 *	 way the data is stored; this is to support the abstraction
 *	 of an optional secure memory allocation which may be used
 *	 to avoid revealing of sensitive data due to paging etc.
 *	 The GNU MP Library itself is published under the LGPL;
 *	 however I decided to publish this code under the plain GPL.
 */

// The C file can also divide by multiplying with an inverse, on processors whose
// longlong.h has a slow udiv_qrnnd(). The results are the same, so only the
// generic path is here.

use super::internal::*;
use super::longlong::{add_ssaaaa, sub_ddmmss, udiv_qrnnd, umul_ppmm};
use super::{mpihelp_add_n, mpihelp_cmp, mpihelp_sub_n, mpihelp_submul_1};

/// Divide by one limb, giving each quotient limb with its index to `store`.
/// Return the remainder.
///
/// # Safety
/// `dividend_ptr` has `dividend_size` limbs. `store` may overwrite the limb of
/// its index and those above it.
#[inline(always)]
unsafe fn div_1(
    dividend_ptr: *const Limb,
    dividend_size: Size,
    mut divisor_limb: Limb,
    mut store: impl FnMut(isize, Limb),
) -> Limb {
    if dividend_size == 0 {
        return 0;
    }

    let mut i = dividend_size as isize - 1;
    let normalization_steps = divisor_limb.leading_zeros();
    // SAFETY: There is at least one limb.
    let mut n1 = unsafe { *dividend_ptr.offset(i) };

    if normalization_steps != 0 {
        let down = BITS_PER_LIMB - normalization_steps;
        let mut q;

        divisor_limb <<= normalization_steps;
        let mut r = n1 >> down;
        while i > 0 {
            // SAFETY: 0 <= i - 1 < dividend_size, and it is not yet stored.
            let n0 = unsafe { *dividend_ptr.offset(i - 1) };
            let n = (n1 << normalization_steps) | (n0 >> down);
            (q, r) = udiv_qrnnd(r, n, divisor_limb);
            store(i, q);
            n1 = n0;
            i -= 1;
        }
        (q, r) = udiv_qrnnd(r, n1 << normalization_steps, divisor_limb);
        store(0, q);
        return r >> normalization_steps;
    }

    // DIVISOR_LIMB is already normalized.
    let mut r = n1;
    if r >= divisor_limb {
        r = 0;
    } else {
        store(i, 0);
        i -= 1;
    }
    while i >= 0 {
        let q;
        // SAFETY: 0 <= i < dividend_size, and it is not yet stored.
        (q, r) = udiv_qrnnd(r, unsafe { *dividend_ptr.offset(i) }, divisor_limb);
        store(i, q);
        i -= 1;
    }
    r
}

/// Return the remainder of a division by one limb.
///
/// # Safety
/// `dividend_ptr` has `dividend_size` limbs and the divisor is not 0.
#[no_mangle]
pub unsafe extern "C" fn mpihelp_mod_1(
    dividend_ptr: LimbPtr,
    dividend_size: Size,
    divisor_limb: Limb,
) -> Limb {
    // SAFETY: Guaranteed by the caller.
    unsafe { div_1(dividend_ptr, dividend_size, divisor_limb, |_, _| {}) }
}

/// Divide (DIVIDEND_PTR,,DIVIDEND_SIZE) by DIVISOR_LIMB.
/// Write DIVIDEND_SIZE limbs of quotient at QUOT_PTR.
/// Return the single-limb remainder.
///
/// QUOT_PTR and DIVIDEND_PTR might point to the same limb.
///
/// # Safety
/// Both areas have `dividend_size` limbs and the divisor is not 0.
#[no_mangle]
pub unsafe extern "C" fn mpihelp_divmod_1(
    quot_ptr: LimbPtr,
    dividend_ptr: LimbPtr,
    dividend_size: Size,
    divisor_limb: Limb,
) -> Limb {
    // SAFETY: Guaranteed by the caller; the index is below dividend_size.
    unsafe {
        div_1(dividend_ptr, dividend_size, divisor_limb, |i, q| {
            *quot_ptr.offset(i) = q
        })
    }
}

/// Divide num (NP/NSIZE) by den (DP/DSIZE) and write
/// the NSIZE-DSIZE least significant quotient limbs at QP
/// and the DSIZE long remainder at NP. If QEXTRA_LIMBS is
/// non-zero, generate that many fraction bits and append them after the
/// other quotient limbs.
/// Return the most significant limb of the quotient, this is always 0 or 1.
///
/// # Safety
/// 0. NSIZE >= DSIZE >= 1.
/// 1. The most significant bit of the divisor must be set.
/// 2. QP must either not overlap with the input operands at all, or
///    QP + DSIZE >= NP must hold true. (This means that it's
///    possible to put the quotient in the high part of NUM, right after the
///    remainder in NUM.
/// 3. NSIZE >= DSIZE, even if QEXTRA_LIMBS is non-zero.
#[no_mangle]
pub unsafe extern "C" fn mpihelp_divrem(
    qp: LimbPtr,
    qextra_limbs: Size,
    np: LimbPtr,
    nsize: Size,
    dp: LimbPtr,
    dsize: Size,
) -> Limb {
    let qextra = qextra_limbs as isize;

    // SAFETY: Guaranteed by the caller.
    unsafe {
        match dsize {
            // We are asked to divide by zero, so go ahead and do it!
            0 => (1 / dsize) as Limb,
            1 => divrem_1(qp, qextra, np, nsize as isize, *dp),
            2 => divrem_2(qp, qextra, np, nsize as isize, *dp.add(1), *dp),
            _ => divrem_n(qp, qextra, np, nsize as isize, dp, dsize),
        }
    }
}

/// # Safety
/// As for [`mpihelp_divrem`] with a divisor of one limb.
unsafe fn divrem_1(qp: LimbPtr, qextra: isize, np: LimbPtr, nsize: isize, d: Limb) -> Limb {
    let mut most_significant_q_limb = 0;

    // SAFETY: Guaranteed by the caller.
    unsafe {
        let mut n1 = *np.offset(nsize - 1);
        if n1 >= d {
            n1 -= d;
            most_significant_q_limb = 1;
        }

        for i in (0..nsize - 1).rev() {
            (*qp.offset(qextra + i), n1) = udiv_qrnnd(n1, *np.offset(i), d);
        }
        for i in (0..qextra).rev() {
            (*qp.offset(i), n1) = udiv_qrnnd(n1, 0, d);
        }
        *np = n1;
    }
    most_significant_q_limb
}

/// # Safety
/// As for [`mpihelp_divrem`] with the divisor `d1:d0`.
unsafe fn divrem_2(
    qp: LimbPtr,
    qextra: isize,
    np: LimbPtr,
    nsize: isize,
    d1: Limb,
    d0: Limb,
) -> Limb {
    let mut most_significant_q_limb = 0;

    // SAFETY: Guaranteed by the caller.
    unsafe {
        let mut np = np.offset(nsize - 2);
        let mut n1 = *np.add(1);
        let mut n0 = *np;

        if n1 >= d1 && (n1 > d1 || n0 >= d0) {
            (n1, n0) = sub_ddmmss(n1, n0, d1, d0);
            most_significant_q_limb = 1;
        }

        for i in (0..qextra + nsize - 2).rev() {
            let (mut q, mut r);

            if i >= qextra {
                np = np.sub(1);
            } else {
                *np = 0;
            }

            if n1 == d1 {
                // Q should be either 111..111 or 111..110. Need special
                // treatment of this rare case as normal division would
                // give overflow.
                q = Limb::MAX;

                r = n0.wrapping_add(d1);
                if r < d1 {
                    // Carry in the addition.
                    (n1, n0) = add_ssaaaa(r.wrapping_sub(d0), *np, 0, d0);
                    *qp.offset(i) = q;
                    continue;
                }
                n1 = d0.wrapping_sub((d0 != 0) as Limb);
                n0 = d0.wrapping_neg();
            } else {
                (q, r) = udiv_qrnnd(n1, n0, d1);
                (n1, n0) = umul_ppmm(d0, q);
            }

            let n2 = *np;
            while n1 > r || (n1 == r && n0 > n2) {
                // The estimated Q was too large.
                q = q.wrapping_sub(1);
                (n1, n0) = sub_ddmmss(n1, n0, 0, d0);
                r = r.wrapping_add(d1);
                if r < d1 {
                    break;
                }
                // If not carry, test Q again.
            }

            *qp.offset(i) = q;
            (n1, n0) = sub_ddmmss(r, n2, n1, n0);
        }
        *np.add(1) = n1;
        *np = n0;
    }
    most_significant_q_limb
}

/// # Safety
/// As for [`mpihelp_divrem`] with a divisor of at least 3 limbs.
unsafe fn divrem_n(
    qp: LimbPtr,
    qextra: isize,
    np: LimbPtr,
    nsize: isize,
    dp: LimbPtr,
    dsize: Size,
) -> Limb {
    let mut most_significant_q_limb = 0;
    let dlen = dsize as isize;

    // SAFETY: Guaranteed by the caller.
    unsafe {
        let mut np = np.offset(nsize - dlen);
        let dx = *dp.offset(dlen - 1);
        let d1 = *dp.offset(dlen - 2);
        let mut n0 = *np.offset(dlen - 1);

        if n0 >= dx && (n0 > dx || mpihelp_cmp(np, dp, dsize - 1) >= 0) {
            mpihelp_sub_n(np, np, dp, dsize);
            n0 = *np.offset(dlen - 1);
            most_significant_q_limb = 1;
        }

        for i in (0..qextra + nsize - dlen).rev() {
            let mut q;
            let n2;

            if i >= qextra {
                np = np.sub(1);
                n2 = *np.offset(dlen);
            } else {
                n2 = *np.offset(dlen - 1);
                mpn_copy_decr(np.add(1), np, dsize - 1);
                *np = 0;
            }

            if n0 == dx {
                // This might over-estimate q, but it's probably not worth
                // the extra code here to find out.
                q = Limb::MAX;
            } else {
                let mut r;
                let mut n1;

                (q, r) = udiv_qrnnd(n0, *np.offset(dlen - 1), dx);
                (n1, n0) = umul_ppmm(d1, q);

                while n1 > r || (n1 == r && n0 > *np.offset(dlen - 2)) {
                    q = q.wrapping_sub(1);
                    r = r.wrapping_add(dx);
                    if r < dx {
                        break; // I.e. "carry in previous addition?"
                    }
                    (n1, n0) = sub_ddmmss(n1, n0, 0, d1);
                }
            }

            let cy_limb = mpihelp_submul_1(np, dp, dsize, q);
            if n2 != cy_limb {
                mpihelp_add_n(np, np, dp, dsize);
                q = q.wrapping_sub(1);
            }

            *qp.offset(i) = q;
            n0 = *np.offset(dlen - 1);
        }
    }
    most_significant_q_limb
}
