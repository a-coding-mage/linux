// SPDX-License-Identifier: GPL-2.0-or-later
//! Augmented red-black trees for Rust owners of C data structures: the inline
//! functions of include/linux/rbtree_augmented.h.

/// `struct rb_node`.
#[repr(C)]
pub(crate) struct RbNode {
    parent_color: usize,
    pub(crate) right: *mut RbNode,
    pub(crate) left: *mut RbNode,
}

/// `struct rb_root_cached`.
#[repr(C)]
pub struct RbRootCached {
    pub(crate) node: *mut RbNode,
    pub(crate) leftmost: *mut RbNode,
}

const RB_BLACK: usize = 1;

type Rotate = unsafe extern "C" fn(*mut RbNode, *mut RbNode);

/// `struct rb_augment_callbacks`.
pub(crate) trait Augment {
    /// Update the nodes from `node` up to, but not including, `stop`.
    ///
    /// # Safety
    /// The nodes are in a tree that the caller may change.
    unsafe fn propagate(node: *mut RbNode, stop: *mut RbNode);
    /// Give `new` the data of the subtree of `old`.
    ///
    /// # Safety
    /// As for `propagate()`.
    unsafe fn copy(old: *mut RbNode, new: *mut RbNode);
    /// As `copy()`, and compute the data of `old`, which is now below `new`.
    ///
    /// # Safety
    /// As for `propagate()`.
    unsafe extern "C" fn rotate(old: *mut RbNode, new: *mut RbNode);
}

extern "C" {
    // `struct rb_root` has only the node, so the cached root starts with it.
    fn __rb_insert_augmented(node: *mut RbNode, root: *mut RbRootCached, rotate: Rotate);
    fn __rb_erase_color(parent: *mut RbNode, root: *mut RbRootCached, rotate: Rotate);
    fn rb_next(node: *const RbNode) -> *mut RbNode;
}

/// `WRITE_ONCE()`: other CPUs may walk the tree.
#[inline(always)]
unsafe fn write(link: *mut *mut RbNode, node: *mut RbNode) {
    // SAFETY: Guaranteed by the caller.
    unsafe { link.write_volatile(node) }
}

fn parent_of(parent_color: usize) -> *mut RbNode {
    (parent_color & !3) as *mut RbNode
}

/// `rb_parent()`.
///
/// # Safety
/// `node` is in a tree.
#[inline(always)]
pub(crate) unsafe fn parent(node: *const RbNode) -> *mut RbNode {
    // SAFETY: Guaranteed by the caller.
    parent_of(unsafe { (*node).parent_color })
}

/// # Safety
/// `node` is in a tree that the caller may change.
#[inline(always)]
unsafe fn set_parent(node: *mut RbNode, parent: *mut RbNode) {
    // SAFETY: Guaranteed by the caller.
    unsafe { (*node).parent_color = (*node).parent_color & 1 | parent as usize }
}

/// # Safety
/// The nodes are in the tree of `root`, which the caller may change.
#[inline(always)]
unsafe fn change_child(
    old: *mut RbNode,
    new: *mut RbNode,
    parent: *mut RbNode,
    root: *mut RbRootCached,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if parent.is_null() {
            write(&raw mut (*root).node, new);
        } else if (*parent).left == old {
            write(&raw mut (*parent).left, new);
        } else {
            write(&raw mut (*parent).right, new);
        }
    }
}

/// `rb_link_node()` and `rb_insert_augmented_cached()`.
///
/// # Safety
/// `link` is the empty place below `parent` where `node` belongs, in the tree of
/// `root`, which the caller may change.
#[inline(always)]
pub(crate) unsafe fn insert_cached<A: Augment>(
    node: *mut RbNode,
    parent: *mut RbNode,
    link: *mut *mut RbNode,
    root: *mut RbRootCached,
    leftmost: bool,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        (*node).parent_color = parent as usize;
        (*node).left = core::ptr::null_mut();
        (*node).right = core::ptr::null_mut();
        *link = node;

        if leftmost {
            (*root).leftmost = node;
        }
        __rb_insert_augmented(node, root, A::rotate);
    }
}

/// `__rb_erase_augmented()`.
///
/// # Safety
/// `node` is in the tree of `root`, which the caller may change.
#[inline(always)]
unsafe fn erase<A: Augment>(node: *mut RbNode, root: *mut RbRootCached) -> *mut RbNode {
    let none = core::ptr::null_mut();

    // SAFETY: Guaranteed by the caller.
    unsafe {
        let child = (*node).right;
        let left = (*node).left;
        let pc = (*node).parent_color;
        let above = parent_of(pc);
        let rebalance;
        let changed;

        if left.is_null() {
            // Case 1: node to erase has no more than 1 child (easy!)
            //
            // Note that if there is one child it must be red due to 5)
            // and node must be black due to 4). We adjust colors locally
            // so as to bypass __rb_erase_color() later on.
            change_child(node, child, above, root);
            if !child.is_null() {
                (*child).parent_color = pc;
                rebalance = none;
            } else {
                rebalance = if pc & 1 == RB_BLACK { above } else { none };
            }
            changed = above;
        } else if child.is_null() {
            // Still case 1, but this time the child is node->rb_left.
            (*left).parent_color = pc;
            change_child(node, left, above, root);
            rebalance = none;
            changed = above;
        } else {
            let mut successor = child;
            let parent;
            let child2;
            let mut next = (*child).left;

            if next.is_null() {
                // Case 2: node's successor is its right child
                //
                //    (n)          (s)
                //    / \          / \
                //  (x) (s)  ->  (x) (c)
                //        \
                //        (c)
                parent = successor;
                child2 = (*successor).right;

                A::copy(node, successor);
            } else {
                // Case 3: node's successor is leftmost under
                // node's right child subtree
                //
                //    (n)          (s)
                //    / \          / \
                //  (x) (y)  ->  (x) (y)
                //      /            /
                //    (p)          (p)
                //    /            /
                //  (s)          (c)
                //    \
                //    (c)
                let mut last;
                loop {
                    last = successor;
                    successor = next;
                    next = (*next).left;
                    if next.is_null() {
                        break;
                    }
                }
                parent = last;
                child2 = (*successor).right;
                write(&raw mut (*parent).left, child2);
                write(&raw mut (*successor).right, child);
                set_parent(child, successor);

                A::copy(node, successor);
                A::propagate(parent, successor);
            }

            write(&raw mut (*successor).left, left);
            set_parent(left, successor);

            change_child(node, successor, above, root);

            if !child2.is_null() {
                (*child2).parent_color = parent as usize | RB_BLACK;
                rebalance = none;
            } else if (*successor).parent_color & 1 == RB_BLACK {
                rebalance = parent;
            } else {
                rebalance = none;
            }
            (*successor).parent_color = pc;
            changed = successor;
        }

        A::propagate(changed, none);
        rebalance
    }
}

/// `rb_erase_augmented_cached()`.
///
/// # Safety
/// `node` is in the tree of `root`, which the caller may change.
#[inline(always)]
pub(crate) unsafe fn erase_cached<A: Augment>(node: *mut RbNode, root: *mut RbRootCached) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if (*root).leftmost == node {
            (*root).leftmost = rb_next(node);
        }

        let rebalance = erase::<A>(node, root);
        if !rebalance.is_null() {
            __rb_erase_color(rebalance, root, A::rotate);
        }
    }
}
