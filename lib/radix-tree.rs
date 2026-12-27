// SPDX-License-Identifier: GPL-2.0-or-later
/*
 * Copyright (C) 2001 Momchil Velikov
 * Portions Copyright (C) 2001 Christoph Hellwig
 * Copyright (C) 2005 SGI, Christoph Lameter
 * Copyright (C) 2006 Nick Piggin
 * Copyright (C) 2012 Konstantin Khlebnikov
 * Copyright (C) 2016 Intel, Matthew Wilcox
 * Copyright (C) 2016 Intel, Ross Zwisler
 */

use core::ffi::{c_int, c_uint, c_void};
use core::ptr::null_mut;
use core::sync::atomic::{AtomicPtr, Ordering::Release};

use crate::layout::{
    idr, radix_tree_preload as Pool, xarray, ___GFP_ACCOUNT_BIT, ___GFP_DIRECT_RECLAIM_BIT,
    ___GFP_LAST_BIT, ___GFP_NOWARN_BIT,
};
use crate::slots::{Iter, Slots};
use crate::tree::{
    deref, is_internal, Node, IDR_FREE, MAP_SHIFT, MAP_SIZE, MAX_TAGS, ROOT_IS_IDR, TAGGED,
};
use crate::warn::warn_on_once;

type Gfp = c_uint;
type Slot = *mut *mut c_void;

const ENOMEM: c_int = 12;
const EEXIST: c_int = 17;
const ENOSPC: c_int = 28;

const GFP_DIRECT_RECLAIM: Gfp = 1 << ___GFP_DIRECT_RECLAIM_BIT;
const GFP_NOWARN: Gfp = 1 << ___GFP_NOWARN_BIT;
const GFP_ACCOUNT: Gfp = 1 << ___GFP_ACCOUNT_BIT;
/// `__GFP_BITS_MASK & ~GFP_ZONEMASK`: the allocation flags in `xa_flags`.
const ROOT_GFP_MASK: Gfp = ((1 << ___GFP_LAST_BIT) - 1) & !0xf;
/// `ROOT_TAG_SHIFT`: the top bits of `xa_flags` store the root tags.
const ROOT_TAG_SHIFT: c_uint = ___GFP_LAST_BIT;

const MAP_MASK: usize = MAP_SIZE - 1;

/// `RADIX_TREE_ITER_TAG_MASK`.
const ITER_TAG_MASK: c_uint = 0x0f;
/// `RADIX_TREE_ITER_CONTIG`: stop at the first hole.
const ITER_CONTIG: c_uint = 0x20;

/// `RADIX_TREE_RETRY`, which is `xa_mk_internal(256)`.
const RETRY: *mut c_void = ((256 << 2) | 2) as *mut c_void;

// The radix tree is variable-height, so an insert operation not only has
// to build the branch to its corresponding item, it also has to build the
// branch to existing items if the size has to be increased (by extend()).
//
// The worst case is a zero height tree with just a single item at index 0,
// and then inserting an item at index ULONG_MAX. This requires 2 new branches
// of RADIX_TREE_MAX_PATH size to be created, with only the root node shared.
const PRELOAD_SIZE: c_uint = usize::BITS.div_ceil(MAP_SHIFT) * 2 - 1;

// The IDR does not have to be as high as the radix tree since it uses
// signed integers, not unsigned longs.
const IDR_PRELOAD_SIZE: c_uint = (i32::BITS - 1).div_ceil(MAP_SHIFT) * 2 - 1;

extern "C" {
    static radix_tree_node_cachep: *mut c_void;

    fn kmem_cache_free(cache: *mut c_void, object: *mut c_void);
    fn call_rcu(head: *mut c_void, func: unsafe extern "C" fn(*mut c_void));
    #[cfg(CONFIG_DEBUG_KMEMLEAK)]
    fn kmemleak_update_trace(ptr: *const c_void);

    // The allocator, the per-CPU pool with its lock, and BUG(), in
    // radix_tree_helpers.c.
    fn lupos_radix_tree_alloc(gfp: Gfp) -> *mut c_void;
    fn lupos_radix_tree_in_interrupt() -> bool;
    fn lupos_radix_tree_this_pool() -> *mut c_void;
    fn lupos_radix_tree_pool_of(cpu: c_uint) -> *mut c_void;
    fn lupos_radix_tree_pool_lock();
    fn lupos_radix_tree_pool_unlock();
    fn lupos_radix_tree_bug_on(condition: bool);
}

/// `BUG_ON()`.
#[inline(always)]
fn bug_on(condition: bool) {
    if condition {
        // SAFETY: This can be called anywhere.
        unsafe { lupos_radix_tree_bug_on(condition) };
    }
}

/// `gfpflags_allow_blocking()`.
fn can_block(gfp: Gfp) -> bool {
    gfp & GFP_DIRECT_RECLAIM != 0
}

/// `ERR_PTR()`.
fn err_ptr(error: c_int) -> Slot {
    error as isize as Slot
}

/// `entry_to_node()`.
#[inline(always)]
fn to_node(entry: *mut c_void) -> *mut Node {
    (entry as usize & !2) as *mut Node
}

/// `node_to_entry()`.
#[inline(always)]
fn to_entry(node: *mut Node) -> *mut c_void {
    (node as usize | 2) as *mut c_void
}

/// `xa_is_value()`.
fn is_value(entry: *mut c_void) -> bool {
    entry as usize & 1 != 0
}

/// `xa_is_node()`.
fn is_node(entry: *mut c_void) -> bool {
    is_internal(entry) && entry as usize > 4096
}

/// `rcu_assign_pointer()`.
///
/// # Safety
/// `slot` is a valid slot.
#[inline(always)]
unsafe fn assign(slot: Slot, entry: *mut c_void) {
    // SAFETY: Guaranteed by the caller.
    unsafe { AtomicPtr::from_ptr(slot) }.store(entry, Release);
}

/// `shift_maxindex()`: the maximum index below a node with this shift.
///
/// The shift of a node is less than 64. The wrapping shifts here and below avoid a check
/// of that in each lookup.
#[inline(always)]
fn shift_maxindex(shift: c_uint) -> usize {
    MAP_SIZE.wrapping_shl(shift).wrapping_sub(1)
}

/// The operations on a node.
///
/// # Safety
/// For each function, the node is valid, and the caller excludes writers if the
/// function writes. Readers may run concurrently under RCU.
impl Node {
    #[inline(always)]
    unsafe fn maxindex(this: *const Node) -> usize {
        // SAFETY: Guaranteed by the caller.
        shift_maxindex(c_uint::from(unsafe { (*this).shift }))
    }

    #[inline(always)]
    unsafe fn slot(this: *mut Node, offset: usize) -> Slot {
        // SAFETY: Guaranteed by the caller; the index is checked.
        unsafe { &raw mut (*this).slots[offset] }
    }

