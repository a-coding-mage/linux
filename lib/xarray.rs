// SPDX-License-Identifier: GPL-2.0+
/*
 * XArray implementation
 * Copyright (c) 2017-2018 Microsoft Corporation
 * Copyright (c) 2018-2020 Oracle
 * Author: Matthew Wilcox <willy@infradead.org>
 */

// Coding conventions in this file:
//
// `xa` is used to refer to the entire xarray.
// `xas` is the 'xarray operation state'.
// `index` is the index of the entry being operated on
// `mark` is a small number indicating one of the mark bits.
// `node` refers to a node; usually the primary one being operated on by
// this function.
// `offset` is the index into the slots array inside a node.
// `parent` refers to the node closer to the head than `node`.
// `entry` refers to something stored in a slot in the xarray

use core::ffi::{c_int, c_uint, c_ulong, c_void};
use core::ptr::null_mut;
use core::sync::atomic::{AtomicPtr, Ordering::Release};

use crate::layout::{
    xarray, ___GFP_ACCOUNT_BIT, ___GFP_DIRECT_RECLAIM_BIT, ___GFP_KSWAPD_RECLAIM_BIT,
    ___GFP_LAST_BIT, ___GFP_NOWARN_BIT,
};
use crate::state::{
    error_of, is_value, mk_error, mk_internal, XaState, BOUNDS, FREE_MARK, RESTART, RETRY, ZERO,
};
use crate::tree::{deref, is_internal, Node, MAP_SHIFT, MAP_SIZE, MAX_TAGS};
#[cfg(CONFIG_XARRAY_MULTI)]
use crate::warn::warn_on;
use crate::warn::warn_on_once;

type Gfp = c_uint;
type Slot = *mut *mut c_void;
/// `xa_update_node_t`.
type Update = Option<unsafe extern "C" fn(*mut Node)>;

const ENOMEM: c_int = 12;
const EBUSY: c_int = 16;
const EINVAL: c_int = 22;

const GFP_DIRECT_RECLAIM: Gfp = 1 << ___GFP_DIRECT_RECLAIM_BIT;
const GFP_ACCOUNT: Gfp = 1 << ___GFP_ACCOUNT_BIT;
const GFP_NOWAIT: Gfp = 1 << ___GFP_KSWAPD_RECLAIM_BIT | 1 << ___GFP_NOWARN_BIT;

/// `XA_FLAGS_TRACK_FREE`.
const TRACK_FREE: Gfp = 4;
/// `XA_FLAGS_ZERO_BUSY`.
const ZERO_BUSY: Gfp = 8;
/// `XA_FLAGS_ALLOC_WRAPPED`.
const ALLOC_WRAPPED: Gfp = 16;
/// `XA_FLAGS_ACCOUNT`.
const ACCOUNT: Gfp = 32;

/// `XA_CHUNK_SHIFT`.
const SHIFT: c_uint = MAP_SHIFT;
/// `XA_CHUNK_SIZE`.
const SIZE: usize = MAP_SIZE;
/// `XA_CHUNK_MASK`.
const MASK: usize = SIZE - 1;
/// `XA_MAX_MARKS`.
const MAX_MARKS: c_uint = MAX_TAGS as c_uint;
/// The marks of all slots in the word of a node. The other bits have no meaning, and
/// may be set.
const ALL_MARKS: usize = !0 >> (usize::BITS as usize - SIZE);

const MULTI: bool = cfg!(CONFIG_XARRAY_MULTI);

/// `XA_RCU_FREE`.
const RCU_FREE: *mut xarray = 1 as *mut xarray;
/// `XA_ERROR(-ENOMEM)`.
const NO_MEMORY: *mut Node = mk_error(-ENOMEM).cast();

/// `struct xa_limit`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Limit {
    max: u32,
    min: u32,
}

extern "C" {
    fn radix_tree_node_rcu_free(head: *mut c_void);
    fn call_rcu(head: *mut c_void, func: unsafe extern "C" fn(*mut c_void));

    // The slab, the lock and RCU, in xarray_helpers.c. The type of the lock is in the
    // low two bits of the flags of the array.
    fn lupos_xa_node_alloc(lru: *mut c_void, gfp: Gfp) -> *mut Node;
    fn lupos_xa_lock(xa: *mut xarray, lock_type: c_uint);
    fn lupos_xa_unlock(xa: *mut xarray, lock_type: c_uint);
    fn lupos_xa_lock_irqsave(xa: *mut xarray) -> c_ulong;
    fn lupos_xa_unlock_irqrestore(xa: *mut xarray, flags: c_ulong);
    fn lupos_xa_rcu_read_lock();
    fn lupos_xa_rcu_read_unlock();
}

/// `xa_is_node()`.
#[inline(always)]
fn is_node(entry: *mut c_void) -> bool {
    is_internal(entry) && entry as usize > 4096
}

/// `xa_to_node()`.
#[inline(always)]
fn to_node(entry: *mut c_void) -> *mut Node {
    entry.wrapping_byte_sub(2).cast()
}

/// `xa_mk_node()`.
#[inline(always)]
fn mk_node(node: *mut Node) -> *mut c_void {
    (node as usize | 2) as *mut c_void
}

/// `xa_is_sibling()`.
#[inline(always)]
fn is_sibling(entry: *mut c_void) -> bool {
    MULTI && is_internal(entry) && (entry as usize) < mk_internal(SIZE - 1) as usize
}

/// `xa_to_sibling()`.
#[inline(always)]
fn to_sibling(entry: *mut c_void) -> c_uint {
    (entry as usize >> 2) as c_uint
}

/// `xa_is_advanced()`: only allowed for users of the advanced interface.
fn is_advanced(entry: *mut c_void) -> bool {
    is_internal(entry) && entry as usize <= RETRY as usize
}

/// `xa_zero_to_null()`.
#[inline(always)]
fn zero_to_null(entry: *mut c_void) -> *mut c_void {
    if entry == ZERO {
        null_mut()
    } else {
        entry
    }
}

/// `XA_FLAGS_MARK()`.
fn mark_flag(mark: c_uint) -> Gfp {
    (1u32 << ___GFP_LAST_BIT).wrapping_shl(mark)
}

/// A word with the bit of this slot.
fn bit(offset: c_uint) -> usize {
    1usize.wrapping_shl(offset)
}

/// The operations on the array.
///
/// # Safety
/// `xa` is valid, and the caller holds the lock to change it.
#[inline(always)]
unsafe fn has_flag(xa: *const xarray, flag: Gfp) -> bool {
    // SAFETY: Guaranteed by the caller.
    unsafe { (*xa).xa_flags & flag != 0 }
}

/// `xa_marked()`.
unsafe fn marked(xa: *const xarray, mark: c_uint) -> bool {
    // SAFETY: Guaranteed by the caller.
    unsafe { has_flag(xa, mark_flag(mark)) }
}

/// `xa_mark_set()`.
unsafe fn mark_set(xa: *mut xarray, mark: c_uint) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if !marked(xa, mark) {
            (*xa).xa_flags |= mark_flag(mark);
        }
    }
}

/// `xa_mark_clear()`.
unsafe fn mark_clear(xa: *mut xarray, mark: c_uint) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if marked(xa, mark) {
            (*xa).xa_flags &= !mark_flag(mark);
        }
    }
}

/// `xa_head()`.
#[inline(always)]
unsafe fn head(xa: *const xarray) -> *mut c_void {
    // SAFETY: Guaranteed by the caller.
    unsafe { deref(&raw const (*xa).xa_head) }
}

/// `rcu_assign_pointer()`.
///
/// # Safety
/// `slot` is valid and the caller holds the lock.
#[inline(always)]
unsafe fn assign(slot: Slot, entry: *mut c_void) {
    // SAFETY: Guaranteed by the caller.
    unsafe { AtomicPtr::from_ptr(slot) }.store(entry, Release);
}

/// The operations on a node.
///
/// # Safety
/// For each function, the node is valid, the offset is less than `SIZE` and the mark
/// less than `MAX_MARKS`. The caller holds the lock if the function writes. Readers may
/// run concurrently under RCU.
impl Node {
    #[inline(always)]
    unsafe fn slot(this: *mut Node, offset: c_uint) -> Slot {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            (&raw mut (*this).slots)
                .cast::<*mut c_void>()
                .add(offset as usize)
        }
    }

    /// `xa_entry()`.
    #[inline(always)]
    unsafe fn entry(this: *mut Node, offset: c_uint) -> *mut c_void {
        // SAFETY: Guaranteed by the caller.
        unsafe { deref(Node::slot(this, offset)) }
    }

    /// `RCU_INIT_POINTER()`.
    unsafe fn init_slot(this: *mut Node, offset: c_uint, entry: *mut c_void) {
        // SAFETY: Guaranteed by the caller.
        unsafe { Node::slot(this, offset).write_volatile(entry) };
    }

    /// `xa_parent()`.
    #[inline(always)]
    unsafe fn parent(this: *const Node) -> *mut Node {
        // SAFETY: Guaranteed by the caller.
        unsafe { (&raw const (*this).parent).read_volatile() }
    }

    /// `node_marks()`.
    #[inline(always)]
    unsafe fn marks(this: *mut Node, mark: c_uint) -> *mut usize {
        // SAFETY: Guaranteed by the caller.
        unsafe { (&raw mut (*this).tags).cast::<usize>().add(mark as usize) }
    }

    /// `node_get_mark()`.
    unsafe fn get_mark(this: *mut Node, offset: c_uint, mark: c_uint) -> bool {
        // SAFETY: Guaranteed by the caller.
        unsafe { Node::marks(this, mark).read_volatile() & bit(offset) != 0 }
    }

    /// `node_set_mark()`: returns true if the bit was set.
    unsafe fn set_mark(this: *mut Node, offset: c_uint, mark: c_uint) -> bool {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            let marks = Node::marks(this, mark);
            let old = *marks;
            *marks = old | bit(offset);
            old & bit(offset) != 0
        }
    }

    /// `node_clear_mark()`: returns true if the bit was set.
    unsafe fn clear_mark(this: *mut Node, offset: c_uint, mark: c_uint) -> bool {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            let marks = Node::marks(this, mark);
            let old = *marks;
            *marks = old & !bit(offset);
            old & bit(offset) != 0
        }
    }

    /// `node_any_mark()`.
    unsafe fn any_mark(this: *mut Node, mark: c_uint) -> bool {
        // SAFETY: Guaranteed by the caller.
        unsafe { *Node::marks(this, mark) & ALL_MARKS != 0 }
    }

    /// `node_mark_all()`.
    unsafe fn mark_all(this: *mut Node, mark: c_uint) {
        // SAFETY: Guaranteed by the caller.
        unsafe { *Node::marks(this, mark) = !0 };
    }

    /// `xa_node_free()`.
    unsafe fn free(this: *mut Node) {
        // SAFETY: Guaranteed by the caller. Nothing uses the list any more, so its
        // words become the `struct rcu_head`.
        unsafe {
            (*this).array = RCU_FREE;
            call_rcu(
                (&raw mut (*this).private_list).cast(),
                radix_tree_node_rcu_free,
            );
        }
    }
}

