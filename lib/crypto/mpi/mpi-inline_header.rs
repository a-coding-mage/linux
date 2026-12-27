// SPDX-License-Identifier: GPL-2.0-or-later
//! Inline limb arithmetic of `mpi-inline.h`.

use super::internal::{Limb, LimbPtr, Size};
use super::{mpihelp_add_n, mpihelp_sub_n};

/// `mpihelp_add_1()`: add one limb; returns the carry.
///
/// # Safety
/// Both areas have `s1_size >= 1` limbs; they may be the same area.
#[inline]
pub(crate) unsafe fn mpihelp_add_1(
    res_ptr: LimbPtr,
    s1_ptr: *const Limb,
    s1_size: Size,
    mut s2_limb: Limb,
) -> Limb {
    let n = s1_size as isize;
    let mut i = 1;

    // SAFETY: There is at least one limb.
    let carry = unsafe {
        let x = *s1_ptr;
        s2_limb = x.wrapping_add(s2_limb);
        *res_ptr = s2_limb;
        s2_limb < x
    };
    if carry {
        loop {
            if i >= n {
                return 1;
            }
            // SAFETY: i < s1_size.
            unsafe {
                let x = *s1_ptr.offset(i);
                *res_ptr.offset(i) = x.wrapping_add(1);
                i += 1;
                // No overflow: the carry stops here.
                if x != Limb::MAX {
                    break;
                }
            }
        }
    }

    if !core::ptr::eq(res_ptr, s1_ptr) {
        while i < n {
            // SAFETY: i < s1_size.
            unsafe { *res_ptr.offset(i) = *s1_ptr.offset(i) };
            i += 1;
        }
    }
    0
}

/// `mpihelp_add()`: add areas of different sizes; returns the carry.
///
/// # Safety
/// `res_ptr` and `s1_ptr` have `s1_size` limbs, `s2_ptr` has
/// `s2_size <= s1_size` limbs.
#[inline]
pub(crate) unsafe fn mpihelp_add(
    res_ptr: LimbPtr,
    s1_ptr: *const Limb,
    s1_size: Size,
    s2_ptr: *const Limb,
    s2_size: Size,
) -> Limb {
    let mut cy = 0;
    let n = s2_size as isize;

    // SAFETY: Guaranteed by the caller.
    unsafe {
        if s2_size != 0 {
            cy = mpihelp_add_n(res_ptr, s1_ptr, s2_ptr, s2_size);
        }
        if s1_size - s2_size != 0 {
            cy = mpihelp_add_1(res_ptr.offset(n), s1_ptr.offset(n), s1_size - s2_size, cy);
        }
    }
    cy
}

/// `mpihelp_sub_1()`: subtract one limb; returns the borrow.
///
/// # Safety
/// Both areas have `s1_size >= 1` limbs; they may be the same area.
#[inline]
pub(crate) unsafe fn mpihelp_sub_1(
    res_ptr: LimbPtr,
    s1_ptr: *const Limb,
    s1_size: Size,
    mut s2_limb: Limb,
) -> Limb {
    let n = s1_size as isize;
    let mut i = 1;

    // SAFETY: There is at least one limb.
    let carry = unsafe {
        let x = *s1_ptr;
        s2_limb = x.wrapping_sub(s2_limb);
        *res_ptr = s2_limb;
        s2_limb > x
    };
    if carry {
        loop {
            if i >= n {
                return 1;
            }
            // SAFETY: i < s1_size.
            unsafe {
                let x = *s1_ptr.offset(i);
                *res_ptr.offset(i) = x.wrapping_sub(1);
                i += 1;
                // No underflow: the borrow stops here.
                if x != 0 {
                    break;
                }
            }
        }
    }

    if !core::ptr::eq(res_ptr, s1_ptr) {
        while i < n {
            // SAFETY: i < s1_size.
            unsafe { *res_ptr.offset(i) = *s1_ptr.offset(i) };
            i += 1;
        }
    }
    0
}

/// `mpihelp_sub()`: subtract areas of different sizes; returns the borrow.
///
/// # Safety
/// `res_ptr` and `s1_ptr` have `s1_size` limbs, `s2_ptr` has
/// `s2_size <= s1_size` limbs.
#[inline]
pub(crate) unsafe fn mpihelp_sub(
    res_ptr: LimbPtr,
    s1_ptr: *const Limb,
    s1_size: Size,
    s2_ptr: *const Limb,
    s2_size: Size,
) -> Limb {
    let mut cy = 0;
    let n = s2_size as isize;

    // SAFETY: Guaranteed by the caller.
    unsafe {
        if s2_size != 0 {
            cy = mpihelp_sub_n(res_ptr, s1_ptr, s2_ptr, s2_size);
        }
        if s1_size - s2_size != 0 {
            cy = mpihelp_sub_1(res_ptr.offset(n), s1_ptr.offset(n), s1_size - s2_size, cy);
        }
    }
    cy
}
