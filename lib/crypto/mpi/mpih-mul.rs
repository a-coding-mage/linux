// SPDX-License-Identifier: GPL-2.0-or-later
/* mpihelp-mul.c  -  MPI helper functions
 * Copyright (C) 1994, 1996, 1998, 1999,
 *               2000 Free Software Foundation, Inc.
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

use super::inline::mpihelp_add_1;
use super::internal::*;
use super::{
    mpi_alloc_limb_space, mpi_free_limb_space, mpihelp_add_n, mpihelp_addmul_1, mpihelp_cmp,
    mpihelp_mul_1, mpihelp_sub_n,
};
use core::ffi::{c_int, c_uint};
use core::mem::size_of;

/// Multiply the natural numbers u (pointed to by UP, with USIZE limbs) and v
/// (pointed to by VP, with VSIZE limbs), and store the result at PRODP.
/// USIZE + VSIZE limbs are always stored. Return the most significant limb.
///
/// Handle simple cases with traditional multiplication.
///
/// This is the most critical code of multiplication. All multiplies rely
/// on this, both small and huge. Small ones arrive here immediately. Huge
/// ones arrive here as this is the base case for Karatsuba's recursive
/// algorithm below.
///
/// # Safety
/// VSIZE >= 1, and PRODP does not overlap UP or VP.
#[inline]
unsafe fn mul_basecase(
    mut prodp: LimbPtr,
    up: *const Limb,
    usize: Size,
    vp: *const Limb,
    vsize: Size,
) -> Limb {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        // Multiply by the first limb in V separately, as the result can be
        // stored (not added) to PROD. We also avoid a loop for zeroing.
        let mut cy = 0;
        match *vp {
            0 => mpn_zero(prodp, usize),
            1 => mpn_copy(prodp, up, usize),
            v_limb => cy = mpihelp_mul_1(prodp, up, usize, v_limb),
        }
        *prodp.offset(usize as isize) = cy;
        prodp = prodp.add(1);

        // For each iteration in the outer loop, multiply one limb from
        // U with one limb from V, and add it to PROD.
        for i in 1..vsize as isize {
            cy = match *vp.offset(i) {
                0 => 0,
                1 => mpihelp_add_n(prodp, prodp, up, usize),
                v_limb => mpihelp_addmul_1(prodp, up, usize, v_limb),
            };
            *prodp.offset(usize as isize) = cy;
            prodp = prodp.add(1);
        }
        cy
    }
}

/// `MPN_MUL_N_RECURSE()`: multiply two numbers of `size` limbs.
///
/// # Safety
/// `size >= 1`; PRODP has 2 * `size` limbs, TSPACE too if `size` reaches the
/// threshold, and none of the areas overlap except UP and VP.
unsafe fn mul_n(prodp: LimbPtr, up: *const Limb, vp: *const Limb, size: Size, tspace: LimbPtr) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if size < KARATSUBA_THRESHOLD {
            mul_basecase(prodp, up, size, vp, size);
        } else {
            karatsuba_n(prodp, up, vp, size, tspace);
        }
    }
}

/// `MPN_SQR_N_RECURSE()`: square a number of `size` limbs.
///
/// # Safety
/// As for [`mul_n`].
unsafe fn sqr_n(prodp: LimbPtr, up: *const Limb, size: Size, tspace: LimbPtr) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if size < KARATSUBA_THRESHOLD {
            mul_basecase(prodp, up, size, up, size);
        } else {
            mpih_sqr_n(prodp, up, size, tspace);
        }
    }
}

/// Store |a - b| and return whether a >= b.
///
/// # Safety
/// All areas have `size` limbs.
unsafe fn abs_diff(res: LimbPtr, a: *const Limb, b: *const Limb, size: Size) -> bool {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let ge = mpihelp_cmp(a, b, size) >= 0;
        if ge {
            mpihelp_sub_n(res, a, b, size);
        } else {
            mpihelp_sub_n(res, b, a, size);
        }
        ge
    }
}

/// Add/copy product H, which is in the upper half of PROD, and add product M,
/// which is in TSPACE. Return the carry, which may be "negative".
///
/// # Safety
/// Both areas have 2 * `size` limbs and `size` is even.
unsafe fn add_h_m(prodp: LimbPtr, tspace: LimbPtr, size: Size, m_negative: bool) -> Limb {
    let hsize = size >> 1;

    // SAFETY: Guaranteed by the caller.
    unsafe {
        let mid = prodp.offset(hsize as isize);
        let high = prodp.offset(size as isize);

        mpn_copy(mid, high, hsize);
        let cy = mpihelp_add_n(high, high, high.offset(hsize as isize), hsize);
        if m_negative {
            cy.wrapping_sub(mpihelp_sub_n(mid, mid, tspace, size))
        } else {
            cy.wrapping_add(mpihelp_add_n(mid, mid, tspace, size))
        }
    }
}

/// Add/copy product L (twice), which is in TSPACE.
///
/// # Safety
/// As for [`add_h_m`], which returned `cy`.
unsafe fn add_l(prodp: LimbPtr, tspace: LimbPtr, size: Size, mut cy: Limb) {
    let hsize = size >> 1;
    let half = hsize as isize;

    // SAFETY: Guaranteed by the caller.
    unsafe {
        let mid = prodp.offset(half);
        let high = prodp.offset(size as isize);

        cy = cy.wrapping_add(mpihelp_add_n(mid, mid, tspace, size));
        if cy != 0 {
            mpihelp_add_1(high.offset(half), high.offset(half), hsize, cy);
        }

        mpn_copy(prodp, tspace, hsize);
        if mpihelp_add_n(mid, mid, tspace.offset(half), hsize) != 0 {
            mpihelp_add_1(high, high, size, 1);
        }
    }
}

/// Anatolij Alekseevich Karatsuba's divide-and-conquer algorithm.
///
/// Split U in two pieces, U1 and U0, such that
/// U = U0 + U1*(B**n),
/// and V in V1 and V0, such that
/// V = V0 + V1*(B**n).
///
/// UV is then computed recursively using the identity
///
/// ```text
///        2n   n          n                     n
/// UV = (B  + B )U V  +  B (U -U )(V -V )  +  (B + 1)U V
///                1 1        1  0   0  1              0 0
/// ```
///
/// Where B = 2**BITS_PER_MP_LIMB.
///
/// # Safety
/// As for [`mul_n`] with a size of at least 2.
unsafe fn karatsuba_n(
    prodp: LimbPtr,
    up: *const Limb,
    vp: *const Limb,
    size: Size,
    tspace: LimbPtr,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if size & 1 != 0 {
            // The size is odd, and the code below doesn't handle that.
            // Multiply the least significant (size - 1) limbs with a recursive
            // call, and handle the most significant limb of S1 and S2
            // separately.
            let esize = size - 1;
            let e = esize as isize;

            mul_n(prodp, up, vp, esize, tspace);
            let cy = mpihelp_addmul_1(prodp.offset(e), up, esize, *vp.offset(e));
            *prodp.offset(e + e) = cy;
            let cy = mpihelp_addmul_1(prodp.offset(e), vp, size, *up.offset(e));
            *prodp.offset(e + size as isize) = cy;
            return;
        }

        let hsize = size >> 1;
        let half = hsize as isize;
        let full = size as isize;

        // Product H = U1 x V1. Put result in upper part of PROD and pass low
        // part of TSPACE as new TSPACE.
        mul_n(
            prodp.offset(full),
            up.offset(half),
            vp.offset(half),
            hsize,
            tspace,
        );

        // Product M = (U1-U0)(V0-V1). Read temporary operands from low part of
        // PROD. Put result in low part of TSPACE using upper part of TSPACE as
        // new TSPACE.
        let u_ge = abs_diff(prodp, up.offset(half), up, hsize);
        let v_ge = abs_diff(prodp.offset(half), vp.offset(half), vp, hsize);
        mul_n(
            tspace,
            prodp,
            prodp.offset(half),
            hsize,
            tspace.offset(full),
        );
        let cy = add_h_m(prodp, tspace, size, u_ge == v_ge);

        // Product L = U0 x V0, in TSPACE like product M.
        mul_n(tspace, up, vp, hsize, tspace.offset(full));
        add_l(prodp, tspace, size, cy);
    }
}

/// Square a number with traditional multiplication.
///
/// # Safety
/// `size >= 1`; PRODP has 2 * `size` limbs and does not overlap UP.
#[no_mangle]
pub unsafe extern "C" fn mpih_sqr_n_basecase(prodp: LimbPtr, up: *const Limb, size: Size) {
    // SAFETY: Guaranteed by the caller.
    unsafe { mul_basecase(prodp, up, size, up, size) };
}

/// Square a number with Karatsuba's algorithm; see [`karatsuba_n`].
///
/// # Safety
/// As for [`mul_n`] with a size of at least 2.
#[no_mangle]
pub unsafe extern "C" fn mpih_sqr_n(prodp: LimbPtr, up: *const Limb, size: Size, tspace: LimbPtr) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if size & 1 != 0 {
            let esize = size - 1;
            let e = esize as isize;

            sqr_n(prodp, up, esize, tspace);
            let cy = mpihelp_addmul_1(prodp.offset(e), up, esize, *up.offset(e));
            *prodp.offset(e + e) = cy;
            let cy = mpihelp_addmul_1(prodp.offset(e), up, size, *up.offset(e));
            *prodp.offset(e + size as isize) = cy;
            return;
        }

        let hsize = size >> 1;
        let half = hsize as isize;
        let full = size as isize;

        // Product H = U1 x U1.
        sqr_n(prodp.offset(full), up.offset(half), hsize, tspace);

        // Product M = (U1-U0)(U0-U1), which is never positive.
        abs_diff(prodp, up.offset(half), up, hsize);
        sqr_n(tspace, prodp, hsize, tspace.offset(full));
        let cy = add_h_m(prodp, tspace, size, true);

        // Product L = U0 x U0.
        sqr_n(tspace, up, hsize, tspace.offset(full));
        add_l(prodp, tspace, size, cy);
    }
}

/// Make `*space` hold 2 * `vsize` limbs, without keeping the old contents.
///
/// # Safety
/// `*space` is null or an allocation for `*size`.
unsafe fn reserve(space: &mut LimbPtr, size: &mut Size, vsize: Size) -> bool {
    if space.is_null() || *size < vsize {
        // SAFETY: Guaranteed by the caller.
        unsafe { mpi_free_limb_space(*space) };
        *space = mpi_alloc_limb_space(2 * vsize as c_uint);
        if space.is_null() {
            return false;
        }
        *size = vsize;
    }
    true
}

/// Multiply numbers of different sizes, in pieces of VSIZE limbs.
///
/// # Safety
/// USIZE >= VSIZE >= KARATSUBA_THRESHOLD; PRODP has USIZE + VSIZE limbs and
/// does not overlap UP or VP. `ctx` is initialised and the caller releases it,
/// also after a failure.
#[no_mangle]
pub unsafe extern "C" fn mpihelp_mul_karatsuba_case(
    mut prodp: LimbPtr,
    mut up: *const Limb,
    mut usize: Size,
    vp: *const Limb,
    vsize: Size,
    ctx: *mut KaratsubaCtx,
) -> c_int {
    let step = vsize as isize;

    // SAFETY: Guaranteed by the caller. No other reference to ctx exists.
    unsafe {
        let ctx = &mut *ctx;

        if !reserve(&mut ctx.tspace, &mut ctx.tspace_size, vsize) {
            return -ENOMEM;
        }

        mul_n(prodp, up, vp, vsize, ctx.tspace);
        prodp = prodp.offset(step);
        up = up.offset(step);
        usize -= vsize;

        if usize >= vsize {
            if !reserve(&mut ctx.tp, &mut ctx.tp_size, vsize) {
                return -ENOMEM;
            }

            while usize >= vsize {
                mul_n(ctx.tp, up, vp, vsize, ctx.tspace);
                let cy = mpihelp_add_n(prodp, prodp, ctx.tp, vsize);
                mpihelp_add_1(prodp.offset(step), ctx.tp.offset(step), vsize, cy);
                prodp = prodp.offset(step);
                up = up.offset(step);
                usize -= vsize;
            }
        }

        if usize != 0 {
            if usize < KARATSUBA_THRESHOLD {
                mul_basecase(ctx.tspace, vp, vsize, up, usize);
            } else {
                if ctx.next.is_null() {
                    ctx.next = lupos_mpi_kcalloc(1, size_of::<KaratsubaCtx>()).cast();
                    if ctx.next.is_null() {
                        return -ENOMEM;
                    }
                }
                if mpihelp_mul_karatsuba_case(ctx.tspace, vp, vsize, up, usize, ctx.next) < 0 {
                    return -ENOMEM;
                }
            }

            let cy = mpihelp_add_n(prodp, prodp, ctx.tspace, vsize);
            mpihelp_add_1(prodp.offset(step), ctx.tspace.offset(step), usize, cy);
        }
    }
    0
}

/// Free the temporary space of a context, and its followers.
///
/// # Safety
/// `ctx` is initialised and not used again.
#[no_mangle]
pub unsafe extern "C" fn mpihelp_release_karatsuba_ctx(ctx: *mut KaratsubaCtx) {
    // SAFETY: Guaranteed by the caller; the followers came from kcalloc().
    unsafe {
        mpi_free_limb_space((*ctx).tp);
        mpi_free_limb_space((*ctx).tspace);

        let mut ctx = (*ctx).next;
        while !ctx.is_null() {
            let next = (*ctx).next;
            mpi_free_limb_space((*ctx).tp);
            mpi_free_limb_space((*ctx).tspace);
            lupos_mpi_kfree(ctx.cast());
            ctx = next;
        }
    }
}

/// Multiply the natural numbers u (pointed to by UP, with USIZE limbs)
/// and v (pointed to by VP, with VSIZE limbs), and store the result at
/// PRODP. USIZE + VSIZE limbs are always stored, but if the input
/// operands are normalized. Return the most significant limb of the
/// result in `result`.
///
/// NOTE: The space pointed to by PRODP is overwritten before finished
/// with U and V, so overlap is an error.
///
/// # Safety
/// 1. USIZE >= VSIZE.
/// 2. PRODP != UP and PRODP != VP, i.e. the destination
///    must be distinct from the multiplier and the multiplicand.
#[no_mangle]
pub unsafe extern "C" fn mpihelp_mul(
    prodp: LimbPtr,
    up: *const Limb,
    usize: Size,
    vp: *const Limb,
    vsize: Size,
    result: *mut Limb,
) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if vsize == 0 {
            *result = 0;
            return 0;
        }
        if vsize < KARATSUBA_THRESHOLD {
            *result = mul_basecase(prodp, up, usize, vp, vsize);
            return 0;
        }

        let mut ctx = KaratsubaCtx::new();
        let err = mpihelp_mul_karatsuba_case(prodp, up, usize, vp, vsize, &mut ctx);
        // The C function does not free the space after a failure.
        mpihelp_release_karatsuba_ctx(&mut ctx);
        if err < 0 {
            return -ENOMEM;
        }
        *result = *prodp.offset((usize + vsize - 1) as isize);
    }
    0
}