/// `max_index()`: the maximum index that can be contained in the array without
/// expanding it.
///
/// # Safety
/// `entry` is the head of an array.
unsafe fn max_index(entry: *mut c_void) -> usize {
    if !is_node(entry) {
        return 0;
    }
    // SAFETY: Guaranteed by the caller.
    let shift = unsafe { (*to_node(entry)).shift };
    SIZE.wrapping_shl(shift.into()).wrapping_sub(1)
}

/// `get_offset()`: extracts the offset within this node from the index.
///
/// # Safety
/// `node` is a valid node.
#[inline(always)]
unsafe fn get_offset(index: usize, node: *const Node) -> c_uint {
    // SAFETY: Guaranteed by the caller.
    let shift = unsafe { (*node).shift };
    (index.wrapping_shr(shift.into()) & MASK) as c_uint
}

/// The operations on a state.
///
/// # Safety
/// For each function, the state is that of a valid array, and the node in it is valid.
/// The caller holds the lock if the function changes the array, else the lock or the
/// RCU read lock.
impl XaState {
    /// `xas_invalid()`.
    #[inline(always)]
    fn is_invalid(&self) -> bool {
        self.node as usize & 3 != 0
    }

    /// `xas_not_node()`.
    #[inline(always)]
    fn is_not_node(&self) -> bool {
        self.is_invalid() || self.node.is_null()
    }

    /// `xas_top()`: true if the node represents head-of-tree, RESTART or BOUNDS.
    #[inline(always)]
    fn is_top(&self) -> bool {
        self.node as usize <= RESTART as usize
    }

    /// `xas_set_err()`.
    fn set_error(&mut self, error: c_int) {
        self.node = mk_error(error).cast();
    }

    /// `set_bounds()`.
    #[inline(always)]
    fn set_bounds(&mut self) -> *mut c_void {
        self.node = BOUNDS;
        null_mut()
    }

    /// `xas_retry()`: whether to look again, because this entry has no meaning to the
    /// user.
    #[inline(always)]
    fn retry(&mut self, entry: *mut c_void) -> bool {
        if entry == ZERO {
            return true;
        }
        if entry != RETRY {
            return false;
        }
        self.node = RESTART;
        true
    }

    /// `xas_result()`.
    fn result(&self, entry: *mut c_void) -> *mut c_void {
        if self.error() != 0 {
            return self.node.cast();
        }
        entry
    }

    /// `xa_entry()` for the current slot.
    #[inline(always)]
    unsafe fn entry(&self) -> *mut c_void {
        // SAFETY: Guaranteed by the caller.
        unsafe { Node::entry(self.node, self.offset.into()) }
    }

    /// `xas_set_offset()`.
    #[inline(always)]
    unsafe fn set_offset(&mut self) {
        // SAFETY: Guaranteed by the caller.
        self.offset = unsafe { get_offset(self.index, self.node) } as u8;
    }

    /// `xas_move_index()`: move the index either forwards (find) or backwards (sibling
    /// slot).
    #[inline(always)]
    unsafe fn move_index(&mut self, offset: c_uint) {
        // SAFETY: Guaranteed by the caller.
        let shift = c_uint::from(unsafe { (*self.node).shift });
        self.index &= (!MASK).wrapping_shl(shift);
        self.index = self
            .index
            .wrapping_add((offset as usize).wrapping_shl(shift));
    }

    /// `xas_next_offset()`.
    #[inline(always)]
    unsafe fn next_offset(&mut self) {
        self.offset = self.offset.wrapping_add(1);
        // SAFETY: Guaranteed by the caller.
        unsafe { self.move_index(self.offset.into()) };
    }

    /// `xas_squash_marks()`: merge all marks to the first entry.
    ///
    /// Set a mark on the first entry if any entry has it set. Clear marks on
    /// all sibling entries.
    unsafe fn squash_marks(&self) {
        let siblings = (!0usize)
            .wrapping_shr(usize::BITS - c_uint::from(self.sibs))
            .wrapping_shl(c_uint::from(self.offset) + 1);

        for mark in 0..MAX_MARKS {
            // SAFETY: Guaranteed by the caller.
            unsafe {
                let marks = Node::marks(self.node, mark);
                if *marks & siblings != 0 {
                    *marks = (*marks | bit(self.offset.into())) & !siblings;
                }
            }
        }
    }

