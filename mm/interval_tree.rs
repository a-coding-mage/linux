// SPDX-License-Identifier: GPL-2.0-only
/*
 * mm/interval_tree.c - interval tree for address_space->i_mmap and
 * anon_vma->rb_root
 *
 * Copyright (C) 2012, Michel Lespinasse <walken@google.com>
 */

use core::marker::PhantomData;
use core::ptr::null_mut;

use crate::layout::{self, address_space, anon_vma, anon_vma_chain, vm_area_struct};
use crate::rbtree::{erase_cached, insert_cached, parent, Augment, RbNode, RbRootCached};

/// A structure with a node of an interval tree: the parameters of
/// `INTERVAL_TREE_DEFINE()`.
trait Interval: Sized {
    /// Offset of the `struct rb_node`.
    const RB: usize;
    /// Offset of the largest last page of this node and all below it.
    const SUBTREE_LAST: usize;

    /// First page of the interval.
    ///
    /// # Safety
    /// `item` is valid.
    unsafe fn start(item: *const Self) -> usize;
    /// Last page of the interval.
    ///
    /// # Safety
    /// `item` is valid.
    unsafe fn last(item: *const Self) -> usize;

    /// The tree node of `item`.
    #[inline(always)]
    fn node(item: *mut Self) -> *mut RbNode {
        item.wrapping_byte_add(Self::RB).cast()
    }

    /// The item with this tree node; not valid if the node is null.
    #[inline(always)]
    fn entry(rb: *mut RbNode) -> *mut Self {
        rb.wrapping_byte_sub(Self::RB).cast()
    }

    #[inline(always)]
    fn subtree_last(item: *mut Self) -> *mut usize {
        item.wrapping_byte_add(Self::SUBTREE_LAST).cast()
    }
}

/// `shared` in a VMA: the file-backed interval tree.
impl Interval for vm_area_struct {
    const RB: usize = layout::VMA_RB;
    const SUBTREE_LAST: usize = layout::VMA_SUBTREE_LAST;

    /// `vma_start_pgoff()`.
    #[inline(always)]
    unsafe fn start(vma: *const Self) -> usize {
        // SAFETY: Guaranteed by the caller.
        unsafe { (*vma).vm_pgoff }
    }

    /// `vma_last_pgoff()`.
    #[inline(always)]
    unsafe fn last(vma: *const Self) -> usize {
        // SAFETY: Guaranteed by the caller.
        unsafe { last_page(Self::start(vma), vma) }
    }
}

/// `rb` in an anon_vma_chain: the anonymous interval tree.
impl Interval for anon_vma_chain {
    const RB: usize = layout::AVC_RB;
    const SUBTREE_LAST: usize = layout::AVC_SUBTREE_LAST;

    /// `vma_start_anon_pgoff()`.
    #[inline(always)]
    unsafe fn start(avc: *const Self) -> usize {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            let vma = (*avc).vma;
            ((*vma).__vm_anon_pgoff_hi as usize) << 32 | (*vma).__vm_anon_pgoff_lo as usize
        }
    }

    /// `vma_last_anon_pgoff()`.
    #[inline(always)]
    unsafe fn last(avc: *const Self) -> usize {
        // SAFETY: Guaranteed by the caller.
        unsafe { last_page(Self::start(avc), (*avc).vma) }
    }
}

/// The last page of a VMA that starts at page `start`.
///
/// # Safety
/// `vma` is valid.
#[inline(always)]
unsafe fn last_page(start: usize, vma: *const vm_area_struct) -> usize {
    // SAFETY: Guaranteed by the caller.
    let (vm_start, vm_end) = unsafe { layout::vma_range(vma) };

    start
        .wrapping_add(vm_end.wrapping_sub(vm_start) >> layout::PAGE_SHIFT)
        .wrapping_sub(1)
}

/// `RB_DECLARE_CALLBACKS_MAX()`.
struct Max<T>(PhantomData<T>);

impl<T: Interval> Max<T> {
    /// The largest last page of `item` and its children's subtrees.
    ///
    /// # Safety
    /// `item` is in a tree.
    #[inline(always)]
    unsafe fn compute(item: *mut T) -> usize {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            let node = T::node(item);
            let mut max = T::last(item);

            for child in [(*node).left, (*node).right] {
                if !child.is_null() {
                    max = max.max(*T::subtree_last(T::entry(child)));
                }
            }
            max
        }
    }
}

impl<T: Interval> Augment for Max<T> {
    #[inline(always)]
    unsafe fn propagate(mut rb: *mut RbNode, stop: *mut RbNode) {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            while rb != stop {
                let item = T::entry(rb);
                let max = Self::compute(item);
                if *T::subtree_last(item) == max {
                    break;
                }
                *T::subtree_last(item) = max;
                rb = parent(rb);
            }
        }
    }

    #[inline(always)]
    unsafe fn copy(old: *mut RbNode, new: *mut RbNode) {
        // SAFETY: Guaranteed by the caller.
        unsafe { *T::subtree_last(T::entry(new)) = *T::subtree_last(T::entry(old)) }
    }

    unsafe extern "C" fn rotate(old: *mut RbNode, new: *mut RbNode) {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            Self::copy(old, new);
            *T::subtree_last(T::entry(old)) = Self::compute(T::entry(old));
        }
    }
}