    #[inline(always)]
    unsafe fn tag_get(this: *const Node, tag: c_uint, offset: usize) -> bool {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            (&raw const (*this).tags[tag as usize])
                .read_volatile()
                .wrapping_shr(offset as c_uint)
                & 1
                != 0
        }
    }

    unsafe fn tag_set(this: *mut Node, tag: c_uint, offset: usize) {
        // SAFETY: Guaranteed by the caller.
        unsafe { (*this).tags[tag as usize] |= 1usize.wrapping_shl(offset as c_uint) };
    }

    unsafe fn tag_clear(this: *mut Node, tag: c_uint, offset: usize) {
        // SAFETY: Guaranteed by the caller.
        unsafe { (*this).tags[tag as usize] &= !1usize.wrapping_shl(offset as c_uint) };
    }

    /// `all_tag_set()`.
    unsafe fn tag_set_all(this: *mut Node, tag: c_uint) {
        // SAFETY: Guaranteed by the caller.
        unsafe { (*this).tags[tag as usize] = !0 };
    }

    /// `radix_tree_find_next_bit()`: the next tagged offset, or `MAP_SIZE`.
    unsafe fn next_tagged(this: *const Node, tag: c_uint, offset: usize) -> usize {
        if offset < MAP_SIZE {
            // SAFETY: Guaranteed by the caller.
            let tags = unsafe { (*this).tags[tag as usize] }.wrapping_shr(offset as c_uint);
            if tags != 0 {
                return offset + tags.trailing_zeros() as usize;
            }
        }
        MAP_SIZE
    }

    /// `get_slot_offset()`. The node may be null.
    unsafe fn offset_of(this: *mut Node, slot: Slot) -> usize {
        if this.is_null() {
            return 0;
        }
        // SAFETY: Guaranteed by the caller.
        let slots = unsafe { &raw mut (*this).slots } as usize;
        (slot as usize).wrapping_sub(slots) / size_of::<*mut c_void>()
    }

    /// `radix_tree_node_free()`.
    unsafe fn free(this: *mut Node) {
        // SAFETY: Guaranteed by the caller. Nothing uses the list any more, so its
        // words become the `struct rcu_head`.
        unsafe {
            call_rcu(
                (&raw mut (*this).private_list).cast(),
                radix_tree_node_rcu_free,
            )
        };
    }

    /// `list_empty(&node->private_list)`.
    unsafe fn is_unlisted(this: *mut Node) -> bool {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            let list = &raw mut (*this).private_list;
            list.cast::<*mut c_void>().read_volatile() == list.cast()
        }
    }

    /// `INIT_LIST_HEAD(&node->private_list)`.
    unsafe fn init_list(this: *mut Node) {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            let list = &raw mut (*this).private_list;
            *list = [list.cast(); 2];
        }
    }
}

/// `radix_tree_descend()`: the offset of `index` in `parent`, and its entry.
///
/// # Safety
/// `parent` is a valid node.
#[inline(always)]
unsafe fn descend(parent: *mut Node, index: usize) -> (usize, *mut c_void) {
    // SAFETY: Guaranteed by the caller; the offset is in bounds.
    unsafe {
        let offset = index.wrapping_shr(c_uint::from((*parent).shift)) & MAP_MASK;
        (offset, deref(Node::slot(parent, offset)))
    }
}

fn root_tag(tag: c_uint) -> c_uint {
    1u32.wrapping_shl(tag.wrapping_add(ROOT_TAG_SHIFT))
}

/// # Safety
/// For this function and the next ones, `root` is valid, and the caller excludes
/// writers if the function writes.
unsafe fn root_tag_get(root: *const xarray, tag: c_uint) -> bool {
    // SAFETY: Guaranteed by the caller.
    unsafe { (*root).xa_flags & root_tag(tag) != 0 }
}

unsafe fn root_tag_set(root: *mut xarray, tag: c_uint) {
    // SAFETY: Guaranteed by the caller.
    unsafe { (*root).xa_flags |= root_tag(tag) };
}

unsafe fn root_tag_clear(root: *mut xarray, tag: c_uint) {
    // SAFETY: Guaranteed by the caller.
    unsafe { (*root).xa_flags &= !root_tag(tag) };
}

unsafe fn is_idr(root: *const xarray) -> bool {
    // SAFETY: Guaranteed by the caller.
    unsafe { (*root).xa_flags & ROOT_IS_IDR != 0 }
}

/// `radix_tree_load_root()`: the entry at the top, the maximum index and the shift.
#[inline(always)]
unsafe fn load_root(root: *const xarray) -> (*mut c_void, usize, c_uint) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let entry = deref(&raw const (*root).xa_head);
        if is_internal(entry) {
            let node = to_node(entry);
            let shift = c_uint::from((*node).shift);
            return (entry, shift_maxindex(shift), shift + MAP_SHIFT);
        }
        (entry, 0, 0)
    }
}

/// `radix_tree_node_alloc()`.
///
/// This assumes that the caller has performed appropriate preallocation, and
/// that the caller has pinned this thread of control to the current CPU.
///
/// # Safety
/// `root` is valid and `parent` is null or a valid node.
unsafe fn node_alloc(
    gfp: Gfp,
    parent: *mut Node,
    root: *mut xarray,
    shift: c_uint,
    offset: usize,
    count: u8,
) -> *mut Node {
    // SAFETY: The caller holds the lock of the pool if it has preloaded. The new
    // node is only used here.
    unsafe {
        let mut ret: *mut Node;

        // Preload code isn't irq safe and it doesn't make sense to use
        // preloading during an interrupt anyway as all the allocations have
        // to be atomic. So just do normal allocation when in interrupt.
        if !can_block(gfp) && !lupos_radix_tree_in_interrupt() {
            // Even if the caller has preloaded, try to allocate from the
            // cache first for the new node to get accounted to the memory
            // cgroup.
            ret = lupos_radix_tree_alloc(gfp | GFP_NOWARN).cast();
            if ret.is_null() {
                // Provided the caller has preloaded here, we will always
                // succeed in getting a node here.
                let pool: *mut Pool = lupos_radix_tree_this_pool().cast();
                if (*pool).nr != 0 {
                    ret = (*pool).nodes.cast();
                    (*pool).nodes = (*ret).parent.cast();
                    (*pool).nr -= 1;
                }
                // Update the allocation stack trace as this is more useful
                // for debugging.
                #[cfg(CONFIG_DEBUG_KMEMLEAK)]
                kmemleak_update_trace(ret.cast());
            }
        } else {
            ret = lupos_radix_tree_alloc(gfp).cast();
        }

        bug_on(is_internal(ret.cast()));
        if !ret.is_null() {
            (*ret).shift = shift as u8;
            (*ret).offset = offset as u8;
            (*ret).count = count;
            (*ret).nr_values = 0;
            (*ret).parent = parent;
            (*ret).array = root;
        }
        ret
    }
}

