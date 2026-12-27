// SPDX-License-Identifier: GPL-2.0-only
//! Generic radix tree: see include/linux/generic-radix-tree.h.

use core::ffi::{c_int, c_uint, c_void};
use core::ptr::null_mut;
use core::sync::atomic::{AtomicPtr, Ordering};

const ENOMEM: c_int = 12;

const NODE_SHIFT: u32 = 9;
const NODE_SIZE: usize = 1 << NODE_SHIFT;
const ARY: usize = NODE_SIZE / size_of::<*mut Node>();
const ARY_SHIFT: u32 = ARY.ilog2();
/// Depth that's needed for a genradix that can address up to ULONG_MAX.
const MAX_DEPTH: u32 = (usize::BITS - NODE_SHIFT).div_ceil(ARY_SHIFT);
const DEPTH_MASK: usize = (MAX_DEPTH as usize + 1).next_power_of_two() - 1;

/// `struct __genradix`. The low bits of the root are the depth of the tree.
#[repr(C)]
pub struct Genradix {
    root: AtomicPtr<Node>,
}

/// `struct genradix_node`: an interior node, or `NODE_SIZE` bytes of data.
#[repr(C)]
pub struct Node {
    children: [AtomicPtr<Node>; ARY],
}

/// `struct genradix_iter`.
#[repr(C)]
pub struct Iter {
    offset: usize,
    pos: usize,
}

extern "C" {
    fn kfree(p: *const c_void);
    /// Allocate a zeroed node, in generic_radix_tree_helpers.c.
    fn lupos_genradix_alloc_node(gfp: c_uint) -> *mut Node;
}

const fn depth_shift(depth: u32) -> u32 {
    NODE_SHIFT + ARY_SHIFT * depth
}

/// Size (including data) of the genradix with a given depth.
const fn depth_size(depth: u32) -> usize {
    1 << depth_shift(depth)
}

/// Whether a tree of this depth has the byte at `offset`.
const fn covers(depth: u32, offset: usize) -> bool {
    match offset.checked_ilog2() {
        Some(log) => log < depth_shift(depth),
        None => true,
    }
}

/// The node and the depth in a root pointer.
fn split(root: *mut Node) -> (*mut Node, u32) {
    let depth = root.addr() & DEPTH_MASK;
    (root.wrapping_byte_sub(depth), depth as u32)
}

/// The byte at `offset` in a leaf.
fn data(node: *mut Node, offset: usize) -> *mut c_void {
    node.wrapping_byte_add(offset).cast()
}

/// Returns a pointer to the byte at `offset` within `radix`, or null if it is not
/// allocated.
///
/// # Safety
/// `radix` is initialised and nobody frees it.
#[no_mangle]
pub unsafe extern "C" fn __genradix_ptr(radix: *mut Genradix, mut offset: usize) -> *mut c_void {
    // SAFETY: Guaranteed by the caller. Nodes stay until the tree is freed.
    unsafe {
        let (mut n, level) = split((*radix).root.load(Ordering::Acquire));

        if !covers(level, offset) {
            return null_mut();
        }

        for level in (0..level).rev() {
            if n.is_null() {
                break;
            }
            let shift = depth_shift(level);
            n = (*n).children[offset >> shift].load(Ordering::Acquire);
            offset &= (1 << shift) - 1;
        }
        if n.is_null() {
            return null_mut();
        }
        data(n, offset)
    }
}

/// Returns a pointer to the byte at `offset` within `radix`, allocating it if
/// necessary - newly allocated slots are always zeroed out. `preallocated` is null
/// or has a zeroed node to use first.
///
/// # Safety
/// `radix` is initialised, nobody frees it and `preallocated` is null or valid.
#[no_mangle]
pub unsafe extern "C" fn __genradix_ptr_alloc(
    radix: *mut Genradix,
    mut offset: usize,
    preallocated: *mut *mut Node,
    gfp_mask: c_uint,
) -> *mut c_void {
    let mut new_node = null_mut();

    // SAFETY: Guaranteed by the caller. Nodes stay until the tree is freed, and
    // only this function knows new_node until an exchange succeeds.
    unsafe {
        if !preallocated.is_null() {
            new_node = preallocated.replace(null_mut());
        }

        // Increase tree depth if necessary.
        let root = &(*radix).root;
        let mut v = root.load(Ordering::Acquire);
        let (mut n, mut level) = loop {
            let r = v;
            let (n, level) = split(r);

            if !n.is_null() && covers(level, offset) {
                break (n, level);
            }

            if new_node.is_null() {
                new_node = lupos_genradix_alloc_node(gfp_mask);
                if new_node.is_null() {
                    return null_mut();
                }
            }

            (*new_node).children[0].store(n, Ordering::Relaxed);
            let depth = if n.is_null() { 0 } else { level as usize + 1 };
            let new_root = new_node.wrapping_byte_add(depth);

            match root.compare_exchange(r, new_root, Ordering::Release, Ordering::Acquire) {
                Ok(_) => {
                    v = new_root;
                    new_node = null_mut();
                }
                Err(now) => {
                    v = now;
                    (*new_node).children[0].store(null_mut(), Ordering::Relaxed);
                }
            }
        };

        while level > 0 {
            level -= 1;
            let p = &(*n).children[offset >> depth_shift(level)];
            offset &= depth_size(level) - 1;

            n = p.load(Ordering::Acquire);
            if n.is_null() {
                if new_node.is_null() {
                    new_node = lupos_genradix_alloc_node(gfp_mask);
                    if new_node.is_null() {
                        return null_mut();
                    }
                }

                let (release, acquire) = (Ordering::Release, Ordering::Acquire);
                n = match p.compare_exchange(null_mut(), new_node, release, acquire) {
                    Ok(_) => core::mem::replace(&mut new_node, null_mut()),
                    Err(now) => now,
                };
            }
        }

        if !new_node.is_null() {
            kfree(new_node.cast());
        }
        data(n, offset)
    }
}

