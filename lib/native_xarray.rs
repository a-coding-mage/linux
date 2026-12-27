// SPDX-License-Identifier: GPL-2.0+
//! The entries and the operation state of include/linux/xarray.h, for the Rust
//! owners of the XArray and the IDA.

use core::ffi::{c_int, c_uint, c_void};
use core::ptr::null_mut;

use crate::layout::xarray;
use crate::tree::{is_internal, Node};

/// `XA_FREE_MARK`, which is `XA_MARK_0`.
pub(crate) const FREE_MARK: c_uint = 0;
/// `XA_PRESENT`.
pub(crate) const PRESENT: c_uint = 8;

/// `XAS_BOUNDS`: the state is outside of the array.
pub(crate) const BOUNDS: *mut Node = 1 as *mut Node;
/// `XAS_RESTART`: the state must be walked again.
pub(crate) const RESTART: *mut Node = 3 as *mut Node;

/// `XA_RETRY_ENTRY`.
pub(crate) const RETRY: *mut c_void = mk_internal(256);
/// `XA_ZERO_ENTRY`.
pub(crate) const ZERO: *mut c_void = mk_internal(257);

/// `xa_mk_internal()`.
#[inline(always)]
pub(crate) const fn mk_internal(value: usize) -> *mut c_void {
    ((value << 2) | 2) as *mut c_void
}

/// `xa_is_value()`.
#[inline(always)]
pub(crate) fn is_value(entry: *mut c_void) -> bool {
    entry as usize & 1 != 0
}

/// `xa_to_value()`.
#[inline(always)]
pub(crate) fn to_value(entry: *mut c_void) -> usize {
    entry as usize >> 1
}

/// `xa_mk_value()`. The top bit of the value is clear.
#[inline(always)]
pub(crate) fn mk_value(value: usize) -> *mut c_void {
    ((value << 1) | 1) as *mut c_void
}

/// `XA_ERROR()`.
#[inline(always)]
pub(crate) const fn mk_error(error: c_int) -> *mut c_void {
    mk_internal(error as isize as usize)
}

/// `xa_err()`: the error in an entry, or 0.
#[inline(always)]
pub(crate) fn error_of(entry: *mut c_void) -> c_int {
    // The smallest error is -MAX_ERRNO.
    if is_internal(entry) && entry as usize >= mk_error(-4095) as usize {
        return (entry as isize >> 2) as c_int;
    }
    0
}

/// `struct xa_state`.
#[repr(C)]
pub struct XaState {
    pub(crate) xa: *mut xarray,
    pub(crate) index: usize,
    pub(crate) shift: u8,
    pub(crate) sibs: u8,
    pub(crate) offset: u8,
    pub(crate) pad: u8,
    /// A node, null for the entry in the head, `BOUNDS`, `RESTART` or an error.
    pub(crate) node: *mut Node,
    pub(crate) alloc: *mut Node,
    pub(crate) update: Option<unsafe extern "C" fn(*mut Node)>,
    /// `struct list_lru *`.
    pub(crate) lru: *mut c_void,
}

impl XaState {
    /// `XA_STATE()`.
    #[inline(always)]
    pub(crate) fn new(xa: *mut xarray, index: usize) -> Self {
        Self {
            xa,
            index,
            shift: 0,
            sibs: 0,
            offset: 0,
            pad: 0,
            node: RESTART,
            alloc: null_mut(),
            update: None,
            lru: null_mut(),
        }
    }

    /// `xas_set()`.
    pub(crate) fn set(&mut self, index: usize) {
        self.index = index;
        self.node = RESTART;
    }

    /// `xas_error()`.
    #[inline(always)]
    pub(crate) fn error(&self) -> c_int {
        error_of(self.node.cast())
    }
}
