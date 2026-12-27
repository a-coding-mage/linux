// SPDX-License-Identifier: GPL-2.0
//! The inline functions of `refcount_t` for Rust owners.

use core::ffi::{c_int, c_uint, c_void};
use core::mem::{align_of, size_of};
use core::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use core::sync::atomic::{fence, AtomicI32};

// `enum refcount_saturation_type`.
const ADD_NOT_ZERO_OVF: c_uint = 0;
const ADD_OVF: c_uint = 1;
const ADD_UAF: c_uint = 2;
const SUB_UAF: c_uint = 3;

extern "C" {
    fn refcount_warn_saturate(r: *mut c_void, kind: c_uint);
}

/// A `refcount_t`.
///
/// # Safety
/// For each function, the counter is valid.
#[derive(Clone, Copy)]
pub(crate) struct Refcount(*mut c_int);

impl Refcount {
    /// `T` is `refcount_t` or `struct kref`.
    pub(crate) fn new<T>(r: *mut T) -> Self {
        const { assert!(size_of::<T>() == 4 && align_of::<T>() == 4) };
        Self(r.cast())
    }

    unsafe fn refs<'a>(self) -> &'a AtomicI32 {
        // SAFETY: Guaranteed by the caller.
        unsafe { AtomicI32::from_ptr(self.0) }
    }

    #[cold]
    unsafe fn warn(self, kind: c_uint) {
        // SAFETY: Guaranteed by the caller.
        unsafe { refcount_warn_saturate(self.0.cast(), kind) };
    }

    /// `refcount_set()`.
    pub(crate) unsafe fn set(self, n: c_int) {
        // SAFETY: Guaranteed by the caller.
        unsafe { self.refs() }.store(n, Relaxed);
    }

    /// `refcount_inc()`.
    #[inline(always)]
    pub(crate) unsafe fn inc(self) {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            let old = self.refs().fetch_add(1, Relaxed);

            if old == 0 {
                self.warn(ADD_UAF);
            } else if old < 0 || old.wrapping_add(1) < 0 {
                self.warn(ADD_OVF);
            }
        }
    }

    /// `refcount_inc_not_zero()`.
    #[inline(always)]
    pub(crate) unsafe fn inc_not_zero(self) -> bool {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            let mut old = self.refs().load(Relaxed);

            while old != 0 {
                let new = old.wrapping_add(1);
                match self.refs().compare_exchange(old, new, Relaxed, Relaxed) {
                    Ok(_) => break,
                    Err(found) => old = found,
                }
            }

            if old < 0 || old.wrapping_add(1) < 0 {
                self.warn(ADD_NOT_ZERO_OVF);
            }
            old != 0
        }
    }

    /// `refcount_dec_and_test()`.
    #[inline(always)]
    pub(crate) unsafe fn dec_and_test(self) -> bool {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            let old = self.refs().fetch_sub(1, Release);

            if old == 1 {
                fence(Acquire);
                return true;
            }
            if old <= 0 {
                self.warn(SUB_UAF);
            }
            false
        }
    }
}