    /// `xas_reload()`: read the current entry again.
    #[inline(always)]
    unsafe fn reload(&self) -> *mut c_void {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            if self.node.is_null() {
                return head(self.xa);
            }
            if !MULTI {
                return self.entry();
            }
            let entry = Node::entry(self.node, get_offset(self.index, self.node));
            if !is_sibling(entry) {
                return entry;
            }
            Node::entry(self.node, to_sibling(entry))
        }
    }

    /// `xas_start()`.
    ///
    /// Starts a walk. If the state is already valid, we assume that it's on
    /// the right path and just return where we've got to. If we're in an
    /// error state, return NULL. If the index is outside the current scope
    /// of the xarray, return NULL without changing the node. Otherwise
    /// set the node to NULL and return the current head of the array.
    #[inline(always)]
    unsafe fn start(&mut self) -> *mut c_void {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            if !self.is_invalid() {
                return self.reload();
            }
            if self.error() != 0 {
                return null_mut();
            }

            let entry = head(self.xa);
            let above = if is_node(entry) {
                self.index.wrapping_shr((*to_node(entry)).shift.into()) > MASK
            } else {
                self.index != 0
            };
            if above {
                return self.set_bounds();
            }

            self.node = null_mut();
            entry
        }
    }

    /// `xas_descend()`.
    #[inline(always)]
    unsafe fn descend(&mut self, node: *mut Node) -> *mut c_void {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            let mut offset = get_offset(self.index, node);
            let mut entry = Node::entry(node, offset);

            self.node = node;
            while is_sibling(entry) {
                offset = to_sibling(entry);
                entry = Node::entry(node, offset);
                if (*node).shift != 0 && is_node(entry) {
                    entry = RETRY;
                }
            }

            self.offset = offset as u8;
            entry
        }
    }

    /// `xas_load()`.
    #[inline(always)]
    unsafe fn load(&mut self) -> *mut c_void {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            let mut entry = self.start();

            while is_node(entry) {
                let node = to_node(entry);

                if self.shift > (*node).shift {
                    break;
                }
                entry = self.descend(node);
                if (*node).shift == 0 {
                    break;
                }
            }
            entry
        }
    }

    /// The allocation flags with `__GFP_ACCOUNT` if the array wants that.
    unsafe fn gfp(&self, gfp: Gfp) -> Gfp {
        // SAFETY: Guaranteed by the caller.
        if unsafe { has_flag(self.xa, ACCOUNT) } {
            gfp | GFP_ACCOUNT
        } else {
            gfp
        }
    }

    /// `xas_nomem()` once the node was allocated.
    unsafe fn take_node(&mut self) -> bool {
        if self.alloc.is_null() {
            return false;
        }
        // SAFETY: The node is new.
        unsafe { (*self.alloc).parent = null_mut() };
        self.node = RESTART;
        true
    }

    /// `__xas_nomem()`: drop locks and allocate memory if needed.
    ///
    /// Return: true if memory was needed, and was successfully allocated.
    unsafe fn nomem_locked(&mut self, gfp: Gfp) -> bool {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            if self.node != NO_MEMORY {
                xas_destroy(self);
                return false;
            }
            let lock_type = (*self.xa).xa_flags & 3;
            let gfp = self.gfp(gfp);
            // gfpflags_allow_blocking()
            if gfp & GFP_DIRECT_RECLAIM != 0 {
                lupos_xa_unlock(self.xa, lock_type);
                self.alloc = lupos_xa_node_alloc(self.lru, gfp);
                lupos_xa_lock(self.xa, lock_type);
            } else {
                self.alloc = lupos_xa_node_alloc(self.lru, gfp);
            }
            self.take_node()
        }
    }

    /// `xas_update()`.
    #[inline(always)]
    unsafe fn updated(&self, node: *mut Node) {
        if let Some(update) = self.update {
            // SAFETY: Guaranteed by the caller.
            unsafe { update(node) };
        }
    }

    /// `xas_alloc()`: a new node below the current slot.
    unsafe fn new_node(&mut self, shift: c_uint) -> *mut Node {
        if self.is_invalid() {
            return null_mut();
        }

        // SAFETY: Guaranteed by the caller. The new node is only used here.
        unsafe {
            let parent = self.node;
            let mut node = self.alloc;
            if !node.is_null() {
                self.alloc = null_mut();
            } else {
                node = lupos_xa_node_alloc(self.lru, self.gfp(GFP_NOWAIT));
                if node.is_null() {
                    self.set_error(-ENOMEM);
                    return null_mut();
                }
            }

            if !parent.is_null() {
                (*node).offset = self.offset;
                (*parent).count = (*parent).count.wrapping_add(1);
                self.updated(parent);
            }
            (*node).shift = shift as u8;
            (*node).count = 0;
            (*node).nr_values = 0;
            (&raw mut (*node).parent).write_volatile(parent);
            (*node).array = self.xa;
            node
        }
    }

    /// `xas_size()`: the number of indices covered by a state.
    fn size(&self) -> usize {
        (usize::from(self.sibs) + 1).wrapping_shl(self.shift.into())
    }

    /// `xas_max()`.
    ///
    /// Use this to calculate the maximum index that will need to be created
    /// in order to add the entry described by the state. Because we cannot store a
    /// multi-index entry at index 0, the calculation is a little more complex
    /// than you might expect.
    fn max(&self) -> usize {
        let mut max = self.index;

        if MULTI && (self.shift != 0 || self.sibs != 0) {
            let mask = self.size().wrapping_sub(1);
            max |= mask;
            if mask == max {
                max = max.wrapping_add(1);
            }
        }
        max
    }

    /// `xas_shrink()`.
    unsafe fn shrink(&mut self) {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            let xa = self.xa;
            let mut node = self.node;

            loop {
                if (*node).count != 1 {
                    break;
                }
                let mut entry = Node::entry(node, 0);
                if entry.is_null() {
                    break;
                }
                if !is_node(entry) && (*node).shift != 0 {
                    break;
                }
                if has_flag(xa, ZERO_BUSY) {
                    entry = zero_to_null(entry);
                }
                self.node = BOUNDS;

                (&raw mut (*xa).xa_head).write_volatile(entry);
                if has_flag(xa, TRACK_FREE) && !Node::get_mark(node, 0, FREE_MARK) {
                    mark_clear(xa, FREE_MARK);
                }

                (*node).count = 0;
                (*node).nr_values = 0;
                if !is_node(entry) {
                    Node::init_slot(node, 0, RETRY);
                }
                self.updated(node);
                if is_node(entry) {
                    (*to_node(entry)).parent = null_mut();
                }
                Node::free(node);
                if !is_node(entry) {
                    break;
                }
                node = to_node(entry);
            }
        }
    }

    /// `xas_delete_node()`: attempt to delete the node.
    ///
    /// This will fail if the node has a non-zero reference count.
    unsafe fn delete_node(&mut self) {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            let mut node = self.node;

            while (*node).count == 0 {
                let parent = (*node).parent;
                self.node = parent;
                self.offset = (*node).offset;
                Node::free(node);

                if parent.is_null() {
                    (&raw mut (*self.xa).xa_head).write_volatile(null_mut());
                    self.node = BOUNDS;
                    return;
                }

                Node::init_slot(parent, self.offset.into(), null_mut());
                (*parent).count = (*parent).count.wrapping_sub(1);
                node = parent;
                self.updated(node);
            }

            if (*node).parent.is_null() {
                self.shrink();
            }
        }
    }

    /// `xas_free_nodes()`: free this node and all nodes that it references.
    ///
    /// This node has been removed from the tree. We must now free it and all
    /// of its subnodes. There may be RCU walkers with references into the tree,
    /// so we must replace all entries with retry markers.
    unsafe fn free_nodes(&self, top: *mut Node) {
        let mut offset = 0;
        let mut node = top;

        // SAFETY: Guaranteed by the caller. A node is only freed once the walk has left
        // it.
        unsafe {
            loop {
                let entry = Node::entry(node, offset);

                if (*node).shift != 0 && is_node(entry) {
                    node = to_node(entry);
                    offset = 0;
                    continue;
                }
                if !entry.is_null() {
                    Node::init_slot(node, offset, RETRY);
                }
                offset += 1;
                while offset as usize == SIZE {
                    let parent = (*node).parent;
                    offset = c_uint::from((*node).offset) + 1;
                    (*node).count = 0;
                    (*node).nr_values = 0;
                    self.updated(node);
                    Node::free(node);
                    if node == top {
                        return;
                    }
                    node = parent;
                }
            }
        }
    }

    /// `xas_expand()` adds nodes to the head of the tree until it has reached
    /// sufficient height to be able to contain the index. Returns the shift above the
    /// top, or nothing if the state has an error.
    unsafe fn expand(&mut self, mut head: *mut c_void) -> Option<c_uint> {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            let xa = self.xa;
            let mut node = null_mut();
            let mut shift = 0;
            let max = self.max();

            if head.is_null() {
                if max == 0 {
                    return Some(0);
                }
                while max >> shift >= SIZE {
                    shift += SHIFT;
                }
                return Some(shift + SHIFT);
            } else if is_node(head) {
                node = to_node(head);
                shift = c_uint::from((*node).shift) + SHIFT;
            }
            self.node = null_mut();

            while max > max_index(head) {
                node = self.new_node(shift);
                if node.is_null() {
                    return None;
                }

                (*node).count = 1;
                if is_value(head) {
                    (*node).nr_values = 1;
                }
                Node::init_slot(node, 0, head);

                // Propagate the aggregated mark info to the new child
                for mark in 0..MAX_MARKS {
                    if has_flag(xa, TRACK_FREE) && mark == FREE_MARK {
                        Node::mark_all(node, FREE_MARK);
                        if !marked(xa, FREE_MARK) {
                            Node::clear_mark(node, 0, FREE_MARK);
                            mark_set(xa, FREE_MARK);
                        }
                    } else if marked(xa, mark) {
                        Node::set_mark(node, 0, mark);
                    }
                }

                // Now that the new node is fully initialised, we can add
                // it to the tree
                if is_node(head) {
                    let child = to_node(head);
                    (*child).offset = 0;
                    AtomicPtr::from_ptr(&raw mut (*child).parent).store(node, Release);
                }
                head = mk_node(node);
                assign(&raw mut (*xa).xa_head, head);
                self.updated(node);

                shift += SHIFT;
            }

            self.node = node;
            Some(shift)
        }
    }

    /// `xas_create()`: create a slot to store an entry in.
    ///
    /// `allow_root` is true if we can store the entry in the root directly.
    ///
    /// Return: If the slot already existed, returns the contents of this slot.
    /// If the slot was newly created, returns NULL. If it failed to create the
    /// slot, returns NULL and indicates the error in the state.
    unsafe fn create(&mut self, allow_root: bool) -> *mut c_void {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            let xa = self.xa;
            let order = c_uint::from(self.shift);
            let mut entry;
            let mut slot;
            let mut shift;

            if self.is_top() {
                let mut top = head(xa);
                self.node = null_mut();
                if top.is_null() && has_flag(xa, ZERO_BUSY) {
                    top = ZERO;
                }
                shift = match self.expand(top) {
                    Some(shift) => shift,
                    None => return null_mut(),
                };
                if shift == 0 && !allow_root {
                    shift = SHIFT;
                }
                entry = head(xa);
                slot = &raw mut (*xa).xa_head;
            } else if self.error() != 0 {
                return null_mut();
            } else {
                shift = (*self.node).shift.into();
                entry = self.entry();
                slot = Node::slot(self.node, self.offset.into());
            }

            while shift > order {
                shift -= SHIFT;
                let node;
                if entry.is_null() {
                    node = self.new_node(shift);
                    if node.is_null() {
                        break;
                    }
                    if has_flag(xa, TRACK_FREE) {
                        Node::mark_all(node, FREE_MARK);
                    }
                    assign(slot, mk_node(node));
                } else if is_node(entry) {
                    node = to_node(entry);
                } else {
                    break;
                }
                entry = self.descend(node);
                slot = Node::slot(node, self.offset.into());
            }
            entry
        }
    }

    /// `update_node()`.
    unsafe fn update_node(&mut self, node: *mut Node, count: c_int, values: c_int) {
        if node.is_null() || (count == 0 && values == 0) {
            return;
        }

        // SAFETY: Guaranteed by the caller.
        unsafe {
            (*node).count = (*node).count.wrapping_add(count as u8);
            (*node).nr_values = (*node).nr_values.wrapping_add(values as u8);
            self.updated(node);
            if count < 0 {
                self.delete_node();
            }
        }
    }

    /// `xas_store()`.
    #[inline(always)]
    unsafe fn store(&mut self, mut entry: *mut c_void) -> *mut c_void {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            let value = is_value(entry);
            let mut first = if !entry.is_null() {
                self.create(!is_node(entry) && entry != ZERO)
            } else {
                self.load()
            };

            if self.is_invalid() {
                return first;
            }
            let node = self.node;
            if !node.is_null() && self.shift < (*node).shift {
                self.sibs = 0;
            }
            if first == entry && self.sibs == 0 {
                return first;
            }

            let mut slot = &raw mut (*self.xa).xa_head;
            let mut next = first;
            let mut offset = c_uint::from(self.offset);
            let max = offset + c_uint::from(self.sibs);
            let mut count = 0;
            let mut values = 0;
            if !node.is_null() {
                slot = Node::slot(node, offset);
                if self.sibs != 0 {
                    self.squash_marks();
                }
            }
            if entry.is_null() {
                self.init_marks();
            }

            loop {
                // Must clear the marks before setting the entry to NULL,
                // otherwise xas_for_each_marked may find a NULL entry and
                // stop early. rcu_assign_pointer contains a release barrier
                // so the mark clearing will appear to happen before the
                // entry is set to NULL.
                assign(slot, entry);
                if is_node(next) && (node.is_null() || (*node).shift != 0) {
                    self.free_nodes(to_node(next));
                }
                if node.is_null() {
                    break;
                }
                count += c_int::from(next.is_null()) - c_int::from(entry.is_null());
                values += c_int::from(!is_value(first)) - c_int::from(!value);
                if !entry.is_null() {
                    if offset == max {
                        break;
                    }
                    if !is_sibling(entry) {
                        // xa_mk_sibling()
                        entry = mk_internal(self.offset.into());
                    }
                } else if offset as usize == MASK {
                    break;
                }
                offset += 1;
                next = Node::entry(node, offset);
                if !is_sibling(next) {
                    if entry.is_null() && offset > max {
                        break;
                    }
                    first = next;
                }
                slot = slot.add(1);
            }

            self.update_node(node, count, values);
            first
        }
    }

    /// `xas_set_mark()`.
    unsafe fn set_mark(&self, mark: c_uint) {
        if self.is_invalid() {
            return;
        }

        // SAFETY: Guaranteed by the caller.
        unsafe {
            let mut node = self.node;
            let mut offset = c_uint::from(self.offset);
            while !node.is_null() {
                if Node::set_mark(node, offset, mark) {
                    return;
                }
                offset = (*node).offset.into();
                node = (*node).parent;
            }
            mark_set(self.xa, mark);
        }
    }

    /// `xas_clear_mark()`.
    unsafe fn clear_mark(&self, mark: c_uint) {
        if self.is_invalid() {
            return;
        }

        // SAFETY: Guaranteed by the caller.
        unsafe {
            let mut node = self.node;
            let mut offset = c_uint::from(self.offset);
            while !node.is_null() {
                if !Node::clear_mark(node, offset, mark) || Node::any_mark(node, mark) {
                    return;
                }
                offset = (*node).offset.into();
                node = (*node).parent;
            }
            mark_clear(self.xa, mark);
        }
    }

    /// `xas_init_marks()`.
    unsafe fn init_marks(&self) {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            for mark in 0..MAX_MARKS {
                if mark == FREE_MARK && has_flag(self.xa, TRACK_FREE) {
                    self.set_mark(mark);
                } else {
                    self.clear_mark(mark);
                }
            }
        }
    }

    /// `xas_find_chunk()`: the next marked offset in the node, or `SIZE`.
    #[inline(always)]
    unsafe fn find_chunk(&self, advance: bool, mark: c_uint) -> c_uint {
        let offset = c_uint::from(self.offset) + c_uint::from(advance);
        if (offset as usize) < SIZE {
            // SAFETY: Guaranteed by the caller.
            let marks = unsafe { Node::marks(self.node, mark).read_volatile() };
            let marks = marks & ALL_MARKS & (!0usize).wrapping_shl(offset);
            if marks != 0 {
                return marks.trailing_zeros();
            }
        }
        SIZE as c_uint
    }

    /// Go up to the slot after this node.
    #[inline(always)]
    unsafe fn leave_node(&mut self) {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            self.offset = (*self.node).offset.wrapping_add(1);
            self.node = Node::parent(self.node);
        }
    }

    /// `xas_find()`.
    unsafe fn find(&mut self, max: usize) -> *mut c_void {
        if self.error() != 0 || self.node == BOUNDS {
            return null_mut();
        }
        if self.index > max {
            return self.set_bounds();
        }

        // SAFETY: Guaranteed by the caller.
        unsafe {
            if self.node.is_null() {
                self.index = 1;
                return self.set_bounds();
            } else if self.node == RESTART {
                let entry = self.load();
                if !entry.is_null() || self.is_not_node() {
                    return entry;
                }
            } else if c_uint::from(self.offset) != get_offset(self.index, self.node) {
                self.offset = if (*self.node).shift == 0 {
                    ((self.index.wrapping_sub(1) & MASK) + 1) as u8
                } else {
                    get_offset(self.index, self.node) as u8
                };
            }

            self.next_offset();

            while !self.node.is_null() && self.index <= max {
                if usize::from(self.offset) == SIZE {
                    self.leave_node();
                    continue;
                }

                let entry = self.entry();
                if is_node(entry) {
                    self.node = to_node(entry);
                    self.offset = 0;
                    continue;
                }
                if !entry.is_null() && !is_sibling(entry) {
                    return entry;
                }

                self.next_offset();
            }

            if self.node.is_null() {
                self.node = BOUNDS;
            }
            null_mut()
        }
    }

    /// `xas_find_marked()`.
    unsafe fn find_marked(&mut self, max: usize, mark: c_uint) -> *mut c_void {
        if self.error() != 0 {
            return null_mut();
        }

        // SAFETY: Guaranteed by the caller.
        unsafe {
            'max: {
                if self.index > max {
                    break 'max;
                }

                'out: {
                    let mut advance = true;

                    if self.node.is_null() {
                        self.index = 1;
                        break 'out;
                    } else if self.is_top() {
                        advance = false;
                        let entry = head(self.xa);
                        self.node = null_mut();
                        if self.index > max_index(entry) {
                            break 'out;
                        }
                        if !is_node(entry) {
                            if marked(self.xa, mark) {
                                return entry;
                            }
                            self.index = 1;
                            break 'out;
                        }
                        self.node = to_node(entry);
                        self.offset = self.index.wrapping_shr((*self.node).shift.into()) as u8;
                    }

                    while self.index <= max {
                        if usize::from(self.offset) == SIZE {
                            self.leave_node();
                            if self.node.is_null() {
                                break;
                            }
                            advance = false;
                            continue;
                        }

                        if !advance {
                            let entry = self.entry();
                            if is_sibling(entry) {
                                self.offset = to_sibling(entry) as u8;
                                self.move_index(self.offset.into());
                            }
                        }

                        let offset = self.find_chunk(advance, mark);
                        if offset > c_uint::from(self.offset) {
                            advance = false;
                            self.move_index(offset);
                            // Mind the wrap
                            if self.index.wrapping_sub(1) >= max {
                                break 'max;
                            }
                            self.offset = offset as u8;
                            if offset as usize == SIZE {
                                continue;
                            }
                        }

                        let entry = self.entry();
                        if entry.is_null() && !(has_flag(self.xa, TRACK_FREE) && mark == FREE_MARK)
                        {
                            continue;
                        }
                        if is_sibling(entry) {
                            continue;
                        }
                        if !is_node(entry) {
                            return entry;
                        }
                        self.node = to_node(entry);
                        self.set_offset();
                    }
                }

                if self.index > max {
                    break 'max;
                }
                return self.set_bounds();
            }

            self.node = RESTART;
            null_mut()
        }
    }

    /// `xas_find()` or `xas_find_marked()`: the next entry for this filter, which is a
    /// mark or `XA_PRESENT`.
    #[inline(always)]
    unsafe fn find_filter(&mut self, max: usize, filter: c_uint) -> *mut c_void {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            if filter < MAX_MARKS {
                self.find_marked(max, filter)
            } else {
                self.find(max)
            }
        }
    }

    /// `xas_next_entry()`: `find()` that is fast within a node.
    #[inline(always)]
    unsafe fn next_entry(&mut self, max: usize) -> *mut c_void {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            if self.is_not_node()
                || (*self.node).shift != 0
                || usize::from(self.offset) != self.index & MASK
            {
                return self.find(max);
            }

            loop {
                if self.index >= max || usize::from(self.offset) == MASK {
                    return self.find(max);
                }
                let entry = Node::entry(self.node, c_uint::from(self.offset) + 1);
                if is_internal(entry) {
                    return self.find(max);
                }
                self.offset += 1;
                self.index += 1;
                if !entry.is_null() {
                    return entry;
                }
            }
        }
    }

    /// `xas_next_marked()`: `find_marked()` that is fast within a node.
    #[inline(always)]
    unsafe fn next_marked(&mut self, max: usize, mark: c_uint) -> *mut c_void {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            if self.is_not_node() || (*self.node).shift != 0 {
                return self.find_marked(max, mark);
            }
            let offset = self.find_chunk(true, mark);
            self.offset = offset as u8;
            self.index = (self.index & !MASK).wrapping_add(offset as usize);
            if self.index > max {
                return null_mut();
            }
            if offset as usize == SIZE {
                return self.find_marked(max, mark);
            }
            let entry = self.entry();
            if entry.is_null() {
                return self.find_marked(max, mark);
            }
            entry
        }
    }
}