/// Free a node after a grace period.
///
/// # Safety
/// `head` is the `rcu_head` of a node that nothing uses.
#[no_mangle]
pub unsafe extern "C" fn radix_tree_node_rcu_free(head: *mut c_void) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let node: *mut Node = head
            .byte_sub(core::mem::offset_of!(Node, private_list))
            .cast();

        // Must only free zeroed nodes into the slab. We can be left with
        // non-NULL entries by free_nodes(), so clear the entries and tags here.
        (*node).slots = [null_mut(); MAP_SIZE];
        (*node).tags = [0; MAX_TAGS];
        Node::init_list(node);

        kmem_cache_free(radix_tree_node_cachep, node.cast());
    }
}

/// `__radix_tree_preload()`.
///
/// Load up this CPU's pool with sufficient nodes to ensure that the addition of
/// a single element in the tree cannot fail. On success, return zero, with
/// the pool locked. On error, return -ENOMEM with the pool not locked.
///
/// To make use of this facility, the radix tree must be initialised without
/// __GFP_DIRECT_RECLAIM being passed to INIT_RADIX_TREE().
fn preload(gfp: Gfp, nr: c_uint) -> c_int {
    // Nodes preloaded by one cgroup can be used by another cgroup, so
    // they should never be accounted to any particular memory cgroup.
    let gfp = gfp & !GFP_ACCOUNT;

    // SAFETY: The pool is only used with its lock, and is looked up again after
    // each time that it was unlocked. The nodes in it are free.
    unsafe {
        lupos_radix_tree_pool_lock();
        let mut pool: *mut Pool = lupos_radix_tree_this_pool().cast();
        while (*pool).nr < nr {
            lupos_radix_tree_pool_unlock();
            let node: *mut Node = lupos_radix_tree_alloc(gfp).cast();
            if node.is_null() {
                return -ENOMEM;
            }
            lupos_radix_tree_pool_lock();
            pool = lupos_radix_tree_this_pool().cast();
            if (*pool).nr < nr {
                (*node).parent = (*pool).nodes.cast();
                (*pool).nodes = node.cast();
                (*pool).nr += 1;
            } else {
                kmem_cache_free(radix_tree_node_cachep, node.cast());
            }
        }
    }
    0
}

/// Preload nodes for `radix_tree_insert()`.
///
/// On success, return zero, with preemption disabled. On error, return -ENOMEM
/// with preemption not disabled.
#[no_mangle]
pub extern "C" fn radix_tree_preload(gfp: Gfp) -> c_int {
    // Warn on non-sensical use...
    warn_on_once!(!can_block(gfp));
    preload(gfp, PRELOAD_SIZE)
}

/// The same as above function, except we don't guarantee preloading happens.
///
/// We do it, if we decide it helps. On success, return zero with preemption
/// disabled. On error, return -ENOMEM with preemption not disabled.
#[no_mangle]
pub extern "C" fn radix_tree_maybe_preload(gfp: Gfp) -> c_int {
    if can_block(gfp) {
        return preload(gfp, PRELOAD_SIZE);
    }
    // Preloading doesn't help anything with this gfp mask, skip it
    // SAFETY: The caller unlocks the pool with radix_tree_preload_end().
    unsafe { lupos_radix_tree_pool_lock() };
    0
}

/// Preload for idr_alloc().
///
/// Preallocate memory to use for the next call to idr_alloc(). This function
/// returns with preemption disabled. It will be enabled by idr_preload_end().
#[no_mangle]
pub extern "C" fn idr_preload(gfp: Gfp) {
    if preload(gfp, IDR_PRELOAD_SIZE) != 0 {
        // SAFETY: The caller unlocks the pool with idr_preload_end().
        unsafe { lupos_radix_tree_pool_lock() };
    }
}

/// `radix_tree_extend()`: extend a radix tree so it can store key `index`.
///
/// Returns the shift above the top, or an error.
///
/// # Safety
/// `root` is valid and the caller excludes writers.
unsafe fn extend(
    root: *mut xarray,
    gfp: Gfp,
    index: usize,
    mut shift: c_uint,
) -> Result<c_uint, c_int> {
    // Figure out what the shift should be.
    let mut maxshift = shift;
    while index > shift_maxindex(maxshift) {
        maxshift += MAP_SHIFT;
    }

    // SAFETY: Guaranteed by the caller. The entry in the root is a valid entry.
    unsafe {
        let mut entry = deref(&raw const (*root).xa_head);
        if entry.is_null() && (!is_idr(root) || root_tag_get(root, IDR_FREE)) {
            return Ok(maxshift + MAP_SHIFT);
        }

        while shift <= maxshift {
            let node = node_alloc(gfp, null_mut(), root, shift, 0, 1);
            if node.is_null() {
                return Err(-ENOMEM);
            }

            if is_idr(root) {
                Node::tag_set_all(node, IDR_FREE);
                if !root_tag_get(root, IDR_FREE) {
                    Node::tag_clear(node, IDR_FREE, 0);
                    root_tag_set(root, IDR_FREE);
                }
            } else {
                // Propagate the aggregated tag info to the new child
                for tag in 0..MAX_TAGS as c_uint {
                    if root_tag_get(root, tag) {
                        Node::tag_set(node, tag, 0);
                    }
                }
            }

            bug_on(shift > usize::BITS);
            if is_internal(entry) {
                (*to_node(entry)).parent = node;
            } else if is_value(entry) {
                // Moving a value entry root->xa_head to a node
                (*node).nr_values = 1;
            }
            // entry was already in the radix tree, so we do not need
            // rcu_assign_pointer here
            (*node).slots[0] = entry;
            entry = to_entry(node);
            assign(&raw mut (*root).xa_head, entry);
            shift += MAP_SHIFT;
        }
    }
    Ok(maxshift + MAP_SHIFT)
}

