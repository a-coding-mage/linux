// SPDX-License-Identifier: GPL-2.0-or-later
//! The nodes of include/linux/radix-tree.h, for the Rust owners of
//! the radix tree, the IDR and the XArray.

use core::ffi::{c_uint, c_void};

use crate::layout::xarray;

/// `RADIX_TREE_MAP_SHIFT`.
pub(crate) const MAP_SHIFT: c_uint = if cfg!(CONFIG_BASE_SMALL) { 4 } else { 6 };
/// `RADIX_TREE_MAP_SIZE`.
pub(crate) const MAP_SIZE: usize = 1 << MAP_SHIFT;
/// `RADIX_TREE_MAX_TAGS`.
pub(crate) const MAX_TAGS: usize = 3;
/// `ROOT_IS_IDR`.
pub(crate) const ROOT_IS_IDR: c_uint = 4;
/// `RADIX_TREE_ITER_TAGGED`.
pub(crate) const TAGGED: c_uint = 0x10;
/// The tag that marks the free entries of an IDR.
pub(crate) const IDR_FREE: c_uint = 0;

/// `struct radix_tree_node`, which is `struct xa_node`.
#[repr(C)]
pub struct Node {
    pub(crate) shift: u8,
    pub(crate) offset: u8,
    pub(crate) count: u8,
    pub(crate) nr_values: u8,
    pub(crate) parent: *mut Node,
    pub(crate) array: *mut xarray,
    /// `private_list`, or `rcu_head` once the node is being freed.
    pub(crate) private_list: [*mut c_void; 2],
    pub(crate) slots: [*mut c_void; MAP_SIZE],
    /// One word for each tag: `RADIX_TREE_TAG_LONGS` is 1.
    pub(crate) tags: [usize; MAX_TAGS],
}

/// `radix_tree_is_internal_node()`, `xa_is_internal()`.
#[inline(always)]
pub(crate) fn is_internal(entry: *mut c_void) -> bool {
    entry as usize & 3 == 2
}

/// `rcu_dereference_raw()`.
///
/// # Safety
/// `slot` is valid for reads.
#[inline(always)]
pub(crate) unsafe fn deref(slot: *const *mut c_void) -> *mut c_void {
    // SAFETY: Guaranteed by the caller.
    unsafe { slot.read_volatile() }
}