/// Load an entry from the XArray (advanced).
///
/// Usually walks the state to the appropriate state to load the entry
/// stored at its index. However, it will do nothing and return NULL if
/// it is in an error state. xas_load() will never expand the tree.
///
/// If the state is set up to operate on a multi-index entry, xas_load()
/// may return NULL or an internal entry, even if there are entries
/// present within the range specified by the state.
///
/// Context: Any context. The caller should hold the xa_lock or the RCU lock.
/// Return: Usually an entry in the XArray, but see description for exceptions.
///
/// # Safety
/// `xas` is the state of a valid array.
#[no_mangle]
pub unsafe extern "C" fn xas_load(xas: *mut XaState) -> *mut c_void {
    // SAFETY: Guaranteed by the caller.
    unsafe { (*xas).load() }
}

/// Free any resources allocated during the XArray operation.
///
/// Most users will not need to call this function; it is called for you
/// by xas_nomem().
///
/// # Safety
/// `xas` is the state of a valid array.
#[no_mangle]
pub unsafe extern "C" fn xas_destroy(xas: *mut XaState) {
    // SAFETY: Guaranteed by the caller. The nodes were never in the array.
    unsafe {
        let mut node = (*xas).alloc;
        while !node.is_null() {
            let next = (*node).parent;
            radix_tree_node_rcu_free((&raw mut (*node).private_list).cast());
            (*xas).alloc = next;
            node = next;
        }
    }
}

/// Allocate memory if needed.
///
/// If we need to add new nodes to the XArray, we try to allocate memory
/// with GFP_NOWAIT while holding the lock, which will usually succeed.
/// If it fails, the state is flagged as needing memory to continue. The caller
/// should drop the lock and call xas_nomem(). If xas_nomem() succeeds,
/// the caller should retry the operation.
///
/// Forward progress is guaranteed as one node is allocated here and
/// stored in the state where it will be found by xas_alloc(). More
/// nodes will likely be found in the slab allocator, but we do not tie
/// them up here.
///
/// Return: true if memory was needed, and was successfully allocated.
///
/// # Safety
/// `xas` is the state of a valid array.
#[no_mangle]
pub unsafe extern "C" fn xas_nomem(xas: *mut XaState, gfp: Gfp) -> bool {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let xas = &mut *xas;
        if xas.node != NO_MEMORY {
            xas_destroy(xas);
            return false;
        }
        xas.alloc = lupos_xa_node_alloc(xas.lru, xas.gfp(gfp));
        xas.take_node()
    }
}

/// Ensure that stores to this range will succeed.
///
/// Creates all of the slots in the range covered by the state. Sets the state to
/// create single-index entries and positions it at the beginning of the
/// range. This is for the benefit of users which have not yet been
/// converted to use multi-index entries.
///
/// # Safety
/// `xas` is the state of a valid array, and the caller holds its lock.
#[no_mangle]
pub unsafe extern "C" fn xas_create_range(xas: *mut XaState) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let xas = &mut *xas;
        let (index, shift, sibs) = (xas.index, xas.shift, xas.sibs);

        xas.index |= xas.size().wrapping_sub(1);
        if !xas.is_not_node() && (*xas.node).shift == xas.shift {
            xas.offset |= sibs;
        }
        xas.shift = 0;
        xas.sibs = 0;

        loop {
            xas.create(true);
            if xas.error() != 0 {
                xas.shift = shift;
                xas.sibs = sibs;
                xas.index = index;
                return;
            }
            if xas.index <= index | MASK {
                break;
            }
            xas.index = xas.index.wrapping_sub(SIZE);

            loop {
                let node = xas.node;
                if (*node).shift >= shift {
                    break;
                }
                xas.node = (*node).parent;
                xas.offset = (*node).offset.wrapping_sub(1);
                if (*node).offset != 0 {
                    break;
                }
            }
        }

        xas.index = index;
        if !xas.node.is_null() {
            xas.set_offset();
        }
    }
}

/// Store this entry in the XArray.
///
/// If the state is operating on a multi-index entry, the entry returned by this
/// function is essentially meaningless (it may be an internal entry or it
/// may be NULL, even if there are non-NULL entries at some of the indices
/// covered by the range). This is not a problem for any current users,
/// and can be changed if needed.
///
/// Return: The old entry at this index.
///
/// # Safety
/// `xas` is the state of a valid array, and the caller holds its lock.
#[no_mangle]
pub unsafe extern "C" fn xas_store(xas: *mut XaState, entry: *mut c_void) -> *mut c_void {
    // SAFETY: Guaranteed by the caller.
    unsafe { (*xas).store(entry) }
}

/// Returns the state of this mark.
///
/// Return: true if the mark is set, false if the mark is clear or the state
/// is in an error state.
///
/// # Safety
/// `xas` is the state of a valid array.
#[no_mangle]
pub unsafe extern "C" fn xas_get_mark(xas: *const XaState, mark: c_uint) -> bool {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let xas = &*xas;
        if xas.is_invalid() {
            return false;
        }
        if xas.node.is_null() {
            return marked(xas.xa, mark);
        }
        Node::get_mark(xas.node, xas.offset.into(), mark)
    }
}

/// Sets the mark on this entry and its parents.
///
/// Sets the specified mark on this entry, and walks up the tree setting it
/// on all the ancestor entries. Does nothing if the state has not been walked to
/// an entry, or is in an error state.
///
/// # Safety
/// `xas` is the state of a valid array, and the caller holds its lock.
#[no_mangle]
pub unsafe extern "C" fn xas_set_mark(xas: *const XaState, mark: c_uint) {
    // SAFETY: Guaranteed by the caller.
    unsafe { (*xas).set_mark(mark) };
}