/// `radix_tree_shrink()`: shrink the radix tree to its minimum height.
///
/// # Safety
/// `root` is valid and the caller excludes writers.
unsafe fn shrink(root: *mut xarray) -> bool {
    let mut shrunk = false;

    // SAFETY: Guaranteed by the caller.
    unsafe {
        loop {
            let entry = deref(&raw const (*root).xa_head);
            if !is_internal(entry) {
                break;
            }
            let node = to_node(entry);

            // The candidate node has more than one child, or its child
            // is not at the leftmost slot, we cannot shrink.
            if (*node).count != 1 {
                break;
            }
            let child = deref(Node::slot(node, 0));
            if child.is_null() {
                break;
            }

            // For an IDR, we must not shrink entry 0 into the root in
            // case somebody calls idr_replace() with a pointer that
            // appears to be an internal entry
            if (*node).shift == 0 && is_idr(root) {
                break;
            }

            if is_internal(child) {
                (*to_node(child)).parent = null_mut();
            }

            // We don't need rcu_assign_pointer(), since we are simply
            // moving the node from one part of the tree to another: if it
            // was safe to dereference the old pointer to it
            // (node->slots[0]), it will be safe to dereference the new
            // one (root->xa_head) as far as dependent read barriers go.
            (&raw mut (*root).xa_head).write_volatile(child);
            if is_idr(root) && !Node::tag_get(node, IDR_FREE, 0) {
                root_tag_clear(root, IDR_FREE);
            }

            // We have a dilemma here. The node's slot[0] must not be
            // NULLed in case there are concurrent lookups expecting to
            // find the item. However if this was a bottom-level node,
            // then it may be subject to the slot pointer being visible
            // to callers dereferencing it. If item corresponding to
            // slot[0] is subsequently deleted, these callers would expect
            // their slot to become empty sooner or later.
            //
            // For example, lockless pagecache will look up a slot, deref
            // the page pointer, and if the page has 0 refcount it means it
            // was concurrently deleted from pagecache so try the deref
            // again. Fortunately there is already a requirement for logic
            // to retry the entire slot lookup -- the indirect pointer
            // problem (replacing direct root node with an indirect pointer
            // also results in a stale slot). So tag the slot as indirect
            // to force callers to retry.
            (*node).count = 0;
            if !is_internal(child) {
                Node::slot(node, 0).write_volatile(RETRY);
            }

            warn_on_once!(!Node::is_unlisted(node));
            Node::free(node);
            shrunk = true;
        }
    }
    shrunk
}

/// Free this node and its parents if they are empty, and shrink the tree.
///
/// # Safety
/// `node` is a valid node of `root` and the caller excludes writers.
unsafe fn delete_node(root: *mut xarray, mut node: *mut Node) -> bool {
    let mut deleted = false;

    // SAFETY: Guaranteed by the caller.
    unsafe {
        while !node.is_null() {
            if (*node).count != 0 {
                if to_entry(node) == deref(&raw const (*root).xa_head) {
                    deleted |= shrink(root);
                }
                return deleted;
            }

            let parent = (*node).parent;
            if !parent.is_null() {
                Node::slot(parent, usize::from((*node).offset)).write_volatile(null_mut());
                (*parent).count = (*parent).count.wrapping_sub(1);
            } else {
                // Shouldn't the tags already have all been cleared
                // by the caller?
                if !is_idr(root) {
                    (*root).xa_flags &= (1 << ROOT_TAG_SHIFT) - 1;
                }
                (&raw mut (*root).xa_head).write_volatile(null_mut());
            }

            warn_on_once!(!Node::is_unlisted(node));
            Node::free(node);
            deleted = true;

            node = parent;
        }
    }
    deleted
}

/// `__radix_tree_create()`: create a slot in a radix tree.
///
/// Create, if necessary, and return the node and slot for an item at position
/// `index`. Until there is more than one item in the tree, no nodes are allocated
/// and the head of the root is used as a direct slot instead of pointing to a node,
/// in which case the node will be null.
///
/// # Safety
/// `root` is valid and the caller excludes writers.
unsafe fn create(root: *mut xarray, index: usize) -> Result<(*mut Node, Slot), c_int> {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let gfp = (*root).xa_flags & ROOT_GFP_MASK;
        let mut node: *mut Node = null_mut();
        let mut slot = &raw mut (*root).xa_head;
        let mut offset = 0;
        let (mut child, maxindex, mut shift) = load_root(root);

        // Make sure the tree is high enough.
        if index > maxindex {
            shift = extend(root, gfp, index, shift)?;
            child = deref(&raw const (*root).xa_head);
        }

        while shift > 0 {
            shift -= MAP_SHIFT;
            if child.is_null() {
                // Have to add a child node.
                let new = node_alloc(gfp, node, root, shift, offset, 0);
                if new.is_null() {
                    return Err(-ENOMEM);
                }
                child = to_entry(new);
                assign(slot, child);
                if !node.is_null() {
                    (*node).count = (*node).count.wrapping_add(1);
                }
            } else if !is_internal(child) {
                break;
            }

            // Go a level down
            node = to_node(child);
            (offset, child) = descend(node, index);
            slot = Node::slot(node, offset);
        }
        Ok((node, slot))
    }
}

/// `radix_tree_free_nodes()`: free this node and any nodes below it.
///
/// The tree is presumed to not need shrinking, and any user data in the tree is
/// presumed to not need a destructor called on it. If we need to add a destructor,
/// we can add that functionality later. Note that we may not clear tags or slots
/// from the tree as an RCU walker may still have a pointer into this subtree. We
/// could replace the entries with RETRY, but we'll still have to clear those in
/// rcu_free.
///
/// # Safety
/// `top` is a valid node and the caller excludes writers.
unsafe fn free_nodes(top: *mut Node) {
    let mut offset = 0;
    let mut child = top;

    // SAFETY: Guaranteed by the caller. A node is only freed once the walk has left
    // it.
    unsafe {
        loop {
            let entry = deref(Node::slot(child, offset));
            if is_node(entry) && (*child).shift != 0 {
                child = to_node(entry);
                offset = 0;
                continue;
            }
            offset += 1;
            while offset == MAP_SIZE {
                let old = child;
                offset = usize::from((*child).offset) + 1;
                child = (*child).parent;
                warn_on_once!(!Node::is_unlisted(old));
                Node::free(old);
                if old == top {
                    return;
                }
            }
        }
    }
}

/// Insert an item into the radix tree at position `index`.
///
/// # Safety
/// `root` is valid and the caller excludes writers.
#[no_mangle]
pub unsafe extern "C" fn radix_tree_insert(
    root: *mut xarray,
    index: usize,
    item: *mut c_void,
) -> c_int {
    bug_on(is_internal(item));

    // SAFETY: Guaranteed by the caller.
    unsafe {
        let (node, slot) = match create(root, index) {
            Ok(place) => place,
            Err(error) => return error,
        };

        if !(*slot).is_null() {
            return -EEXIST;
        }
        assign(slot, item);
        if node.is_null() {
            bug_on((*root).xa_flags >> ROOT_TAG_SHIFT != 0);
            return 0;
        }

        (*node).count = (*node).count.wrapping_add(1);
        if is_value(item) {
            (*node).nr_values = (*node).nr_values.wrapping_add(1);
        }
        let offset = Node::offset_of(node, slot);
        for tag in 0..MAX_TAGS as c_uint {
            bug_on(Node::tag_get(node, tag, offset));
        }
    }
    0
}

