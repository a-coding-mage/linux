// SPDX-License-Identifier: GPL-2.0-only
//! Interval trees: `INTERVAL_TREE_DEFINE()` of include/linux/interval_tree_generic.h
//! for `struct interval_tree_node`, and the iterator over used and unused spans.

use super::rbtree::{erase_cached, insert_cached, parent, Augment, RbNode, RbRootCached};
#[cfg(CONFIG_INTERVAL_TREE_SPAN_ITER)]
use core::ffi::c_int;
use core::ffi::c_ulong;
use core::ptr::null_mut;

/// `struct interval_tree_node`.
#[repr(C)]
pub struct Node {
    rb: RbNode,
    /// Start of interval.
    start: c_ulong,
    /// Last location _in_ interval.
    last: c_ulong,
    /// The largest `last` of this node and all below it.
    subtree_last: c_ulong,
}

/// The node that contains this tree node, which is its first field.
#[inline(always)]
fn entry(rb: *mut RbNode) -> *mut Node {
    rb.cast()
}

/// `interval_tree_augment`.
struct SubtreeLast;

impl SubtreeLast {
    /// The largest `last` of `node` and its children's subtrees.
    ///
    /// # Safety
    /// `node` is in a tree.
    #[inline(always)]
    unsafe fn compute(node: *const Node) -> c_ulong {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            let mut max = (*node).last;

            for child in [(*node).rb.left, (*node).rb.right] {
                if !child.is_null() {
                    max = max.max((*entry(child)).subtree_last);
                }
            }
            max
        }
    }
}

impl Augment for SubtreeLast {
    #[inline(always)]
    unsafe fn propagate(mut rb: *mut RbNode, stop: *mut RbNode) {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            while rb != stop {
                let node = entry(rb);
                let max = Self::compute(node);
                if (*node).subtree_last == max {
                    break;
                }
                (*node).subtree_last = max;
                rb = parent(rb);
            }
        }
    }

    #[inline(always)]
    unsafe fn copy(old: *mut RbNode, new: *mut RbNode) {
        // SAFETY: Guaranteed by the caller.
        unsafe { (*entry(new)).subtree_last = (*entry(old)).subtree_last }
    }

    unsafe extern "C" fn rotate(old: *mut RbNode, new: *mut RbNode) {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            Self::copy(old, new);
            (*entry(old)).subtree_last = Self::compute(entry(old));
        }
    }
}

/// # Safety
/// `node` is not in a tree and the caller may change the tree of `root`.
#[no_mangle]
pub unsafe extern "C" fn interval_tree_insert(node: *mut Node, root: *mut RbRootCached) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let mut link = &raw mut (*root).node;
        let mut above = null_mut();
        let (start, last) = ((*node).start, (*node).last);
        let mut leftmost = true;

        while !(*link).is_null() {
            above = *link;
            let parent = entry(above);
            if (*parent).subtree_last < last {
                (*parent).subtree_last = last;
            }
            if start < (*parent).start {
                link = &raw mut (*parent).rb.left;
            } else {
                link = &raw mut (*parent).rb.right;
                leftmost = false;
            }
        }

        (*node).subtree_last = last;
        insert_cached::<SubtreeLast>(&raw mut (*node).rb, above, link, root, leftmost);
    }
}

/// # Safety
/// `node` is in the tree of `root`, which the caller may change.
#[no_mangle]
pub unsafe extern "C" fn interval_tree_remove(node: *mut Node, root: *mut RbRootCached) {
    // SAFETY: Guaranteed by the caller.
    unsafe { erase_cached::<SubtreeLast>(&raw mut (*node).rb, root) }
}