/// Clears the mark on this entry and its parents.
///
/// Clears the specified mark on this entry, and walks back to the head
/// attempting to clear it on all the ancestor entries. Does nothing if
/// the state has not been walked to an entry, or is in an error state.
///
/// # Safety
/// `xas` is the state of a valid array, and the caller holds its lock.
#[no_mangle]
pub unsafe extern "C" fn xas_clear_mark(xas: *const XaState, mark: c_uint) {
    // SAFETY: Guaranteed by the caller.
    unsafe { (*xas).clear_mark(mark) };
}

/// Initialise all marks for the entry.
///
/// Initialise all marks for the entry specified by the state. If we're tracking
/// free entries with a mark, we need to set it on all entries. All other
/// marks are cleared.
///
/// This implementation is not as efficient as it could be; we may walk
/// up the tree multiple times.
///
/// # Safety
/// `xas` is the state of a valid array, and the caller holds its lock.
#[no_mangle]
pub unsafe extern "C" fn xas_init_marks(xas: *const XaState) {
    // SAFETY: Guaranteed by the caller.
    unsafe { (*xas).init_marks() };
}

/// Splitting multi-index entries, and their order.
#[cfg(CONFIG_XARRAY_MULTI)]
mod multi {
    use super::*;

    /// `(1 << (order % XA_CHUNK_SHIFT)) - 1`: the number of siblings for an order.
    fn siblings(order: c_uint) -> c_uint {
        (1 << (order % SHIFT)) - 1
    }

    /// The operations on a node.
    ///
    /// # Safety
    /// For each function, the node is valid and the caller holds the lock.
    impl Node {
        /// `node_get_marks()`.
        unsafe fn get_marks(this: *mut Node, offset: c_uint) -> c_uint {
            (0..MAX_MARKS).fold(0, |marks, mark| {
                // SAFETY: Guaranteed by the caller.
                marks | c_uint::from(unsafe { Node::get_mark(this, offset, mark) }) << mark
            })
        }

        /// `node_mark_slots()`.
        unsafe fn mark_slots(this: *mut Node, sibs: c_uint, mark: c_uint) {
            // SAFETY: Guaranteed by the caller.
            unsafe {
                if sibs == 0 {
                    Node::mark_all(this, mark);
                    return;
                }
                for i in (0..SIZE as c_uint).step_by(sibs as usize + 1) {
                    Node::set_mark(this, i, mark);
                }
            }
        }

        /// `node_set_marks()`. The child may be null.
        unsafe fn set_marks(
            this: *mut Node,
            offset: c_uint,
            child: *mut Node,
            sibs: c_uint,
            marks: c_uint,
        ) {
            for mark in 0..MAX_MARKS {
                if marks & 1 << mark != 0 {
                    // SAFETY: Guaranteed by the caller.
                    unsafe {
                        Node::set_mark(this, offset, mark);
                        if !child.is_null() {
                            Node::mark_slots(child, sibs, mark);
                        }
                    }
                }
            }
        }
    }

    /// The operations on a state.
    ///
    /// # Safety
    /// As for the other operations.
    impl XaState {
        /// `__xas_init_node_for_split()`.
        unsafe fn fill_node(&self, node: *mut Node, entry: *mut c_void) {
            let mask = c_uint::from(self.sibs);
            let mut sibling = null_mut();

            // SAFETY: Guaranteed by the caller.
            unsafe {
                (*node).array = self.xa;
                for i in 0..SIZE as c_uint {
                    if i & mask == 0 {
                        Node::init_slot(node, i, entry);
                        sibling = mk_internal(i as usize);
                    } else {
                        Node::init_slot(node, i, sibling);
                    }
                }
            }
        }

        /// Put the first allocated node, which is filled with `entry`, into this slot.
        /// Returns how much that changes the number of values in the node.
        unsafe fn insert_child(
            &mut self,
            entry: *mut c_void,
            curr: *mut c_void,
            offset: c_uint,
            marks: c_uint,
        ) -> c_int {
            // SAFETY: Guaranteed by the caller.
            unsafe {
                let node = self.node;
                let child = self.alloc;

                self.alloc = (*child).parent;
                (*child).shift = (*node).shift.wrapping_sub(SHIFT as u8);
                (*child).offset = offset as u8;
                (*child).count = SIZE as u8;
                (*child).nr_values = if is_value(entry) { SIZE as u8 } else { 0 };
                (&raw mut (*child).parent).write_volatile(node);
                Node::set_marks(node, offset, child, self.sibs.into(), marks);
                assign(Node::slot(node, offset), mk_node(child));
                self.updated(child);
            }
            -c_int::from(is_value(curr))
        }

        /// Split within the node, from the end. Returns how much that changes the
        /// number of values in the node.
        unsafe fn split_slots(
            &mut self,
            entry: *mut c_void,
            curr: *mut c_void,
            offset: c_uint,
            marks: c_uint,
        ) -> c_int {
            let sibs = c_uint::from(self.sibs);
            let canon = offset.wrapping_sub(sibs);

            // SAFETY: Guaranteed by the caller.
            unsafe {
                Node::set_marks(self.node, canon, null_mut(), 0, marks);
                assign(Node::slot(self.node, canon), entry);
                for i in (canon + 1..=offset).rev() {
                    assign(Node::slot(self.node, i), mk_internal(canon as usize));
                }
            }
            (c_int::from(is_value(entry)) - c_int::from(is_value(curr))) * (sibs as c_int + 1)
        }

        /// The end of a split.
        unsafe fn split_done(&mut self, values: c_int) {
            // SAFETY: Guaranteed by the caller.
            unsafe {
                let node = self.node;
                (*node).nr_values = (*node).nr_values.wrapping_add(values as u8);
                self.updated(node);
            }
        }

        /// `xas_set_order()`.
        fn set_order(&mut self, index: usize, order: c_uint) {
            self.index = if order < usize::BITS {
                index >> order << order
            } else {
                0
            };
            self.shift = (order - order % SHIFT) as u8;
            self.sibs = siblings(order) as u8;
            self.node = RESTART;
        }

        /// `xas_set_range()`.
        fn set_range(&mut self, mut first: usize, last: usize) {
            let mut shift = 0;
            let mut sibs = last.wrapping_sub(first);
            let mut offset = MASK;

            self.set(first);

            while first & MASK == 0 {
                if sibs < MASK || (sibs == MASK && offset < MASK) {
                    break;
                }
                shift += SHIFT;
                if offset == MASK {
                    offset = sibs & MASK;
                }
                sibs >>= SHIFT;
                first >>= SHIFT;
            }

            offset = first & MASK;
            if offset.wrapping_add(sibs) > MASK {
                sibs = MASK - offset;
            }
            let end = first.wrapping_add(sibs).wrapping_add(1);
            if end.wrapping_shl(shift).wrapping_sub(1) > last {
                sibs = sibs.wrapping_sub(1);
            }

            self.shift = shift as u8;
            self.sibs = sibs as u8;
        }
    }

    /// Allocate memory for splitting an entry.
    ///
    /// `entry` is the new entry which will be stored in the array, and `order` the
    /// current entry order.
    ///
    /// This function should be called before calling xas_split().
    /// If necessary, it will allocate new nodes (and fill them with `entry`)
    /// to prepare for the upcoming split of an entry of `order` size into
    /// entries of the order stored in the state.
    ///
    /// Context: May sleep if `gfp` flags permit.
    ///
    /// # Safety
    /// `xas` is the state of a valid array.
    #[no_mangle]
    pub unsafe extern "C" fn xas_split_alloc(
        xas: *mut XaState,
        entry: *mut c_void,
        order: c_uint,
        gfp: Gfp,
    ) {
        // SAFETY: Guaranteed by the caller. The new nodes are only used here.
        unsafe {
            let xas = &mut *xas;
            let shift = c_uint::from(xas.shift);

            // XXX: no support for splitting really large entries yet
            if !warn_on!(shift + 2 * SHIFT <= order) {
                if shift + SHIFT > order {
                    return;
                }

                let gfp = xas.gfp(gfp);
                let mut left = siblings(order) + 1;
                while left > 0 {
                    let node = lupos_xa_node_alloc(xas.lru, gfp);
                    if node.is_null() {
                        break;
                    }
                    xas.fill_node(node, entry);
                    (&raw mut (*node).parent).write_volatile(xas.alloc);
                    xas.alloc = node;
                    left -= 1;
                }
                if left == 0 {
                    return;
                }
            }

            xas_destroy(xas);
            xas.set_error(-ENOMEM);
        }
    }