/// The item at `index` with its node and its slot, or nothing if the tree is not
/// high enough. The item may be null.
///
/// # Safety
/// `root` is valid. The caller is in an RCU read side section or excludes writers.
#[inline(always)]
unsafe fn lookup(root: *const xarray, index: usize) -> Option<(*mut c_void, *mut Node, Slot)> {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        'restart: loop {
            let mut parent = null_mut();
            let mut slot = (&raw const (*root).xa_head).cast_mut();
            let (mut entry, maxindex, _) = load_root(root);
            if index > maxindex {
                return None;
            }

            while is_internal(entry) {
                parent = to_node(entry);
                let offset;
                (offset, entry) = descend(parent, index);
                slot = Node::slot(parent, offset);
                if entry == RETRY {
                    continue 'restart;
                }
                if (*parent).shift == 0 {
                    break;
                }
            }
            return Some((entry, parent, slot));
        }
    }
}

/// Lookup an item in a radix tree.
///
/// Lookup and return the item at position `index` in the radix tree, with its node
/// and its slot.
///
/// Until there is more than one item in the tree, no nodes are allocated and the
/// head of the root is used as a direct slot instead of pointing to a node, in which
/// case the node will be null.
///
/// # Safety
/// `root` is valid, and `nodep` and `slotp` are null or valid for writes. The caller
/// is in an RCU read side section or excludes writers.
#[no_mangle]
pub unsafe extern "C" fn __radix_tree_lookup(
    root: *const xarray,
    index: usize,
    nodep: *mut *mut Node,
    slotp: *mut Slot,
) -> *mut c_void {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let Some((entry, node, slot)) = lookup(root, index) else {
            return null_mut();
        };
        if !nodep.is_null() {
            *nodep = node;
        }
        if !slotp.is_null() {
            *slotp = slot;
        }
        entry
    }
}

/// Lookup a slot in a radix tree.
///
/// Returns the slot corresponding to the position `index`. This is useful for
/// update-if-exists operations.
///
/// This function can be called under rcu_read_lock iff the slot is not
/// modified by radix_tree_replace_slot, otherwise it must be called
/// exclusive from other writers. Any dereference of the slot must be done
/// using radix_tree_deref_slot.
///
/// # Safety
/// `root` is valid. The caller is in an RCU read side section or excludes writers.
#[no_mangle]
pub unsafe extern "C" fn radix_tree_lookup_slot(root: *const xarray, index: usize) -> Slot {
    // SAFETY: Guaranteed by the caller.
    match unsafe { lookup(root, index) } {
        Some((entry, _, slot)) if !entry.is_null() => slot,
        _ => null_mut(),
    }
}

/// Perform lookup operation on a radix tree.
///
/// This function can be called under rcu_read_lock, however the caller must manage
/// lifetimes of leaf nodes (eg. RCU may also be used to free them safely). No RCU
/// barriers are required to access or modify the returned item, however.
///
/// # Safety
/// `root` is valid. The caller is in an RCU read side section or excludes writers.
#[no_mangle]
pub unsafe extern "C" fn radix_tree_lookup(root: *const xarray, index: usize) -> *mut c_void {
    // SAFETY: Guaranteed by the caller.
    unsafe { lookup(root, index) }.map_or(null_mut(), |(entry, ..)| entry)
}

/// `replace_slot()`.
///
/// # Safety
/// `slot` is a valid slot of `node`, which may be null, and the caller excludes
/// writers.
unsafe fn replace_slot(slot: Slot, item: *mut c_void, node: *mut Node, count: i8, values: i8) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if !node.is_null() {
            (*node).count = (*node).count.wrapping_add_signed(count);
            (*node).nr_values = (*node).nr_values.wrapping_add_signed(values);
        }
        assign(slot, item);
    }
}

/// `node_tag_get()`: the tag in the node, or in the root if there is no node.
///
/// # Safety
/// `root` is valid and `node` is null or a valid node.
unsafe fn node_tag_get(root: *const xarray, node: *const Node, tag: c_uint, offset: usize) -> bool {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if !node.is_null() {
            return Node::tag_get(node, tag, offset);
        }
        root_tag_get(root, tag)
    }
}

/// `calculate_count()`: how much this replacement changes the count of the node.
///
/// IDR users want to be able to store NULL in the tree, so if the slot isn't
/// free, don't adjust the count, even if it's transitioning between NULL and
/// non-NULL. For the IDA, we mark slots as being IDR_FREE while they still
/// have empty bits, but it only stores NULL in slots when they're being
/// deleted.
///
/// # Safety
/// `slot` is a valid slot of `node` or of `root`.
unsafe fn calculate_count(
    root: *mut xarray,
    node: *mut Node,
    slot: Slot,
    item: *mut c_void,
    old: *mut c_void,
) -> i8 {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if is_idr(root) {
            if !node_tag_get(root, node, IDR_FREE, Node::offset_of(node, slot)) {
                return 0;
            }
            if old.is_null() {
                return 1;
            }
        }
    }
    i8::from(!item.is_null()) - i8::from(!old.is_null())
}

/// Replace item in a slot.
///
/// For use with __radix_tree_lookup(). Caller must hold tree write locked
/// across slot lookup and replacement.
///
/// # Safety
/// `slot` is a valid slot of `node`, or of `root` if `node` is null.
#[no_mangle]
pub unsafe extern "C" fn __radix_tree_replace(
    root: *mut xarray,
    node: *mut Node,
    slot: Slot,
    item: *mut c_void,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let old = deref(slot);
        let values = i8::from(is_value(item)) - i8::from(is_value(old));
        let count = calculate_count(root, node, slot, item, old);

        // This function supports replacing value entries and
        // deleting entries, but that needs accounting against the
        // node unless the slot is root->xa_head.
        warn_on_once!(
            node.is_null() && slot != &raw mut (*root).xa_head && (count != 0 || values != 0)
        );
        replace_slot(slot, item, node, count, values);

        delete_node(root, node);
    }
}

/// Replace item in a slot.
///
/// For use with radix_tree_lookup_slot() and radix_tree_gang_lookup_tag_slot().
/// Caller must hold tree write locked across slot lookup and replacement.
///
/// NOTE: This cannot be used to switch between non-entries (empty slots),
/// regular entries, and value entries, as that requires accounting
/// inside the radix tree node. When switching from one type of entry or
/// deleting, use __radix_tree_lookup() and __radix_tree_replace() or
/// radix_tree_iter_replace().
///
/// # Safety
/// `slot` is a valid slot of `root`.
#[no_mangle]
pub unsafe extern "C" fn radix_tree_replace_slot(root: *mut xarray, slot: Slot, item: *mut c_void) {
    // SAFETY: Guaranteed by the caller.
    unsafe { __radix_tree_replace(root, null_mut(), slot, item) };
}

/// Replace item in a slot.
///
/// For use with radix_tree_for_each_slot(). Caller must hold tree write locked.
///
/// # Safety
/// `slot` is the current slot of `iter` in `root`.
#[no_mangle]
pub unsafe extern "C" fn radix_tree_iter_replace(
    root: *mut xarray,
    iter: *const Iter,
    slot: Slot,
    item: *mut c_void,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe { __radix_tree_replace(root, (*iter).node, slot, item) };
}