/// Iterate over intervals intersecting [start;last]
///
/// Note that a node's interval intersects [start;last] iff:
///   Cond1: node.start <= last
/// and
///   Cond2: start <= node.last
///
/// Returns the leftmost match below `node`, whose subtree has a node with Cond2.
///
/// # Safety
/// `node` is in a tree that does not change.
#[no_mangle]
pub unsafe extern "C" fn interval_tree_subtree_search(
    mut node: *mut Node,
    start: c_ulong,
    last: c_ulong,
) -> *mut Node {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        loop {
            // Loop invariant: start <= node.subtree_last
            // (Cond2 is satisfied by one of the subtree nodes)
            let left = entry((*node).rb.left);
            if !left.is_null() && start <= (*left).subtree_last {
                // Some nodes in left subtree satisfy Cond2.
                // Iterate to find the leftmost such node N.
                // If it also satisfies Cond1, that's the
                // match we are looking for. Otherwise, there
                // is no matching interval as nodes to the
                // right of N can't satisfy Cond1 either.
                node = left;
                continue;
            }
            if (*node).start > last {
                return null_mut();
            }
            if start <= (*node).last {
                return node;
            }
            // Cond2 is satisfied by a node in the right subtree.
            node = entry((*node).rb.right);
        }
    }
}

/// # Safety
/// The tree of `root` does not change.
#[no_mangle]
pub unsafe extern "C" fn interval_tree_iter_first(
    root: *mut RbRootCached,
    start: c_ulong,
    last: c_ulong,
) -> *mut Node {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let node = entry((*root).node);

        // Fastpath range intersection/overlap between A: [a0, a1] and
        // B: [b0, b1] is given by:
        //
        //         a0 <= b1 && b0 <= a1
        //
        //  ... where A holds the lock range and B holds the smallest
        // 'start' and largest 'last' in the tree. For the later, we
        // rely on the root node, which by augmented interval tree
        // property, holds the largest value in its last-in-subtree.
        // This allows mitigating some of the tree walk overhead for
        // for non-intersecting ranges, maintained and consulted in O(1).
        if node.is_null() || (*node).subtree_last < start || (*entry((*root).leftmost)).start > last
        {
            return null_mut();
        }

        interval_tree_subtree_search(node, start, last)
    }
}

/// # Safety
/// `node` is in a tree that does not change, and overlaps [start;last].
#[no_mangle]
pub unsafe extern "C" fn interval_tree_iter_next(
    mut node: *mut Node,
    start: c_ulong,
    last: c_ulong,
) -> *mut Node {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let mut rb = (*node).rb.right;

        loop {
            // Loop invariants:
            //   Cond1: node.start <= last
            //   rb == node.rb.right
            //
            // First, search right subtree if suitable
            if !rb.is_null() && start <= (*entry(rb)).subtree_last {
                return interval_tree_subtree_search(entry(rb), start, last);
            }

            // Move up the tree until we come from a node's left child
            loop {
                let prev = &raw mut (*node).rb;
                let above = parent(prev);
                if above.is_null() {
                    return null_mut();
                }
                node = entry(above);
                rb = (*node).rb.right;
                if prev != rb {
                    break;
                }
            }

            // Check if the node intersects [start;last]
            if last < (*node).start {
                return null_mut();
            }
            if start <= (*node).last {
                return node;
            }
        }
    }
}

/// `struct interval_tree_span_iter`. In C, the start and the last index each have
/// two names, for a hole and for a used span.
#[cfg(CONFIG_INTERVAL_TREE_SPAN_ITER)]
#[repr(C)]
pub struct SpanIter {
    nodes: [*mut Node; 2],
    first_index: c_ulong,
    last_index: c_ulong,
    start: c_ulong,
    last: c_ulong,
    is_hole: c_int,
}

#[cfg(CONFIG_INTERVAL_TREE_SPAN_ITER)]
impl SpanIter {
    fn set(&mut self, is_hole: bool, start: c_ulong, last: c_ulong) {
        self.start = start;
        self.last = last;
        self.is_hole = is_hole.into();
    }