    /// Split a multi-index entry into smaller entries.
    ///
    /// The size of the new entries is set in the state. The value in `entry` is
    /// copied to all the replacement entries. `order` is the current entry order.
    ///
    /// Context: Any context. The caller should hold the xa_lock.
    ///
    /// # Safety
    /// `xas` is the state of a valid array with the nodes from `xas_split_alloc()`, and the
    /// caller holds its lock.
    #[no_mangle]
    pub unsafe extern "C" fn xas_split(xas: *mut XaState, entry: *mut c_void, order: c_uint) {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            let xas = &mut *xas;
            let curr = xas.load();
            if xas.is_top() {
                return;
            }

            let first = c_uint::from(xas.offset);
            let marks = Node::get_marks(xas.node, first);
            let mut offset = first + siblings(order);
            let mut values = 0;
            loop {
                if xas.shift < (*xas.node).shift {
                    values += xas.insert_child(entry, curr, offset, marks);
                } else {
                    values += xas.split_slots(entry, curr, offset, marks);
                    offset = offset.wrapping_sub(xas.sibs.into());
                }
                if offset <= first {
                    break;
                }
                offset -= 1;
            }
            xas.split_done(values);
        }
    }

    /// Minimal split order xas_try_split() can accept.
    ///
    /// xas_try_split() can split a multi-index entry to smaller than `order` - 1 if
    /// no new node is needed. This function provides the minimal order
    /// xas_try_split() supports.
    ///
    /// Return: the minimal order xas_try_split() supports
    ///
    /// Context: Any context.
    #[no_mangle]
    pub extern "C" fn xas_try_split_min_order(order: c_uint) -> c_uint {
        if order % SHIFT == 0 {
            return order.saturating_sub(1);
        }
        order - order % SHIFT
    }

    /// Try to split a multi-index entry.
    ///
    /// The size of the new entries is set in the state. The value in `entry` is
    /// copied to all the replacement entries. If and only if one new node is
    /// needed, the function will use GFP_NOWAIT to get one if the state has none.
    /// If more new nodes are needed, the function gives EINVAL error.
    ///
    /// NOTE: use xas_try_split_min_order() to get next split order instead of
    /// `order` - 1 if you want to minmize xas_try_split() calls.
    ///
    /// Context: Any context. The caller should hold the xa_lock.
    ///
    /// # Safety
    /// `xas` is the state of a valid array, and the caller holds its lock.
    #[no_mangle]
    pub unsafe extern "C" fn xas_try_split(xas: *mut XaState, entry: *mut c_void, order: c_uint) {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            let xas = &mut *xas;
            let curr = xas.load();
            if xas.is_top() {
                return;
            }

            let sibs = siblings(order);
            let first = c_uint::from(xas.offset);
            let marks = Node::get_marks(xas.node, first);
            let mut offset = first + sibs;
            let mut values = 0;

            if xas.shift < (*xas.node).shift {
                // No support for splitting sibling entries
                // (horizontally) or cascade split (vertically), which
                // requires two or more new nodes.
                // Since if one node allocation fails,
                // it is hard to free the prior allocations.
                if sibs != 0 || c_uint::from(xas.sibs) != siblings(order.wrapping_sub(1)) {
                    xas_destroy(xas);
                    xas.set_error(-EINVAL);
                    return;
                }

                if xas.alloc.is_null() {
                    let child = lupos_xa_node_alloc(xas.lru, xas.gfp(GFP_NOWAIT));
                    if child.is_null() {
                        xas.set_error(-ENOMEM);
                        return;
                    }
                    (&raw mut (*child).parent).write_volatile(null_mut());
                    xas.alloc = child;
                }
                xas.fill_node(xas.alloc, entry);
                values += xas.insert_child(entry, curr, offset, marks);
            } else {
                loop {
                    values += xas.split_slots(entry, curr, offset, marks);
                    offset = offset.wrapping_sub(xas.sibs.into());
                    if offset <= first {
                        break;
                    }
                    offset -= 1;
                }
            }
            xas.split_done(values);
        }
    }

    /// Store this entry at a range of indices in the XArray.
    ///
    /// After this function returns, loads from any index between `first` and `last`,
    /// inclusive will return `entry`.
    /// Storing into an existing multi-index entry updates the entry of every index.
    /// The marks associated with the index are unaffected unless `entry` is NULL.
    ///
    /// Context: Process context. Takes and releases the xa_lock. May sleep
    /// if the `gfp` flags permit.
    /// Return: NULL on success, xa_err(-EINVAL) if `entry` cannot be stored in
    /// an XArray, or xa_err(-ENOMEM) if memory allocation failed.
    ///
    /// # Safety
    /// `xa` is valid.
    #[no_mangle]
    pub unsafe extern "C" fn xa_store_range(
        xa: *mut xarray,
        mut first: usize,
        last: usize,
        entry: *mut c_void,
        gfp: Gfp,
    ) -> *mut c_void {
        let mut xas = XaState::new(xa, 0);

        if warn_on_once!(is_internal(entry)) || last < first {
            return mk_error(-EINVAL);
        }

        // SAFETY: Guaranteed by the caller.
        unsafe {
            loop {
                lupos_xa_lock(xa, 0);
                'unlock: {
                    if !entry.is_null() {
                        // The end is at the top of the range if this wraps to 0, and
                        // the order is then 64.
                        let order = last.wrapping_add(1).trailing_zeros();
                        xas.set_order(last, order);
                        xas.create(true);
                        if xas.error() != 0 {
                            break 'unlock;
                        }
                    }
                    loop {
                        xas.set_range(first, last);
                        xas.store(entry);
                        if xas.error() != 0 {
                            break 'unlock;
                        }
                        first = first.wrapping_add(xas.size());
                        if first > last {
                            break;
                        }
                    }
                }
                lupos_xa_unlock(xa, 0);
                if !xas_nomem(&mut xas, gfp) {
                    break;
                }
            }
        }
        xas.result(null_mut())
    }

    /// Get the order of an entry.
    ///
    /// Called after xas_load, the state should not be in an error state.
    /// The state should not be pointing to a sibling entry.
    ///
    /// Return: A number between 0 and 63 indicating the order of the entry.
    ///
    /// # Safety
    /// `xas` is the state of a valid array.
    #[no_mangle]
    pub unsafe extern "C" fn xas_get_order(xas: *mut XaState) -> c_int {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            let xas = &*xas;
            if xas.node.is_null() {
                return 0;
            }

            let mut order = 0;
            loop {
                let slot = c_uint::from(xas.offset) + (1 << order);
                if slot as usize >= SIZE || !is_sibling(Node::entry(xas.node, slot)) {
                    break;
                }
                order += 1;
            }
            order + c_int::from((*xas.node).shift)
        }
    }

    /// Get the order of an entry.
    ///
    /// Return: A number between 0 and 63 indicating the order of the entry.
    ///
    /// # Safety
    /// `xa` is valid.
    #[no_mangle]
    pub unsafe extern "C" fn xa_get_order(xa: *mut xarray, index: usize) -> c_int {
        let mut xas = XaState::new(xa, index);
        let mut order = 0;

        // SAFETY: Guaranteed by the caller.
        unsafe {
            lupos_xa_rcu_read_lock();
            if !xas.load().is_null() {
                order = xas_get_order(&mut xas);
            }
            lupos_xa_rcu_read_unlock();
        }
        order
    }
}

#[cfg(CONFIG_XARRAY_MULTI)]
pub use multi::*;

/// Pause a walk to drop a lock.
///
/// Some users need to pause a walk and drop the lock they're holding in
/// order to yield to a higher priority thread or carry out an operation
/// on an entry. Those users should call this function before they drop
/// the lock. It resets the state to be suitable for the next iteration
/// of the loop after the user has reacquired the lock. If most entries
/// found during a walk require you to call xas_pause(), the xa_for_each()
/// iterator may be more appropriate.
///
/// Note that xas_pause() only works for forward iteration. If a user needs
/// to pause a reverse iteration, we will need a xas_pause_rev().
///
/// # Safety
/// `xas` is the state of a valid array.
#[no_mangle]
pub unsafe extern "C" fn xas_pause(xas: *mut XaState) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let xas = &mut *xas;
        if xas.is_invalid() {
            return;
        }

        let node = xas.node;
        xas.node = RESTART;
        if node.is_null() {
            xas.index = xas.index.wrapping_add(1);
            return;
        }

        let first = c_uint::from(xas.offset);
        let mut offset = first + 1;
        while (offset as usize) < SIZE && is_sibling(Node::entry(node, offset)) {
            offset += 1;
        }
        let shift = (*node).shift.into();
        xas.index &= (!0usize).wrapping_shl(shift);
        xas.index = xas
            .index
            .wrapping_add(((offset - first) as usize).wrapping_shl(shift));
        if xas.index == 0 {
            xas.node = BOUNDS;
        }
    }
}

/// Helper function for xas_prev() and xas_next(), which move the index by one.
///
/// # Safety
/// `xas` is the state of a valid array.
#[inline(always)]
unsafe fn step(xas: &mut XaState, by: isize) -> *mut c_void {
    // One past the end of a node in this direction.
    let end = if by < 0 { u8::MAX } else { SIZE as u8 };

    // SAFETY: Guaranteed by the caller.
    unsafe {
        // xas_frozen()
        if xas.node as usize & 2 == 0 {
            xas.index = xas.index.wrapping_add_signed(by);
        }
        if xas.node.is_null() {
            return xas.set_bounds();
        }
        if xas.is_not_node() {
            return xas.load();
        }

        if c_uint::from(xas.offset) != get_offset(xas.index, xas.node) {
            xas.offset = xas.offset.wrapping_add_signed(by as i8);
        }

        while xas.offset == end {
            xas.offset = (*xas.node).offset.wrapping_add_signed(by as i8);
            xas.node = Node::parent(xas.node);
            if xas.node.is_null() {
                return xas.set_bounds();
            }
        }

        loop {
            let entry = xas.entry();
            if !is_node(entry) {
                return entry;
            }

            xas.node = to_node(entry);
            xas.set_offset();
        }
    }
}

/// Find the previous entry in the XArray.
///
/// Helper function for xas_prev() which handles all the complex cases
/// out of line.
///
/// # Safety
/// `xas` is the state of a valid array.
#[no_mangle]
pub unsafe extern "C" fn __xas_prev(xas: *mut XaState) -> *mut c_void {
    // SAFETY: Guaranteed by the caller.
    unsafe { step(&mut *xas, -1) }
}

/// Find the next entry in the XArray.
///
/// Helper function for xas_next() which handles all the complex cases
/// out of line.
///
/// # Safety
/// `xas` is the state of a valid array.
#[no_mangle]
pub unsafe extern "C" fn __xas_next(xas: *mut XaState) -> *mut c_void {
    // SAFETY: Guaranteed by the caller.
    unsafe { step(&mut *xas, 1) }
}

/// Find the next present entry in the XArray.
///
/// If the state has not yet been walked to an entry, return the entry
/// which has an index >= its index. If it has been walked, the entry
/// currently being pointed at has been processed, and so we move to the
/// next entry.
///
/// If no entry is found and the array is smaller than `max`, the iterator
/// is set to the smallest index not yet in the array. This allows the state
/// to be immediately passed to xas_store().
///
/// Return: The entry, if found, otherwise NULL.
///
/// # Safety
/// `xas` is the state of a valid array.
#[no_mangle]
pub unsafe extern "C" fn xas_find(xas: *mut XaState, max: usize) -> *mut c_void {
    // SAFETY: Guaranteed by the caller.
    unsafe { (*xas).find(max) }
}

/// Find the next marked entry in the XArray.
///
/// If the state has not yet been walked to an entry, return the marked entry
/// which has an index >= its index. If it has been walked, the entry
/// currently being pointed at has been processed, and so we return the
/// first marked entry with an index > its index.
///
/// If no marked entry is found and the array is smaller than `max`, the state is
/// set to the bounds state and its index is set to the smallest index
/// not yet in the array. This allows the state to be immediately passed to
/// xas_store().
///
/// If no entry is found before `max` is reached, the state is set to the restart
/// state.
///
/// Return: The entry, if found, otherwise NULL.
///
/// # Safety
/// `xas` is the state of a valid array.
#[no_mangle]
pub unsafe extern "C" fn xas_find_marked(
    xas: *mut XaState,
    max: usize,
    mark: c_uint,
) -> *mut c_void {
    // SAFETY: Guaranteed by the caller.
    unsafe { (*xas).find_marked(max, mark) }
}