/// `node_tag_set()`: tag this slot and its parents.
///
/// # Safety
/// `node` is null or a valid node of `root`, and the caller excludes writers.
unsafe fn node_tag_set(root: *mut xarray, mut node: *mut Node, tag: c_uint, mut offset: usize) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        while !node.is_null() {
            if Node::tag_get(node, tag, offset) {
                return;
            }
            Node::tag_set(node, tag, offset);
            offset = usize::from((*node).offset);
            node = (*node).parent;
        }

        if !root_tag_get(root, tag) {
            root_tag_set(root, tag);
        }
    }
}

/// Set a tag on a radix tree node.
///
/// Set the search tag (which must be < RADIX_TREE_MAX_TAGS) corresponding to
/// `index` in the radix tree. From the root all the way down to the leaf node.
///
/// Returns the address of the tagged item. Setting a tag on a not-present
/// item is a bug.
///
/// # Safety
/// `root` is valid and the caller excludes writers.
#[no_mangle]
pub unsafe extern "C" fn radix_tree_tag_set(
    root: *mut xarray,
    index: usize,
    tag: c_uint,
) -> *mut c_void {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let (mut entry, maxindex, _) = load_root(root);
        bug_on(index > maxindex);

        while is_internal(entry) {
            let parent = to_node(entry);
            let offset;
            (offset, entry) = descend(parent, index);
            bug_on(entry.is_null());

            if !Node::tag_get(parent, tag, offset) {
                Node::tag_set(parent, tag, offset);
            }
        }

        // set the root's tag bit
        if !root_tag_get(root, tag) {
            root_tag_set(root, tag);
        }
        entry
    }
}

/// `node_tag_clear()`: clear the tag of this slot, and of the parents that have no
/// other tagged slots.
///
/// # Safety
/// `node` is null or a valid node of `root`, and the caller excludes writers.
unsafe fn node_tag_clear(root: *mut xarray, mut node: *mut Node, tag: c_uint, mut offset: usize) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        while !node.is_null() {
            if !Node::tag_get(node, tag, offset) {
                return;
            }
            Node::tag_clear(node, tag, offset);
            if (*node).tags[tag as usize] != 0 {
                return;
            }

            offset = usize::from((*node).offset);
            node = (*node).parent;
        }

        // clear the root's tag bit
        if root_tag_get(root, tag) {
            root_tag_clear(root, tag);
        }
    }
}

/// Clear a tag on a radix tree node.
///
/// Clear the search tag (which must be < RADIX_TREE_MAX_TAGS) corresponding to
/// `index` in the radix tree. If this causes the leaf node to have no tags set then
/// clear the tag in the next-to-leaf node, etc.
///
/// Returns the address of the tagged item on success, else NULL. ie:
/// has the same return value and semantics as radix_tree_lookup().
///
/// # Safety
/// `root` is valid and the caller excludes writers.
#[no_mangle]
pub unsafe extern "C" fn radix_tree_tag_clear(
    root: *mut xarray,
    index: usize,
    tag: c_uint,
) -> *mut c_void {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let (mut entry, maxindex, _) = load_root(root);
        if index > maxindex {
            return null_mut();
        }

        let mut parent = null_mut();
        let mut offset = 0;
        while is_internal(entry) {
            parent = to_node(entry);
            (offset, entry) = descend(parent, index);
        }

        if !entry.is_null() {
            node_tag_clear(root, parent, tag, offset);
        }
        entry
    }
}

/// Clear a tag on the current iterator entry.
///
/// # Safety
/// `iter` is an iterator of `root` and the caller excludes writers.
#[no_mangle]
pub unsafe extern "C" fn radix_tree_iter_tag_clear(
    root: *mut xarray,
    iter: *const Iter,
    tag: c_uint,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe { node_tag_clear(root, (*iter).node, tag, (*iter).index & MAP_MASK) };
}

/// Get a tag on a radix tree node.
///
/// Returns 0 if the tag is not present or not set, and 1 if it is set.
///
/// Note that the return value of this function may not be relied on, even if
/// the RCU lock is held, unless tag modification and node deletion are excluded
/// from concurrency.
///
/// # Safety
/// `root` is valid. The caller is in an RCU read side section or excludes writers.
#[no_mangle]
pub unsafe extern "C" fn radix_tree_tag_get(
    root: *const xarray,
    index: usize,
    tag: c_uint,
) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if !root_tag_get(root, tag) {
            return 0;
        }

        let (mut entry, maxindex, _) = load_root(root);
        if index > maxindex {
            return 0;
        }

        while is_internal(entry) {
            let parent = to_node(entry);
            let offset;
            (offset, entry) = descend(parent, index);

            if !Node::tag_get(parent, tag, offset) {
                return 0;
            }
            if entry == RETRY {
                break;
            }
        }
    }
    1
}

/// `set_iter_tags()`: the tags of the slots from `offset`.
///
/// # Safety
/// `node` is null or a valid node.
unsafe fn iter_tags(node: *const Node, offset: usize, tag: c_uint) -> usize {
    if node.is_null() {
        return 1;
    }
    // SAFETY: Guaranteed by the caller.
    unsafe { (*node).tags[tag as usize].wrapping_shr(offset as c_uint) }
}

/// Resume iterating when the chunk may be invalid.
///
/// # Safety
/// `iter` is a valid iterator.
#[no_mangle]
pub unsafe extern "C" fn radix_tree_iter_resume(_slot: Slot, iter: *mut Iter) -> Slot {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        (*iter).index = (*iter).index.wrapping_add(1);
        (*iter).next_index = (*iter).index;
        (*iter).tags = 0;
    }
    null_mut()
}