/// # Safety
/// `item` is not in a tree and the caller may change the tree of `root`.
#[inline(always)]
unsafe fn insert<T: Interval>(item: *mut T, root: *mut RbRootCached) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let mut link = &raw mut (*root).node;
        let mut above = null_mut();
        let (start, last) = (T::start(item), T::last(item));
        let mut leftmost = true;

        while !(*link).is_null() {
            above = *link;
            let parent = T::entry(above);
            if *T::subtree_last(parent) < last {
                *T::subtree_last(parent) = last;
            }
            if start < T::start(parent) {
                link = &raw mut (*above).left;
            } else {
                link = &raw mut (*above).right;
                leftmost = false;
            }
        }

        *T::subtree_last(item) = last;
        insert_cached::<Max<T>>(T::node(item), above, link, root, leftmost);
    }
}

/// Iterate over intervals intersecting [start;last]
///
/// Note that a node's interval intersects [start;last] iff:
///   Cond1: T::start(item) <= last
/// and
///   Cond2: start <= T::last(item)
///
/// Returns the leftmost match below `item`, whose subtree has a node with Cond2.
///
/// # Safety
/// `item` is in a tree that does not change.
unsafe fn subtree_search<T: Interval>(mut item: *mut T, start: usize, last: usize) -> *mut T {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        loop {
            // Loop invariant: start <= subtree_last
            // (Cond2 is satisfied by one of the subtree nodes)
            let node = T::node(item);
            let left = (*node).left;
            if !left.is_null() && start <= *T::subtree_last(T::entry(left)) {
                // Some nodes in left subtree satisfy Cond2.
                // Iterate to find the leftmost such node N.
                // If it also satisfies Cond1, that's the
                // match we are looking for. Otherwise, there
                // is no matching interval as nodes to the
                // right of N can't satisfy Cond1 either.
                item = T::entry(left);
                continue;
            }
            if T::start(item) > last {
                return null_mut();
            }
            if start <= T::last(item) {
                return item;
            }
            // Cond2 is satisfied by a node in the right subtree.
            item = T::entry((*node).right);
        }
    }
}

/// # Safety
/// The tree of `root` does not change.
#[inline(always)]
unsafe fn iter_first<T: Interval>(root: *mut RbRootCached, start: usize, last: usize) -> *mut T {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let node = (*root).node;

        // Fastpath: the root node holds the largest last page of the tree, and the
        // leftmost node has the smallest start.
        if node.is_null()
            || *T::subtree_last(T::entry(node)) < start
            || T::start(T::entry((*root).leftmost)) > last
        {
            return null_mut();
        }

        subtree_search::<T>(T::entry(node), start, last)
    }
}

/// # Safety
/// `item` is in a tree that does not change, and overlaps [start;last].
#[inline(always)]
unsafe fn iter_next<T: Interval>(mut item: *mut T, start: usize, last: usize) -> *mut T {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let mut node = T::node(item);
        let mut rb = (*node).right;

        loop {
            // Loop invariants:
            //   Cond1: T::start(item) <= last
            //   rb == node.right
            //
            // First, search right subtree if suitable
            if !rb.is_null() && start <= *T::subtree_last(T::entry(rb)) {
                return subtree_search::<T>(T::entry(rb), start, last);
            }

            // Move up the tree until we come from a node's left child
            loop {
                let prev = node;
                node = parent(prev);
                if node.is_null() {
                    return null_mut();
                }
                rb = (*node).right;
                if prev != rb {
                    break;
                }
            }

            // Check if the node intersects [start;last]
            item = T::entry(node);
            if last < T::start(item) {
                return null_mut();
            }
            if start <= T::last(item) {
                return item;
            }
        }
    }
}

// File-backed interval tree (address_space->i_mmap)

/// # Safety
/// `mapping` is valid.
#[inline(always)]
unsafe fn i_mmap(mapping: *mut address_space) -> *mut RbRootCached {
    // SAFETY: Guaranteed by the caller.
    unsafe { (&raw mut (*mapping).i_mmap).cast() }
}

/// # Safety
/// The caller may change the tree of `mapping`, and `vma` is not in a tree.
#[no_mangle]
pub unsafe extern "C" fn mapping_rmap_tree_insert(
    vma: *mut vm_area_struct,
    mapping: *mut address_space,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe { insert(vma, i_mmap(mapping)) }
}