/// Find the next present entry in a range.
///
/// The state describes both a range and a position within that range.
///
/// Context: Any context. Expects xa_lock to be held.
/// Return: The next entry in the range covered by the state or NULL.
///
/// # Safety
/// `xas` is the state of a valid array, and the caller holds its lock.
#[no_mangle]
pub unsafe extern "C" fn xas_find_conflict(xas: *mut XaState) -> *mut c_void {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let xas = &mut *xas;
        if xas.error() != 0 || xas.node.is_null() {
            return null_mut();
        }

        if xas.is_top() {
            let mut curr = xas.start();
            if curr.is_null() {
                return null_mut();
            }
            while is_node(curr) {
                curr = xas.descend(to_node(curr));
            }
            if !curr.is_null() {
                return curr;
            }
        }

        if (*xas.node).shift > xas.shift {
            return null_mut();
        }

        loop {
            if (*xas.node).shift == xas.shift {
                if xas.offset & xas.sibs == xas.sibs {
                    break;
                }
            } else if usize::from(xas.offset) == MASK {
                xas.offset = (*xas.node).offset;
                xas.node = (*xas.node).parent;
                if xas.node.is_null() {
                    break;
                }
                continue;
            }
            xas.offset = xas.offset.wrapping_add(1);
            let mut curr = xas.entry();
            if is_sibling(curr) {
                continue;
            }
            while is_node(curr) {
                xas.node = to_node(curr);
                xas.offset = 0;
                curr = xas.entry();
            }
            if !curr.is_null() {
                return curr;
            }
        }
        xas.offset = xas.offset.wrapping_sub(xas.sibs);
        null_mut()
    }
}

/// Load an entry from an XArray.
///
/// Context: Any context. Takes and releases the RCU lock.
/// Return: The entry at `index` in `xa`.
///
/// # Safety
/// `xa` is valid.
#[no_mangle]
pub unsafe extern "C" fn xa_load(xa: *mut xarray, index: usize) -> *mut c_void {
    let mut xas = XaState::new(xa, index);

    // SAFETY: Guaranteed by the caller.
    unsafe {
        lupos_xa_rcu_read_lock();
        let entry = loop {
            let entry = zero_to_null(xas.load());
            if !xas.retry(entry) {
                break entry;
            }
        };
        lupos_xa_rcu_read_unlock();
        entry
    }
}

/// Erase this entry from the XArray while locked.
///
/// After this function returns, loading from `index` will return NULL.
/// If the index is part of a multi-index entry, all indices will be erased
/// and none of the entries will be part of a multi-index entry.
///
/// Context: Any context. Expects xa_lock to be held on entry.
/// Return: The entry which used to be at this index.
///
/// # Safety
/// `xa` is valid and the caller holds its lock.
#[no_mangle]
pub unsafe extern "C" fn __xa_erase(xa: *mut xarray, index: usize) -> *mut c_void {
    let mut xas = XaState::new(xa, index);

    // SAFETY: Guaranteed by the caller.
    let entry = unsafe { xas_store(&mut xas, null_mut()) };
    xas.result(zero_to_null(entry))
}

/// Erase this entry from the XArray.
///
/// After this function returns, loading from `index` will return NULL.
/// If the index is part of a multi-index entry, all indices will be erased
/// and none of the entries will be part of a multi-index entry.
///
/// Context: Any context. Takes and releases the xa_lock.
/// Return: The entry which used to be at this index.
///
/// # Safety
/// `xa` is valid.
#[no_mangle]
pub unsafe extern "C" fn xa_erase(xa: *mut xarray, index: usize) -> *mut c_void {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        lupos_xa_lock(xa, 0);
        let entry = __xa_erase(xa, index);
        lupos_xa_unlock(xa, 0);
        entry
    }
}

/// Store this entry in the XArray.
///
/// You must already be holding the xa_lock when calling this function.
/// It will drop the lock if needed to allocate memory, and then reacquire
/// it afterwards.
///
/// Context: Any context. Expects xa_lock to be held on entry. May
/// release and reacquire xa_lock if `gfp` flags permit.
/// Return: The old entry at this index or xa_err() if an error happened.
///
/// # Safety
/// `xa` is valid and the caller holds its lock.
#[no_mangle]
pub unsafe extern "C" fn __xa_store(
    xa: *mut xarray,
    index: usize,
    mut entry: *mut c_void,
    gfp: Gfp,
) -> *mut c_void {
    let mut xas = XaState::new(xa, index);

    if warn_on_once!(is_advanced(entry)) {
        return mk_error(-EINVAL);
    }

    // SAFETY: Guaranteed by the caller.
    unsafe {
        let track_free = has_flag(xa, TRACK_FREE);
        if track_free && entry.is_null() {
            entry = ZERO;
        }

        let curr = loop {
            let curr = xas_store(&mut xas, entry);
            if track_free {
                xas.clear_mark(FREE_MARK);
            }
            if !xas.nomem_locked(gfp) {
                break curr;
            }
        };
        xas.result(zero_to_null(curr))
    }
}

/// Store this entry in the XArray.
///
/// After this function returns, loads from this index will return `entry`.
/// Storing into an existing multi-index entry updates the entry of every index.
/// The marks associated with `index` are unaffected unless `entry` is NULL.
///
/// Context: Any context. Takes and releases the xa_lock.
/// May sleep if the `gfp` flags permit.
/// Return: The old entry at this index on success, xa_err(-EINVAL) if `entry`
/// cannot be stored in an XArray, or xa_err(-ENOMEM) if memory allocation
/// failed.
///
/// # Safety
/// `xa` is valid.
#[no_mangle]
pub unsafe extern "C" fn xa_store(
    xa: *mut xarray,
    index: usize,
    entry: *mut c_void,
    gfp: Gfp,
) -> *mut c_void {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        lupos_xa_lock(xa, 0);
        let curr = __xa_store(xa, index, entry, gfp);
        lupos_xa_unlock(xa, 0);
        curr
    }
}

/// `__xa_cmpxchg_raw()`: as `__xa_cmpxchg()`, but it returns reserved entries.
///
/// # Safety
/// `xa` is valid and the caller holds its lock.
unsafe fn cmpxchg_raw(
    xa: *mut xarray,
    index: usize,
    old: *mut c_void,
    entry: *mut c_void,
    gfp: Gfp,
) -> *mut c_void {
    let mut xas = XaState::new(xa, index);

    if warn_on_once!(is_advanced(entry)) {
        return mk_error(-EINVAL);
    }

    // SAFETY: Guaranteed by the caller.
    unsafe {
        let curr = loop {
            let curr = xas.load();
            if curr == old {
                xas_store(&mut xas, entry);
                if has_flag(xa, TRACK_FREE) && !entry.is_null() && curr.is_null() {
                    xas.clear_mark(FREE_MARK);
                }
            }
            if !xas.nomem_locked(gfp) {
                break curr;
            }
        };
        xas.result(curr)
    }
}

/// Conditionally replace an entry in the XArray.
///
/// You must already be holding the xa_lock when calling this function.
/// It will drop the lock if needed to allocate memory, and then reacquire
/// it afterwards.
///
/// If the entry at `index` is the same as `old`, replace it with `entry`.
/// If the return value is equal to `old`, then the exchange was successful.
///
/// Context: Any context. Expects xa_lock to be held on entry. May
/// release and reacquire xa_lock if `gfp` flags permit.
/// Return: The old value at this index or xa_err() if an error happened.
///
/// # Safety
/// `xa` is valid and the caller holds its lock.
#[no_mangle]
pub unsafe extern "C" fn __xa_cmpxchg(
    xa: *mut xarray,
    index: usize,
    old: *mut c_void,
    entry: *mut c_void,
    gfp: Gfp,
) -> *mut c_void {
    // SAFETY: Guaranteed by the caller.
    zero_to_null(unsafe { cmpxchg_raw(xa, index, old, entry, gfp) })
}

/// Store this entry in the XArray if no entry is present.
///
/// Inserting a NULL entry will store a reserved entry (like xa_reserve())
/// if no entry is present. Inserting will fail if a reserved entry is
/// present, even though loading from this index will return NULL.
///
/// Context: Any context. Expects xa_lock to be held on entry. May
/// release and reacquire xa_lock if `gfp` flags permit.
/// Return: 0 if the store succeeded. -EBUSY if another entry was present.
/// -ENOMEM if memory could not be allocated.
///
/// # Safety
/// `xa` is valid and the caller holds its lock.
#[no_mangle]
pub unsafe extern "C" fn __xa_insert(
    xa: *mut xarray,
    index: usize,
    entry: *mut c_void,
    gfp: Gfp,
) -> c_int {
    let entry = if entry.is_null() { ZERO } else { entry };

    // SAFETY: Guaranteed by the caller.
    let curr = unsafe { cmpxchg_raw(xa, index, null_mut(), entry, gfp) };
    match error_of(curr) {
        0 if curr.is_null() => 0,
        0 => -EBUSY,
        error => error,
    }
}

/// Find somewhere to store this entry in the XArray.
///
/// Finds an empty entry in `xa` between the minimum and the maximum of `limit`,
/// stores the index into the `id` pointer, then stores the entry at
/// that index. A concurrent lookup will not see an uninitialised `id`.
///
/// Must only be operated on an xarray initialized with flag XA_FLAGS_ALLOC set
/// in xa_init_flags().
///
/// Context: Any context. Expects xa_lock to be held on entry. May
/// release and reacquire xa_lock if `gfp` flags permit.
/// Return: 0 on success, -ENOMEM if memory could not be allocated or
/// -EBUSY if there are no free entries in `limit`.
///
/// # Safety
/// `xa` and `id` are valid and the caller holds the lock.
#[no_mangle]
pub unsafe extern "C" fn __xa_alloc(
    xa: *mut xarray,
    id: *mut u32,
    entry: *mut c_void,
    limit: Limit,
    gfp: Gfp,
) -> c_int {
    let mut xas = XaState::new(xa, 0);

    // SAFETY: Guaranteed by the caller.
    unsafe {
        if warn_on_once!(is_advanced(entry)) || warn_on_once!(!has_flag(xa, TRACK_FREE)) {
            return -EINVAL;
        }
        let entry = if entry.is_null() { ZERO } else { entry };

        loop {
            xas.index = limit.min as usize;
            xas.find_marked(limit.max as usize, FREE_MARK);
            if xas.node == RESTART {
                xas.set_error(-EBUSY);
            } else {
                *id = xas.index as u32;
            }
            xas_store(&mut xas, entry);
            xas.clear_mark(FREE_MARK);
            if !xas.nomem_locked(gfp) {
                break;
            }
        }
    }
    xas.error()
}