/// Find next chunk of slots for iteration.
///
/// `flags` are the RADIX_TREE_ITER_* flags and the tag index. Returns the first
/// slot of the chunk, or null if iteration is over.
///
/// # Safety
/// `root` and `iter` are valid. The caller is in an RCU read side section or excludes
/// writers.
#[no_mangle]
pub unsafe extern "C" fn radix_tree_next_chunk(
    root: *const xarray,
    iter: *mut Iter,
    flags: c_uint,
) -> Slot {
    let tag = flags & ITER_TAG_MASK;
    let tagged = flags & TAGGED != 0;

    // SAFETY: Guaranteed by the caller.
    unsafe {
        if tagged && !root_tag_get(root, tag) {
            return null_mut();
        }

        // Catch next_index overflow after ~0UL. iter->index never overflows
        // during iterating; it can be zero only at the beginning.
        // And we cannot overflow iter->next_index in a single step,
        // because RADIX_TREE_MAP_SHIFT < BITS_PER_LONG.
        //
        // This condition also used by radix_tree_next_slot() to stop
        // contiguous iterating, and forbid switching to the next chunk.
        let mut index = (*iter).next_index;
        if index == 0 && (*iter).index != 0 {
            return null_mut();
        }

        'restart: loop {
            let (mut child, maxindex, _) = load_root(root);
            if index > maxindex || child.is_null() {
                return null_mut();
            }

            if !is_internal(child) {
                // Single-slot tree
                (*iter).index = index;
                (*iter).next_index = maxindex + 1;
                (*iter).tags = 1;
                (*iter).node = null_mut();
                return (&raw const (*root).xa_head).cast_mut();
            }

            let mut node;
            let mut offset;
            loop {
                node = to_node(child);
                (offset, child) = descend(node, index);

                let hole = if tagged {
                    !Node::tag_get(node, tag, offset)
                } else {
                    child.is_null()
                };
                if hole {
                    // Hole detected
                    if flags & ITER_CONTIG != 0 {
                        return null_mut();
                    }

                    offset += 1;
                    if tagged {
                        offset = Node::next_tagged(node, tag, offset);
                    } else {
                        while offset < MAP_SIZE && deref(Node::slot(node, offset)).is_null() {
                            offset += 1;
                        }
                    }
                    index &= !Node::maxindex(node);
                    index = index.wrapping_add(offset.wrapping_shl(c_uint::from((*node).shift)));
                    // Overflow after ~0UL
                    if index == 0 {
                        return null_mut();
                    }
                    if offset == MAP_SIZE {
                        continue 'restart;
                    }
                    child = deref(Node::slot(node, offset));
                }

                if child.is_null() {
                    continue 'restart;
                }
                if child == RETRY || (*node).shift == 0 || !is_internal(child) {
                    break;
                }
            }

            // Update the iterator state
            let max = Node::maxindex(node);
            (*iter).index = (index & !max) | offset;
            (*iter).next_index = (index | max).wrapping_add(1);
            (*iter).node = node;

            if tagged {
                (*iter).tags = iter_tags(node, offset, tag);
            }
            return Node::slot(node, offset);
        }
    }
}

/// `radix_tree_next_chunk()`, for the iterator.
///
/// # Safety
/// The caller is in an RCU read side section or excludes writers.
pub(crate) unsafe fn next_chunk(root: *const xarray, iter: &mut Iter, flags: c_uint) -> Slot {
    // SAFETY: Guaranteed by the caller.
    unsafe { radix_tree_next_chunk(root, iter, flags) }
}

/// `radix_tree_gang_lookup()` and `radix_tree_gang_lookup_tag()`.
///
/// # Safety
/// `root` is valid and `results` is valid for `max_items` writes. The caller is in
/// an RCU read side section or excludes writers.
#[inline(always)]
unsafe fn gang_lookup(
    root: *const xarray,
    results: Slot,
    first_index: usize,
    max_items: c_uint,
    flags: c_uint,
) -> c_uint {
    let mut slots = Slots::new(root, first_index, flags);
    let mut ret = 0;

    // SAFETY: Guaranteed by the caller.
    unsafe {
        while ret < max_items {
            let slot = slots.next();
            if slot.is_null() {
                break;
            }
            let entry = deref(slot);
            *results.add(ret as usize) = entry;
            if entry.is_null() {
                continue;
            }
            if is_internal(entry) {
                slots.retry();
                continue;
            }
            ret += 1;
        }
    }
    ret
}

/// Perform multiple lookup on a radix tree.
///
/// Performs an index-ascending scan of the tree for present items. Places
/// them at `results` and returns the number of items which were placed there.
///
/// The implementation is naive.
///
/// Like radix_tree_lookup, radix_tree_gang_lookup may be called under
/// rcu_read_lock. In this case, rather than the returned results being
/// an atomic snapshot of the tree at a single point in time, the
/// semantics of an RCU protected gang lookup are as though multiple
/// radix_tree_lookups have been issued in individual locks, and results
/// stored in `results`.
///
/// # Safety
/// `root` is valid and `results` is valid for `max_items` writes. The caller is in
/// an RCU read side section or excludes writers.
#[no_mangle]
pub unsafe extern "C" fn radix_tree_gang_lookup(
    root: *const xarray,
    results: Slot,
    first_index: usize,
    max_items: c_uint,
) -> c_uint {
    // SAFETY: Guaranteed by the caller.
    unsafe { gang_lookup(root, results, first_index, max_items, 0) }
}

/// Perform multiple lookup on a radix tree based on a tag.
///
/// Performs an index-ascending scan of the tree for present items which
/// have the tag indexed by `tag` set. Places the items at `results` and
/// returns the number of items which were placed there.
///
/// # Safety
/// `root` is valid and `results` is valid for `max_items` writes. The caller is in
/// an RCU read side section or excludes writers.
#[no_mangle]
pub unsafe extern "C" fn radix_tree_gang_lookup_tag(
    root: *const xarray,
    results: Slot,
    first_index: usize,
    max_items: c_uint,
    tag: c_uint,
) -> c_uint {
    // SAFETY: Guaranteed by the caller.
    unsafe { gang_lookup(root, results, first_index, max_items, TAGGED | tag) }
}

/// Perform multiple slot lookup on a radix tree based on a tag.
///
/// Performs an index-ascending scan of the tree for present items which
/// have the tag indexed by `tag` set. Places the slots at `results` and
/// returns the number of slots which were placed there.
///
/// # Safety
/// `root` is valid and `results` is valid for `max_items` writes. The caller is in
/// an RCU read side section or excludes writers.
#[no_mangle]
pub unsafe extern "C" fn radix_tree_gang_lookup_tag_slot(
    root: *const xarray,
    results: *mut Slot,
    first_index: usize,
    max_items: c_uint,
    tag: c_uint,
) -> c_uint {
    let mut slots = Slots::new(root, first_index, TAGGED | tag);
    let mut ret = 0;

    // SAFETY: Guaranteed by the caller.
    unsafe {
        while ret < max_items {
            let slot = slots.next();
            if slot.is_null() {
                break;
            }
            *results.add(ret as usize) = slot;
            ret += 1;
        }
    }
    ret
}

/// `__radix_tree_delete()`.
///
/// # Safety
/// `slot` is a valid slot of `node`, or of `root` if `node` is null, and the caller
/// excludes writers.
unsafe fn delete(root: *mut xarray, node: *mut Node, slot: Slot) -> bool {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let values = -i8::from(is_value(deref(slot)));
        let offset = Node::offset_of(node, slot);

        if is_idr(root) {
            node_tag_set(root, node, IDR_FREE, offset);
        } else {
            for tag in 0..MAX_TAGS as c_uint {
                node_tag_clear(root, node, tag, offset);
            }
        }

        replace_slot(slot, null_mut(), node, -1, values);
        delete_node(root, node)
    }
}