impl Iter {
    /// Move to `offset`, which starts a node.
    fn set(&mut self, offset: usize, objs_per_page: usize) {
        self.offset = offset;
        self.pos = (offset >> NODE_SHIFT).wrapping_mul(objs_per_page);
    }

    /// The index of the iterator in a node whose children have depth `level`.
    fn index(&self, level: u32) -> usize {
        (self.offset >> depth_shift(level)) & (ARY - 1)
    }
}

/// Returns the first allocated position from the iterator on, or null.
///
/// # Safety
/// `iter` is valid, `radix` is initialised and nobody frees it.
#[no_mangle]
pub unsafe extern "C" fn __genradix_iter_peek(
    iter: *mut Iter,
    radix: *mut Genradix,
    objs_per_page: usize,
) -> *mut c_void {
    // SAFETY: Guaranteed by the caller. Nodes stay until the tree is freed.
    unsafe {
        let iter = &mut *iter;

        if iter.offset == usize::MAX {
            return null_mut();
        }

        'restart: loop {
            let r = (*radix).root.load(Ordering::Acquire);
            if r.is_null() {
                return null_mut();
            }

            let (mut n, mut level) = split(r);
            if !covers(level, iter.offset) {
                return null_mut();
            }

            while level > 0 {
                level -= 1;

                let mut i = iter.index(level);
                n = loop {
                    let child = (*n).children[i].load(Ordering::Acquire);
                    if !child.is_null() {
                        break child;
                    }

                    let objs_per_ptr = depth_size(level);
                    let Some(next) = iter.offset.checked_add(objs_per_ptr) else {
                        iter.offset = usize::MAX;
                        iter.pos = usize::MAX;
                        return null_mut();
                    };

                    i += 1;
                    iter.set(next & !(objs_per_ptr - 1), objs_per_page);
                    if i == ARY {
                        continue 'restart;
                    }
                };
            }

            return data(n, iter.offset & (NODE_SIZE - 1));
        }
    }
}

/// Returns the last allocated position up to the iterator, or null.
///
/// # Safety
/// `iter` is valid, `radix` is initialised and nobody frees it.
#[no_mangle]
pub unsafe extern "C" fn __genradix_iter_peek_prev(
    iter: *mut Iter,
    radix: *mut Genradix,
    objs_per_page: usize,
    obj_size_plus_page_remainder: usize,
) -> *mut c_void {
    // SAFETY: Guaranteed by the caller. Nodes stay until the tree is freed.
    unsafe {
        let iter = &mut *iter;

        if iter.offset == usize::MAX {
            return null_mut();
        }

        'restart: loop {
            let r = (*radix).root.load(Ordering::Acquire);
            if r.is_null() {
                return null_mut();
            }

            let (mut n, mut level) = split(r);
            // Move to the last object before a position.
            let last_before = |iter: &mut Iter| {
                iter.offset = iter.offset.wrapping_sub(obj_size_plus_page_remainder);
                iter.pos = iter.pos.wrapping_sub(1);
            };

            if !covers(level, iter.offset) {
                iter.set(depth_size(level), objs_per_page);
                last_before(iter);
            }

            while level > 0 {
                level -= 1;

                let mut i = iter.index(level);
                n = loop {
                    let child = (*n).children[i].load(Ordering::Acquire);
                    if !child.is_null() {
                        break child;
                    }

                    iter.set(iter.offset & !(depth_size(level) - 1), objs_per_page);
                    if iter.offset == 0 {
                        return null_mut();
                    }
                    last_before(iter);

                    if i == 0 {
                        continue 'restart;
                    }
                    i -= 1;
                };
            }

            return data(n, iter.offset & (NODE_SIZE - 1));
        }
    }
}

/// # Safety
/// The caller has the only access to the node and all below it.
unsafe fn free_recurse(n: *mut Node, level: u32) {
    // SAFETY: Guaranteed by the caller. The depth is at most MAX_DEPTH.
    unsafe {
        if level > 0 {
            for child in &(*n).children {
                let child = child.load(Ordering::Relaxed);
                if !child.is_null() {
                    free_recurse(child, level - 1);
                }
            }
        }
        kfree(n.cast());
    }
}

/// Allocate all nodes for `size` bytes.
///
/// # Safety
/// As for __genradix_ptr_alloc().
#[no_mangle]
pub unsafe extern "C" fn __genradix_prealloc(
    radix: *mut Genradix,
    size: usize,
    gfp_mask: c_uint,
) -> c_int {
    for offset in (0..size).step_by(NODE_SIZE) {
        // SAFETY: Guaranteed by the caller.
        if unsafe { __genradix_ptr_alloc(radix, offset, null_mut(), gfp_mask) }.is_null() {
            return -ENOMEM;
        }
    }
    0
}

/// # Safety
/// Nobody uses the data of `radix`.
#[no_mangle]
pub unsafe extern "C" fn __genradix_free(radix: *mut Genradix) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let (n, level) = split((*radix).root.swap(null_mut(), Ordering::AcqRel));
        free_recurse(n, level);
    }
}