/// Find somewhere to store this entry in the XArray.
///
/// Finds an empty entry in `xa` between the minimum and the maximum of `limit`,
/// stores the index into the `id` pointer, then stores the entry at
/// that index. A concurrent lookup will not see an uninitialised `id`.
/// The search for an empty entry will start at `next` and will wrap
/// around if necessary.
///
/// Must only be operated on an xarray initialized with flag XA_FLAGS_ALLOC set
/// in xa_init_flags().
///
/// Context: Any context. Expects xa_lock to be held on entry. May
/// release and reacquire xa_lock if `gfp` flags permit.
/// Return: 0 if the allocation succeeded without wrapping. 1 if the
/// allocation succeeded after wrapping, -ENOMEM if memory could not be
/// allocated or -EBUSY if there are no free entries in `limit`.
///
/// # Safety
/// `xa`, `id` and `next` are valid and the caller holds the lock.
#[no_mangle]
pub unsafe extern "C" fn __xa_alloc_cyclic(
    xa: *mut xarray,
    id: *mut u32,
    entry: *mut c_void,
    mut limit: Limit,
    next: *mut u32,
    gfp: Gfp,
) -> c_int {
    let min = limit.min;

    // SAFETY: Guaranteed by the caller.
    unsafe {
        limit.min = min.max(*next);
        let mut ret = __xa_alloc(xa, id, entry, limit, gfp);
        if has_flag(xa, ALLOC_WRAPPED) && ret == 0 {
            (*xa).xa_flags &= !ALLOC_WRAPPED;
            ret = 1;
        }

        if ret < 0 && limit.min > min {
            limit.min = min;
            ret = __xa_alloc(xa, id, entry, limit, gfp);
            if ret == 0 {
                ret = 1;
            }
        }

        if ret >= 0 {
            *next = (*id).wrapping_add(1);
            if *next == 0 {
                (*xa).xa_flags |= ALLOC_WRAPPED;
            }
        }
        ret
    }
}

/// Set this mark on this entry while locked.
///
/// Attempting to set a mark on a NULL entry does not succeed.
///
/// Context: Any context. Expects xa_lock to be held on entry.
///
/// # Safety
/// `xa` is valid and the caller holds its lock.
#[no_mangle]
pub unsafe extern "C" fn __xa_set_mark(xa: *mut xarray, index: usize, mark: c_uint) {
    let mut xas = XaState::new(xa, index);

    // SAFETY: Guaranteed by the caller.
    unsafe {
        if !xas.load().is_null() {
            xas.set_mark(mark);
        }
    }
}

/// Clear this mark on this entry while locked.
///
/// Context: Any context. Expects xa_lock to be held on entry.
///
/// # Safety
/// `xa` is valid and the caller holds its lock.
#[no_mangle]
pub unsafe extern "C" fn __xa_clear_mark(xa: *mut xarray, index: usize, mark: c_uint) {
    let mut xas = XaState::new(xa, index);

    // SAFETY: Guaranteed by the caller.
    unsafe {
        if !xas.load().is_null() {
            xas.clear_mark(mark);
        }
    }
}

/// Inquire whether this mark is set on this entry.
///
/// This function uses the RCU read lock, so the result may be out of date
/// by the time it returns. If you need the result to be stable, use a lock.
///
/// Context: Any context. Takes and releases the RCU lock.
/// Return: True if the entry at `index` has this mark set, false if it doesn't.
///
/// # Safety
/// `xa` is valid.
#[no_mangle]
pub unsafe extern "C" fn xa_get_mark(xa: *mut xarray, index: usize, mark: c_uint) -> bool {
    let mut xas = XaState::new(xa, index);
    let mut found = false;

    // SAFETY: Guaranteed by the caller.
    unsafe {
        lupos_xa_rcu_read_lock();
        let mut entry = xas.start();
        while xas_get_mark(&xas, mark) {
            if !is_node(entry) {
                found = true;
                break;
            }
            entry = xas.descend(to_node(entry));
        }
        lupos_xa_rcu_read_unlock();
    }
    found
}

/// Set this mark on this entry.
///
/// Attempting to set a mark on a NULL entry does not succeed.
///
/// Context: Process context. Takes and releases the xa_lock.
///
/// # Safety
/// `xa` is valid.
#[no_mangle]
pub unsafe extern "C" fn xa_set_mark(xa: *mut xarray, index: usize, mark: c_uint) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        lupos_xa_lock(xa, 0);
        __xa_set_mark(xa, index, mark);
        lupos_xa_unlock(xa, 0);
    }
}

/// Clear this mark on this entry.
///
/// Clearing a mark always succeeds.
///
/// Context: Process context. Takes and releases the xa_lock.
///
/// # Safety
/// `xa` is valid.
#[no_mangle]
pub unsafe extern "C" fn xa_clear_mark(xa: *mut xarray, index: usize, mark: c_uint) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        lupos_xa_lock(xa, 0);
        __xa_clear_mark(xa, index, mark);
        lupos_xa_unlock(xa, 0);
    }
}

/// Search the XArray for an entry.
///
/// Finds the entry in `xa` which matches the `filter`, and has the lowest
/// index that is at least `indexp` and no more than `max`.
/// If an entry is found, `indexp` is updated to be the index of the entry.
/// This function is protected by the RCU read lock, so it may not find
/// entries which are being simultaneously added. It will not return an
/// XA_RETRY_ENTRY; if you need to see retry entries, use xas_find().
///
/// Context: Any context. Takes and releases the RCU lock.
/// Return: The entry, if found, otherwise NULL.
///
/// # Safety
/// `xa` and `indexp` are valid.
#[no_mangle]
pub unsafe extern "C" fn xa_find(
    xa: *mut xarray,
    indexp: *mut usize,
    max: usize,
    filter: c_uint,
) -> *mut c_void {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let mut xas = XaState::new(xa, *indexp);

        lupos_xa_rcu_read_lock();
        let entry = loop {
            let entry = xas.find_filter(max, filter);
            if !xas.retry(entry) {
                break entry;
            }
        };
        lupos_xa_rcu_read_unlock();

        if !entry.is_null() {
            *indexp = xas.index;
        }
        entry
    }
}

/// `xas_sibling()`: whether the index is within a multi-index entry, and not its start.
///
/// # Safety
/// The state has been walked.
unsafe fn in_sibling(xas: &XaState) -> bool {
    if !MULTI || xas.node.is_null() {
        return false;
    }
    // SAFETY: Guaranteed by the caller.
    let shift = c_uint::from(unsafe { (*xas.node).shift });
    let mask = SIZE.wrapping_shl(shift).wrapping_sub(1);
    xas.index & mask > usize::from(xas.offset).wrapping_shl(shift)
}

/// Search the XArray for a present entry.
///
/// Finds the entry in `xa` which matches the `filter` and has the lowest
/// index that is above `indexp` and no more than `max`.
/// If an entry is found, `indexp` is updated to be the index of the entry.
/// This function is protected by the RCU read lock, so it may miss entries
/// which are being simultaneously added. It will not return an
/// XA_RETRY_ENTRY; if you need to see retry entries, use xas_find().
///
/// Context: Any context. Takes and releases the RCU lock.
/// Return: The pointer, if found, otherwise NULL.
///
/// # Safety
/// `xa` and `indexp` are valid.
#[no_mangle]
pub unsafe extern "C" fn xa_find_after(
    xa: *mut xarray,
    indexp: *mut usize,
    max: usize,
    filter: c_uint,
) -> *mut c_void {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let mut xas = XaState::new(xa, (*indexp).wrapping_add(1));
        if xas.index == 0 {
            return null_mut();
        }

        lupos_xa_rcu_read_lock();
        let entry = loop {
            let entry = xas.find_filter(max, filter);
            if xas.is_invalid() {
                break entry;
            }
            if in_sibling(&xas) {
                continue;
            }
            if !xas.retry(entry) {
                break entry;
            }
        };
        lupos_xa_rcu_read_unlock();

        if !entry.is_null() {
            *indexp = xas.index;
        }
        entry
    }
}

/// Copy selected entries from the XArray into a normal array.
///
/// Copies up to `n` entries that match `filter` from the XArray. The
/// copied entries will have indices between `start` and `max`, inclusive.
///
/// The `filter` may be an XArray mark value, in which case entries which are
/// marked with that mark will be copied. It may also be XA_PRESENT, in
/// which case all entries which are not NULL will be copied.
///
/// The entries returned may not represent a snapshot of the XArray at a
/// moment in time. For example, if another thread stores to index 5, then
/// index 10, calling xa_extract() may return the old contents of index 5
/// and the new contents of index 10. Indices not modified while this
/// function is running will not be skipped.
///
/// If you need stronger guarantees, holding the xa_lock across calls to this
/// function will prevent concurrent modification.
///
/// Context: Any context. Takes and releases the RCU lock.
/// Return: The number of entries copied.
///
/// # Safety
/// `xa` is valid and `dst` is valid for `n` writes.
#[no_mangle]
pub unsafe extern "C" fn xa_extract(
    xa: *mut xarray,
    dst: *mut *mut c_void,
    start: usize,
    max: usize,
    n: c_uint,
    filter: c_uint,
) -> c_uint {
    if n == 0 {
        return 0;
    }

    let mut xas = XaState::new(xa, start);
    let mut i = 0;

    // SAFETY: Guaranteed by the caller.
    unsafe {
        lupos_xa_rcu_read_lock();
        let mut entry = xas.find_filter(max, filter);
        while !entry.is_null() {
            if !xas.retry(entry) {
                *dst.add(i as usize) = entry;
                i += 1;
                if i == n {
                    break;
                }
            }
            entry = if filter < MAX_MARKS {
                xas.next_marked(max, filter)
            } else {
                xas.next_entry(max)
            };
        }
        lupos_xa_rcu_read_unlock();
    }
    i
}

/// Private interface for workingset code.
///
/// Removes `node` from the tree, and calls `update` to update ancestor nodes.
///
/// Context: xa_lock must be held on entry and will not be released.
///
/// # Safety
/// `node` is a valid node, and the caller holds the lock of its array.
#[no_mangle]
pub unsafe extern "C" fn xa_delete_node(node: *mut Node, update: Update) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let shift = c_uint::from((*node).shift) + SHIFT;
        let mut xas = XaState::new(
            (*node).array,
            usize::from((*node).offset).wrapping_shl(shift),
        );
        xas.shift = shift as u8;
        xas.offset = (*node).offset;
        xas.node = (*node).parent;
        xas.update = update;

        xas_store(&mut xas, null_mut());
    }
}

/// Free all internal data structures.
///
/// After calling this function, the XArray is empty and has freed all memory
/// allocated for its internal data structures. You are responsible for
/// freeing the objects referenced by the XArray.
///
/// Context: Any context. Takes and releases the xa_lock, interrupt-safe.
///
/// # Safety
/// `xa` is valid.
#[no_mangle]
pub unsafe extern "C" fn xa_destroy(xa: *mut xarray) {
    let mut xas = XaState::new(xa, 0);
    xas.node = null_mut();

    // SAFETY: Guaranteed by the caller.
    unsafe {
        let flags = lupos_xa_lock_irqsave(xa);
        let entry = head(xa);
        (&raw mut (*xa).xa_head).write_volatile(null_mut());
        xas.init_marks();
        if has_flag(xa, ZERO_BUSY) {
            mark_clear(xa, FREE_MARK);
        }
        if is_node(entry) {
            xas.free_nodes(to_node(entry));
        }
        lupos_xa_unlock_irqrestore(xa, flags);
    }
}
