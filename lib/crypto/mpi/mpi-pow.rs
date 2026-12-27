// SPDX-License-Identifier: GPL-2.0-or-later
/* mpi-pow.c  -  MPI functions
 *	Copyright (C) 1994, 1996, 1998, 2000 Free Software Foundation, Inc.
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

use super::inline::mpihelp_sub;
use super::internal::*;
use super::{
    mpi_alloc_limb_space, mpi_assign_limb_space, mpi_free_limb_space, mpi_resize, mpih_sqr_n,
    mpih_sqr_n_basecase, mpihelp_divrem, mpihelp_lshift, mpihelp_mul, mpihelp_mul_karatsuba_case,
    mpihelp_release_karatsuba_ctx, mpihelp_rshift,
};
use core::ffi::{c_int, c_uint};
use core::mem::swap;
use core::ptr::null_mut;

/// The temporary space of one exponentiation, cleared and freed when dropped.
struct Space {
    modulus: LimbPtr,
    base: LimbPtr,
    exponent: LimbPtr,
    product: LimbPtr,
    square: LimbPtr,
    karatsuba: KaratsubaCtx,
}

impl Drop for Space {
    fn drop(&mut self) {
        // SAFETY: Each pointer is null or an own allocation.
        unsafe {
            mpihelp_release_karatsuba_ctx(&mut self.karatsuba);
            mpi_free_limb_space(self.modulus);
            mpi_free_limb_space(self.base);
            mpi_free_limb_space(self.exponent);
            mpi_free_limb_space(self.product);
            mpi_free_limb_space(self.square);
        }
    }
}

/// RES = BASE ^ EXP mod MOD
///
/// # Safety
/// All arguments are valid, normalized numbers. RES may be one of the others.
#[no_mangle]
pub unsafe extern "C" fn mpi_powm(res: Mpi, base: Mpi, exp: Mpi, modulus: Mpi) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let msize = (*modulus).nlimbs;
        let size = 2 * msize;

        if msize == 0 {
            return -EINVAL;
        }

        if (*exp).nlimbs == 0 {
            // Exponent is zero, result is 1 mod MOD, i.e., 1 or 0
            // depending on if MOD equals 1.
            let one = !(msize == 1 && *(*modulus).d == 1);
            if one {
                if mpi_resize(res, 1) < 0 {
                    return -ENOMEM;
                }
                *(*res).d = 1;
            }
            (*res).nlimbs = one as c_int;
            (*res).sign = 0;
            return 0;
        }

        let mut space = Space {
            modulus: null_mut(),
            base: null_mut(),
            exponent: null_mut(),
            product: null_mut(),
            square: null_mut(),
            karatsuba: KaratsubaCtx::new(),
        };

        // Normalize MOD (i.e. make its most significant bit set) as required by
        // mpn_divrem. This will make the intermediate values in the calculation
        // slightly larger, but the correct result is obtained after a final
        // reduction using the original MOD value.
        let mp = mpi_alloc_limb_space(msize as c_uint);
        if mp.is_null() {
            return -ENOMEM;
        }
        space.modulus = mp;
        let mod_shift_cnt = (*(*modulus).d.offset(msize as isize - 1)).leading_zeros();
        if mod_shift_cnt != 0 {
            mpihelp_lshift(mp, (*modulus).d, msize, mod_shift_cnt);
        } else {
            mpn_copy(mp, (*modulus).d, msize);
        }

        let mut bp = (*base).d;
        let mut bsize = (*base).nlimbs;
        let bsign = (*base).sign;
        if bsize > msize {
            // The base is larger than the module. Reduce it.
            // Allocate (BSIZE + 1) with space for remainder and quotient.
            // (The quotient is (bsize - msize + 1) limbs.)
            bp = mpi_alloc_limb_space(bsize as c_uint + 1);
            if bp.is_null() {
                return -ENOMEM;
            }
            space.base = bp;
            mpn_copy(bp, (*base).d, bsize);
            // We don't care about the quotient, store it above the remainder,
            // at BP + MSIZE.
            mpihelp_divrem(bp.offset(msize as isize), 0, bp, bsize, mp, msize);
            // Canonicalize the base, since we are going to multiply with it
            // quite a few times.
            bsize = mpn_normalize(bp, msize);
        }

        if bsize == 0 {
            (*res).nlimbs = 0;
            (*res).sign = 0;
            return 0;
        }

        let esize = (*exp).nlimbs;
        let msign = (*modulus).sign;
        let old_rp = (*res).d;
        let mut ep = (*exp).d;
        let mut assign_rp = false;
        // The space of the result. MOD never overlaps it, because MP is a copy.
        let mut result = old_rp;
        if (*res).alloced < size {
            // We have to allocate more space for RES. If any of the input
            // parameters are identical to RES, defer deallocation of the old
            // space.
            if old_rp == ep || old_rp == bp {
                result = mpi_alloc_limb_space(size as c_uint);
                if result.is_null() {
                    return -ENOMEM;
                }
                assign_rp = true;
            } else {
                if mpi_resize(res, size as c_uint) < 0 {
                    return -ENOMEM;
                }
                result = (*res).d;
            }
        } else {
            // Make BASE and EXP not overlap with RES.
            if old_rp == bp {
                // RES and BASE are identical. Allocate temp. space for BASE.
                space.base = mpi_alloc_limb_space(bsize as c_uint);
                if space.base.is_null() {
                    return -ENOMEM;
                }
                bp = space.base;
                mpn_copy(bp, old_rp, bsize);
            }
            if old_rp == ep {
                // RES and EXP are identical. Allocate temp. space for EXP.
                space.exponent = mpi_alloc_limb_space(esize as c_uint);
                if space.exponent.is_null() {
                    return -ENOMEM;
                }
                ep = space.exponent;
                mpn_copy(ep, old_rp, esize);
            }
        }

        mpn_copy(result, bp, bsize);
        let negative_result = *ep & 1 != 0 && bsign != 0;

        let rsize = power(
            &mut space,
            result,
            bp,
            bsize,
            ep,
            esize,
            mp,
            msize,
            mod_shift_cnt,
        );
        if assign_rp {
            // The C function writes the result to the old, smaller space and
            // then frees that; here RES always gets the new one.
            mpi_assign_limb_space(res, result, size as c_uint);
        }
        let Some(mut rsize) = rsize else {
            return -ENOMEM;
        };

        let mut rsign = bsign;
        if negative_result && rsize != 0 {
            if mod_shift_cnt != 0 {
                mpihelp_rshift(mp, mp, msize, mod_shift_cnt);
            }
            mpihelp_sub(result, mp, msize, result, rsize);
            rsign = msign;
            rsize = mpn_normalize(result, msize);
        }
        (*res).nlimbs = rsize;
        (*res).sign = rsign;
    }
    0
}

/// Raise `result`, which holds a copy of the base, to the power `ep` and return
/// the size of the result, or `None` without memory.
///
/// # Safety
/// `result` has 2 * `msize` limbs and overlaps no other area. `mp` is the
/// modulus shifted left by `mod_shift_cnt`; the sizes are at least 1 and
/// `bsize <= msize`.
#[allow(clippy::too_many_arguments)]
unsafe fn power(
    space: &mut Space,
    result: LimbPtr,
    bp: LimbPtr,
    bsize: Size,
    ep: LimbPtr,
    esize: Size,
    mp: LimbPtr,
    msize: Size,
    mod_shift_cnt: c_uint,
) -> Option<Size> {
    let mut rp = result;
    let mut rsize = bsize;
    let mut tsize = 0;

    // SAFETY: Guaranteed by the caller.
    unsafe {
        space.product = mpi_alloc_limb_space(2 * (msize as c_uint + 1));
        if space.product.is_null() {
            return None;
        }
        let mut xp = space.product;

        let mut i = esize as isize - 1;
        let mut e = *ep.offset(i);
        let mut c = e.leading_zeros();
        e = (e << c) << 1; // Shift the exp bits to the left, lose msb.
        c = BITS_PER_LIMB - 1 - c;

        // Main loop.
        //
        // Make the result be pointed to alternately by XP and RP. This
        // helps us avoid block copying, which would otherwise be necessary
        // with the overlap restrictions of mpihelp_divmod. With 50% probability
        // the result after this loop will be in the area originally pointed
        // by RP (== RESULT), and with 50% probability in the area originally
        // pointed to by XP.
        loop {
            while c != 0 {
                if rsize < KARATSUBA_THRESHOLD {
                    mpih_sqr_n_basecase(xp, rp, rsize);
                } else {
                    if space.square.is_null() || tsize < 2 * rsize {
                        mpi_free_limb_space(space.square);
                        tsize = 2 * rsize;
                        space.square = mpi_alloc_limb_space(tsize as c_uint);
                        if space.square.is_null() {
                            return None;
                        }
                    }
                    mpih_sqr_n(xp, rp, rsize, space.square);
                }
                rsize = reduce(xp, 2 * rsize, mp, msize);
                swap(&mut rp, &mut xp);

                if e >> (BITS_PER_LIMB - 1) != 0 {
                    let err = if bsize < KARATSUBA_THRESHOLD {
                        let mut tmp = 0;
                        mpihelp_mul(xp, rp, rsize, bp, bsize, &mut tmp)
                    } else {
                        mpihelp_mul_karatsuba_case(xp, rp, rsize, bp, bsize, &mut space.karatsuba)
                    };
                    if err < 0 {
                        return None;
                    }
                    rsize = reduce(xp, rsize + bsize, mp, msize);
                    swap(&mut rp, &mut xp);
                }
                e <<= 1;
                c -= 1;
                lupos_mpi_cond_resched();
            }

            i -= 1;
            if i < 0 {
                break;
            }
            e = *ep.offset(i);
            c = BITS_PER_LIMB;
        }

        // We shifted MOD, the modulo reduction argument, left MOD_SHIFT_CNT
        // steps. Adjust the result by reducing it with the original MOD.
        //
        // Also make sure the result is put in RESULT (where it already
        // might be, see above).
        if mod_shift_cnt != 0 {
            let carry_limb = mpihelp_lshift(result, rp, rsize, mod_shift_cnt);
            if carry_limb != 0 {
                *result.offset(rsize as isize) = carry_limb;
                rsize += 1;
            }
        } else {
            mpn_copy(result, rp, rsize);
        }

        if rsize >= msize {
            mpihelp_divrem(result.offset(msize as isize), 0, result, rsize, mp, msize);
            rsize = msize;
        }

        // Remove any leading zero words from the result.
        if mod_shift_cnt != 0 {
            mpihelp_rshift(result, result, rsize, mod_shift_cnt);
        }
        Some(mpn_normalize(result, rsize))
    }
}

/// Reduce a product if it is longer than the modulus; returns its new size.
///
/// # Safety
/// `xp` has `xsize` limbs and room for the quotient above the remainder.
unsafe fn reduce(xp: LimbPtr, xsize: Size, mp: LimbPtr, msize: Size) -> Size {
    if xsize <= msize {
        return xsize;
    }
    // SAFETY: Guaranteed by the caller.
    unsafe { mpihelp_divrem(xp.offset(msize as isize), 0, xp, xsize, mp, msize) };
    msize
}
