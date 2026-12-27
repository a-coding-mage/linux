// SPDX-License-Identifier: GPL-2.0-or-later
//! Shared types and limb helpers of `mpi-internal.h`.

use core::ffi::{c_int, c_uint, c_ulong, c_void};

pub(crate) type Limb = c_ulong;
pub(crate) type LimbPtr = *mut Limb;
/// `mpi_size_t`, which must be signed.
pub(crate) type Size = c_int;

pub(crate) const BITS_PER_LIMB: c_uint = Limb::BITS;
pub(crate) const KARATSUBA_THRESHOLD: Size = 16;
pub(crate) const ENOMEM: c_int = 12;
pub(crate) const EINVAL: c_int = 22;

/// `struct gcry_mpi`. lib/crypto/mpi/mpi_helpers.c checks the layout.
#[repr(C)]
pub struct GcryMpi {
    pub(crate) alloced: c_int,
    pub(crate) nlimbs: c_int,
    pub(crate) nbits: c_int,
    pub(crate) sign: c_int,
    pub(crate) flags: c_uint,
    pub(crate) d: LimbPtr,
}

pub(crate) type Mpi = *mut GcryMpi;

/// `struct karatsuba_ctx`, private to this crate.
#[repr(C)]
pub struct KaratsubaCtx {
    pub(crate) next: *mut KaratsubaCtx,
    pub(crate) tspace: LimbPtr,
    pub(crate) tspace_size: Size,
    pub(crate) tp: LimbPtr,
    pub(crate) tp_size: Size,
}

impl KaratsubaCtx {
    pub(crate) const fn new() -> Self {
        Self {
            next: core::ptr::null_mut(),
            tspace: core::ptr::null_mut(),
            tspace_size: 0,
            tp: core::ptr::null_mut(),
            tp_size: 0,
        }
    }
}

extern "C" {
    /// `kmalloc(len, GFP_KERNEL)`.
    pub(crate) fn lupos_mpi_kmalloc(len: usize) -> *mut c_void;
    /// `kcalloc(n, size, GFP_KERNEL)`.
    pub(crate) fn lupos_mpi_kcalloc(n: usize, size: usize) -> *mut c_void;
    pub(crate) fn lupos_mpi_kfree(p: *mut c_void);
    pub(crate) fn lupos_mpi_kfree_sensitive(p: *mut c_void);
    pub(crate) fn lupos_mpi_cond_resched();
    pub(crate) fn lupos_mpi_invalid_flag();
}

/// `RESIZE_IF_NEEDED()`.
///
/// # Safety
/// `a` is a valid number.
#[inline]
pub(crate) unsafe fn resize_if_needed(a: Mpi, b: c_uint) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if (*a).alloced < b as c_int {
            super::mpi_resize(a, b)
        } else {
            0
        }
    }
}

/// `MPN_COPY()`: copy `n` limbs upwards.
///
/// # Safety
/// Both areas have `n` limbs; `d` does not start inside `s`.
#[inline]
pub(crate) unsafe fn mpn_copy(d: LimbPtr, s: *const Limb, n: Size) {
    let mut i = 0;
    while i < n as isize {
        // SAFETY: i < n.
        unsafe { *d.offset(i) = *s.offset(i) };
        i += 1;
    }
}

/// `MPN_COPY_DECR()`: copy `n` limbs downwards.
///
/// # Safety
/// Both areas have `n` limbs; `s` does not start inside `d`.
#[inline]
pub(crate) unsafe fn mpn_copy_decr(d: LimbPtr, s: *const Limb, n: Size) {
    let mut i = n as isize;
    while i > 0 {
        i -= 1;
        // SAFETY: 0 <= i < n.
        unsafe { *d.offset(i) = *s.offset(i) };
    }
}

/// `MPN_ZERO()`.
///
/// # Safety
/// `d` has `n` limbs.
#[inline]
pub(crate) unsafe fn mpn_zero(d: LimbPtr, n: Size) {
    let mut i = 0;
    while i < n as isize {
        // SAFETY: i < n.
        unsafe { *d.offset(i) = 0 };
        i += 1;
    }
}

/// `MPN_NORMALIZE()`: `n` without the leading zero limbs.
///
/// # Safety
/// `d` has `n` limbs.
#[inline]
pub(crate) unsafe fn mpn_normalize(d: *const Limb, mut n: Size) -> Size {
    // SAFETY: 0 <= n - 1 < the original n.
    while n > 0 && unsafe { *d.offset(n as isize - 1) } == 0 {
        n -= 1;
    }
    n
}