    /// Roll nodes[1] into nodes[0] by advancing nodes[1] to the end of a contiguous
    /// span of nodes. This makes nodes[0].last the end of that contiguous used span
    /// of indexes that started at the original nodes[1].start.
    ///
    /// If there is an interior hole, nodes[1] is now the first node starting the
    /// next used span. A hole span is between nodes[0].last and nodes[1].start.
    ///
    /// If there is a tailing hole, nodes[1] is now null. A hole span is between
    /// nodes[0].last and last_index.
    ///
    /// If the contiguous used range span to last_index, nodes[1] is set to null.
    ///
    /// # Safety
    /// nodes[1] is in a tree that does not change.
    unsafe fn next_gap(&mut self) {
        let mut cur = self.nodes[1];
        let mut end = cur;

        // SAFETY: Guaranteed by the caller.
        unsafe {
            loop {
                if (*cur).last > (*end).last {
                    end = cur;
                }
                cur = interval_tree_iter_next(cur, self.first_index, self.last_index);
                if cur.is_null()
                    || ((*end).last < (*cur).start && (*end).last.wrapping_add(1) != (*cur).start)
                {
                    break;
                }
            }
        }
        self.nodes = [end, cur];
    }

    /// Set the end of the used span that ends with nodes[0].
    ///
    /// # Safety
    /// nodes[0] is in a tree that does not change.
    unsafe fn finish_used(&mut self, start: c_ulong) {
        // SAFETY: Guaranteed by the caller.
        let mut last = unsafe { (*self.nodes[0]).last };

        if last >= self.last_index {
            last = self.last_index;
            self.nodes = [null_mut(); 2];
        }
        self.set(false, start, last);
    }
}

/// # Safety
/// `iter` is valid for writes and the tree of `itree` does not change.
#[cfg(CONFIG_INTERVAL_TREE_SPAN_ITER)]
#[no_mangle]
pub unsafe extern "C" fn interval_tree_span_iter_first(
    iter: *mut SpanIter,
    itree: *mut RbRootCached,
    first_index: c_ulong,
    last_index: c_ulong,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let iter = &mut *iter;
        let node = interval_tree_iter_first(itree, first_index, last_index);

        iter.first_index = first_index;
        iter.last_index = last_index;
        iter.nodes = [null_mut(), node];
        if node.is_null() {
            // No nodes intersect the span, whole span is hole.
            iter.set(true, first_index, last_index);
        } else if (*node).start > first_index {
            // Leading hole on first iteration.
            iter.set(true, first_index, (*node).start - 1);
            iter.next_gap();
        } else {
            // Starting inside a used.
            iter.next_gap();
            iter.finish_used(first_index);
        }
    }
}

/// # Safety
/// `iter` comes from interval_tree_span_iter_first() and the tree has not changed.
#[cfg(CONFIG_INTERVAL_TREE_SPAN_ITER)]
#[no_mangle]
pub unsafe extern "C" fn interval_tree_span_iter_next(iter: *mut SpanIter) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let iter = &mut *iter;
        let [used, next] = iter.nodes;

        if used.is_null() && next.is_null() {
            iter.is_hole = -1;
        } else if iter.is_hole != 0 {
            iter.finish_used(iter.last.wrapping_add(1));
        } else if next.is_null() {
            // Trailing hole.
            iter.set(true, (*used).last.wrapping_add(1), iter.last_index);
            iter.nodes[0] = null_mut();
        } else {
            // Must have both nodes[0] and [1], interior hole.
            let last = (*next).start.wrapping_sub(1);
            iter.set(true, (*used).last.wrapping_add(1), last);
            iter.next_gap();
        }
    }
}

/// Advance the iterator index to a specific position. The returned used/hole is
/// updated to start at new_index. This is faster than calling
/// interval_tree_span_iter_first() as it can avoid full searches in several
/// cases where the iterator is already set.
///
/// # Safety
/// As for interval_tree_span_iter_next(); `itree` is the same tree.
#[cfg(CONFIG_INTERVAL_TREE_SPAN_ITER)]
#[no_mangle]
pub unsafe extern "C" fn interval_tree_span_iter_advance(
    iter: *mut SpanIter,
    itree: *mut RbRootCached,
    new_index: c_ulong,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if (*iter).is_hole == -1 {
            return;
        }

        (*iter).first_index = new_index;
        if new_index > (*iter).last_index {
            (*iter).is_hole = -1;
        } else if (*iter).start <= new_index && new_index <= (*iter).last {
            (*iter).start = new_index;
        } else if new_index == (*iter).last.wrapping_add(1) {
            interval_tree_span_iter_next(iter);
        } else {
            interval_tree_span_iter_first(iter, itree, new_index, (*iter).last_index);
        }
    }
}