/// Delete the entry at this iterator position.
///
/// Delete the entry at the position currently pointed to by the iterator.
/// This may result in the current node being freed; if it is, the iterator
/// is advanced so that it will not reference the freed memory. This
/// function may be called without any locking if there are no other threads
/// which can access this tree.
///
/// # Safety
/// `slot` is the current slot of `iter` in `root`, and the caller excludes writers.
#[no_mangle]
pub unsafe extern "C" fn radix_tree_iter_delete(root: *mut xarray, iter: *mut Iter, slot: Slot) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if delete(root, (*iter).node, slot) {
            (*iter).index = (*iter).next_index;
        }
    }
}

/// Delete an item from a radix tree.
///
/// Remove `item` at `index` from the radix tree rooted at `root`.
///
/// Return: the deleted entry, or NULL if it was not present
/// or the entry at the given `index` was not `item`.
///
/// # Safety
/// `root` is valid and the caller excludes writers.
#[no_mangle]
pub unsafe extern "C" fn radix_tree_delete_item(
    root: *mut xarray,
    index: usize,
    item: *mut c_void,
) -> *mut c_void {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let Some((entry, node, slot)) = lookup(root, index) else {
            return null_mut();
        };
        if entry.is_null()
            && (!is_idr(root) || node_tag_get(root, node, IDR_FREE, Node::offset_of(node, slot)))
        {
            return null_mut();
        }

        if !item.is_null() && entry != item {
            return null_mut();
        }

        delete(root, node, slot);
        entry
    }
}

/// Delete an entry from a radix tree.
///
/// Return: The deleted entry, or NULL if it was not present.
///
/// # Safety
/// `root` is valid and the caller excludes writers.
#[no_mangle]
pub unsafe extern "C" fn radix_tree_delete(root: *mut xarray, index: usize) -> *mut c_void {
    // SAFETY: Guaranteed by the caller.
    unsafe { radix_tree_delete_item(root, index, null_mut()) }
}

/// Test whether any items in the tree are tagged.
///
/// # Safety
/// `root` is valid.
#[no_mangle]
pub unsafe extern "C" fn radix_tree_tagged(root: *const xarray, tag: c_uint) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe { ((*root).xa_flags & root_tag(tag)) as c_int }
}

/// Find a free slot for an ID that is at least the `next_index` of the iterator and
/// at most `max`.
///
/// # Safety
/// `root` and `iter` are valid and the caller excludes writers.
#[no_mangle]
pub unsafe extern "C" fn idr_get_free(
    root: *mut xarray,
    iter: *mut Iter,
    gfp: Gfp,
    max: usize,
) -> Slot {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let mut node: *mut Node = null_mut();
        let mut slot = &raw mut (*root).xa_head;
        let mut start = (*iter).next_index;
        let mut offset = 0;

        'grow: loop {
            let (mut child, maxindex, mut shift) = load_root(root);
            if !root_tag_get(root, IDR_FREE) {
                start = start.max(maxindex.wrapping_add(1));
            }
            if start > max {
                return err_ptr(-ENOSPC);
            }

            if start > maxindex {
                shift = match extend(root, gfp, start, shift) {
                    Ok(shift) => shift,
                    Err(error) => return err_ptr(error),
                };
                child = deref(&raw const (*root).xa_head);
            }
            if start == 0 && shift == 0 {
                shift = MAP_SHIFT;
            }

            while shift != 0 {
                shift -= MAP_SHIFT;
                if child.is_null() {
                    // Have to add a child node.
                    let new = node_alloc(gfp, node, root, shift, offset, 0);
                    if new.is_null() {
                        return err_ptr(-ENOMEM);
                    }
                    Node::tag_set_all(new, IDR_FREE);
                    child = to_entry(new);
                    assign(slot, child);
                    if !node.is_null() {
                        (*node).count = (*node).count.wrapping_add(1);
                    }
                } else if !is_internal(child) {
                    break;
                }

                node = to_node(child);
                (offset, child) = descend(node, start);
                if !Node::tag_get(node, IDR_FREE, offset) {
                    offset = Node::next_tagged(node, IDR_FREE, offset + 1);
                    // next_index()
                    start = (start & !Node::maxindex(node))
                        .wrapping_add(offset.wrapping_shl(c_uint::from((*node).shift)));
                    if start > max || start == 0 {
                        return err_ptr(-ENOSPC);
                    }
                    while offset == MAP_SIZE {
                        offset = usize::from((*node).offset) + 1;
                        node = (*node).parent;
                        if node.is_null() {
                            continue 'grow;
                        }
                        shift = c_uint::from((*node).shift);
                    }
                    child = deref(Node::slot(node, offset));
                }
                slot = Node::slot(node, offset);
            }
            break;
        }

        (*iter).index = start;
        (*iter).next_index = if node.is_null() {
            1
        } else {
            max.min(start | Node::maxindex(node)).wrapping_add(1)
        };
        (*iter).node = node;
        (*iter).tags = iter_tags(node, offset, IDR_FREE);

        slot
    }
}

/// Release all internal memory from an IDR.
///
/// After this function is called, the IDR is empty, and may be reused or
/// the data structure containing it may be freed.
///
/// A typical clean-up sequence for objects stored in an idr tree will use
/// idr_for_each() to free all objects, if necessary, then idr_destroy() to
/// free the memory used to keep track of those objects.
///
/// # Safety
/// `idr` is valid and the caller excludes writers.
#[no_mangle]
pub unsafe extern "C" fn idr_destroy(idr: *mut idr) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let root = &raw mut (*idr).idr_rt;
        let entry = deref(&raw const (*root).xa_head);
        if is_internal(entry) {
            free_nodes(to_node(entry));
        }
        (&raw mut (*root).xa_head).write_volatile(null_mut());
        root_tag_set(root, IDR_FREE);
    }
}

/// `radix_tree_node_ctor()`: the constructor of the slab.
///
/// # Safety
/// `node` is valid for writes of a node.
#[no_mangle]
pub unsafe extern "C" fn lupos_radix_tree_node_ctor(node: *mut c_void) {
    let node: *mut Node = node.cast();

    // SAFETY: Guaranteed by the caller.
    unsafe {
        node.write_bytes(0, 1);
        Node::init_list(node);
    }
}

/// `radix_tree_cpu_dead()`: free the per-cpu pool of preloaded nodes.
#[no_mangle]
pub extern "C" fn lupos_radix_tree_cpu_dead(cpu: c_uint) -> c_int {
    // SAFETY: The CPU is dead, so nothing else uses its pool.
    unsafe {
        let pool: *mut Pool = lupos_radix_tree_pool_of(cpu).cast();
        while (*pool).nr != 0 {
            let node: *mut Node = (*pool).nodes.cast();
            (*pool).nodes = (*node).parent.cast();
            kmem_cache_free(radix_tree_node_cachep, node.cast());
            (*pool).nr -= 1;
        }
    }
    0
}
