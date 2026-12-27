// SPDX-License-Identifier: GPL-2.0-or-later
//! The iterator of include/linux/radix-tree.h and the walk over the slots of a radix
//! tree, for its Rust owner and the IDR.

use core::ffi::{c_uint, c_void};
use core::ptr::null_mut;

use crate::layout::xarray;
use crate::tree::{deref, Node, TAGGED};

/// `struct radix_tree_iter`.
#[repr(C)]
pub struct Iter {
    pub(crate) index: usize,
    pub(crate) next_index: usize,
    pub(crate) tags: usize,
    pub(crate) node: *mut Node,
}

impl Iter {
    /// `radix_tree_iter_init()`.
    pub(crate) fn new(start: usize) -> Self {
        // An index of zero bypasses the check for an overflow of next_index.
        Self {
            index: 0,
            next_index: start,
            tags: 0,
            node: null_mut(),
        }
    }
}

/// `radix_tree_for_each_slot()` and `radix_tree_for_each_tagged()`.
pub(crate) struct Slots {
    root: *const xarray,
    pub(crate) iter: Iter,
    slot: *mut *mut c_void,
    flags: c_uint,
}

impl Slots {
    /// Iterate from `start`. `flags` is 0, or `TAGGED` with a tag.
    pub(crate) fn new(root: *const xarray, start: usize, flags: c_uint) -> Self {
        Self {
            root,
            iter: Iter::new(start),
            slot: null_mut(),
            flags,
        }
    }

    /// The next slot, or null.
    ///
    /// # Safety
    /// The tree is valid and its nodes are not freed: the caller is in an RCU read
    /// side section or excludes writers.
    #[inline(always)]
    pub(crate) unsafe fn next(&mut self) -> *mut *mut c_void {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            if !self.slot.is_null() {
                self.slot = next_slot(self.slot, &mut self.iter, self.flags);
            }
            if self.slot.is_null() {
                self.slot = crate::next_chunk(self.root, &mut self.iter, self.flags);
            }
        }
        self.slot
    }

    /// `radix_tree_iter_retry()`: look this index up again.
    pub(crate) fn retry(&mut self) {
        self.iter.next_index = self.iter.index;
        self.iter.tags = 0;
        self.slot = null_mut();
    }
}

/// `radix_tree_next_slot()`: the next slot in this chunk, or null.
///
/// # Safety
/// `slot` is the current slot of `iter`.
#[inline(always)]
unsafe fn next_slot(slot: *mut *mut c_void, iter: &mut Iter, flags: c_uint) -> *mut *mut c_void {
    // SAFETY: The tags and `next_index` bound the walk to the slots of the node.
    unsafe {
        if flags & TAGGED != 0 {
            iter.tags >>= 1;
            if iter.tags == 0 {
                return null_mut();
            }
            let skip = iter.tags.trailing_zeros() as usize;
            iter.tags = iter.tags.wrapping_shr(skip as c_uint);
            iter.index = iter.index.wrapping_add(skip + 1);
            return slot.add(skip + 1);
        }

        let mut slot = slot;
        let mut left = iter.next_index.wrapping_sub(iter.index) as isize;
        while left > 1 {
            left = left.wrapping_sub(1);
            slot = slot.add(1);
            iter.index = iter.index.wrapping_add(1);
            if !deref(slot).is_null() {
                return slot;
            }
        }
        null_mut()
    }
}