/// Insert vma immediately after prev in the interval tree
///
/// # Safety
/// The caller may change the tree of `mapping`, which has `prev`. `vma` is not in a
/// tree and starts at the same page as `prev`.
#[no_mangle]
pub unsafe extern "C" fn mapping_rmap_tree_insert_after(
    vma: *mut vm_area_struct,
    prev: *mut vm_area_struct,
    mapping: *mut address_space,
) {
    type Vma = vm_area_struct;

    // SAFETY: Guaranteed by the caller.
    unsafe {
        let last = Vma::last(vma);

        #[cfg(CONFIG_DEBUG_VM)]
        if Vma::start(vma) != Vma::start(prev) {
            layout::warn_vma(vma);
        }

        let raise = |rb| {
            let subtree_last = Vma::subtree_last(Vma::entry(rb));
            if *subtree_last < last {
                *subtree_last = last;
            }
        };
        let mut above = Vma::node(prev);
        let mut link = &raw mut (*above).right;
        if !(*link).is_null() {
            above = *link;
            raise(above);
            while !(*above).left.is_null() {
                above = (*above).left;
                raise(above);
            }
            link = &raw mut (*above).left;
        }

        *Vma::subtree_last(vma) = last;
        // It comes after `prev`, so it is never the leftmost.
        insert_cached::<Max<Vma>>(Vma::node(vma), above, link, i_mmap(mapping), false);
    }
}

/// # Safety
/// The caller may change the tree of `mapping`, which has `vma`.
#[no_mangle]
pub unsafe extern "C" fn mapping_rmap_tree_remove(
    vma: *mut vm_area_struct,
    mapping: *mut address_space,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe { erase_cached::<Max<vm_area_struct>>(vm_area_struct::node(vma), i_mmap(mapping)) }
}

/// # Safety
/// The tree of `mapping` does not change.
#[no_mangle]
pub unsafe extern "C" fn mapping_rmap_tree_iter_first(
    mapping: *mut address_space,
    pgoff_start: usize,
    pgoff_last: usize,
) -> *mut vm_area_struct {
    // SAFETY: Guaranteed by the caller.
    unsafe { iter_first(i_mmap(mapping), pgoff_start, pgoff_last) }
}

/// # Safety
/// `vma` comes from this iteration and the tree has not changed.
#[no_mangle]
pub unsafe extern "C" fn mapping_rmap_tree_iter_next(
    vma: *mut vm_area_struct,
    pgoff_start: usize,
    pgoff_last: usize,
) -> *mut vm_area_struct {
    // SAFETY: Guaranteed by the caller.
    unsafe { iter_next(vma, pgoff_start, pgoff_last) }
}

// Anonymous interval tree (anon_vma->rb_root)

/// # Safety
/// `anon_vma` is valid.
#[inline(always)]
unsafe fn rb_root(anon_vma: *mut anon_vma) -> *mut RbRootCached {
    // SAFETY: Guaranteed by the caller.
    unsafe { (&raw mut (*anon_vma).rb_root).cast() }
}

/// # Safety
/// The caller may change the tree of `anon_vma`, and `avc` is not in a tree.
#[no_mangle]
pub unsafe extern "C" fn anon_rmap_tree_insert(avc: *mut anon_vma_chain, anon_vma: *mut anon_vma) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        #[cfg(CONFIG_DEBUG_VM_RB)]
        {
            (*avc).cached_vma_start = anon_vma_chain::start(avc);
            (*avc).cached_vma_last = anon_vma_chain::last(avc);
        }
        insert(avc, rb_root(anon_vma));
    }
}

/// # Safety
/// The caller may change the tree of `anon_vma`, which has `avc`.
#[no_mangle]
pub unsafe extern "C" fn anon_rmap_tree_remove(avc: *mut anon_vma_chain, anon_vma: *mut anon_vma) {
    // SAFETY: Guaranteed by the caller.
    unsafe { erase_cached::<Max<anon_vma_chain>>(anon_vma_chain::node(avc), rb_root(anon_vma)) }
}

/// # Safety
/// The tree of `anon_vma` does not change.
#[no_mangle]
pub unsafe extern "C" fn anon_rmap_tree_iter_first(
    anon_vma: *mut anon_vma,
    pgoff_start: usize,
    pgoff_last: usize,
) -> *mut anon_vma_chain {
    // SAFETY: Guaranteed by the caller.
    unsafe { iter_first(rb_root(anon_vma), pgoff_start, pgoff_last) }
}

/// # Safety
/// `avc` comes from this iteration and the tree has not changed.
#[no_mangle]
pub unsafe extern "C" fn anon_rmap_tree_iter_next(
    avc: *mut anon_vma_chain,
    pgoff_start: usize,
    pgoff_last: usize,
) -> *mut anon_vma_chain {
    // SAFETY: Guaranteed by the caller.
    unsafe { iter_next(avc, pgoff_start, pgoff_last) }
}

/// # Safety
/// `avc` is in a tree that does not change.
#[cfg(CONFIG_DEBUG_VM_RB)]
#[no_mangle]
pub unsafe extern "C" fn anon_rmap_tree_verify(avc: *mut anon_vma_chain) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        layout::warn_once((*avc).cached_vma_start != anon_vma_chain::start(avc));
        layout::warn_once((*avc).cached_vma_last != anon_vma_chain::last(avc));
    }
}
