// SPDX-License-Identifier: GPL-2.0-or-later
/*
 * lib/plist.c
 *
 * Descending-priority-sorted double-linked list
 *
 * (C) 2002-2003 Intel Corp
 * Inaky Perez-Gonzalez <inaky.perez-gonzalez@intel.com>.
 *
 * 2001-2005 (c) MontaVista Software, Inc.
 * Daniel Walker <dwalker@mvista.com>
 *
 * (C) 2005 Linutronix GmbH, Thomas Gleixner <tglx@kernel.org>
 *
 * Simplifications of the original code by
 * Oleg Nesterov <oleg@tv-sign.ru>
 *
 * Based on simple lists (include/linux/list.h).
 *
 * This file contains the add / del functions which are considered to
 * be too large to inline. See include/linux/plist.h for further
 * information.
 */

use super::list::{list_add, list_add_tail, list_del_init, list_empty, ListHead};
use core::ffi::c_int;
use core::mem::offset_of;
use core::ptr::null_mut;

/// `struct plist_head`.
#[repr(C)]
pub struct PlistHead {
    node_list: ListHead,
}

/// `struct plist_node`.
#[repr(C)]
pub struct PlistNode {
    prio: c_int,
    prio_list: ListHead,
    node_list: ListHead,
}

/// The node that contains this `prio_list`.
#[inline(always)]
fn prio_entry(entry: *mut ListHead) -> *mut PlistNode {
    entry
        .wrapping_byte_sub(offset_of!(PlistNode, prio_list))
        .cast()
}

/// The node that contains this `node_list`.
#[inline(always)]
fn node_entry(entry: *mut ListHead) -> *mut PlistNode {
    entry
        .wrapping_byte_sub(offset_of!(PlistNode, node_list))
        .cast()
}

#[cfg(CONFIG_DEBUG_PLIST)]
extern "C" {
    /// The warning about a damaged list, in plist_helpers.c.
    fn lupos_plist_report(t: *mut ListHead, p: *mut ListHead, n: *mut ListHead);
}

#[cfg(CONFIG_DEBUG_PLIST)]
unsafe fn check_list(top: *mut ListHead) {
    let mut prev = top;

    // SAFETY: The caller holds the lock of an initialised list.
    unsafe {
        loop {
            let next = (*prev).next;
            if (*next).prev != prev {
                lupos_plist_report(top, prev, next);
            }
            if next == top {
                break;
            }
            prev = next;
        }
    }
}

/// # Safety
/// `head` is initialised.
#[inline(always)]
unsafe fn check_head(head: *mut PlistHead) {
    let _ = head;
    #[cfg(CONFIG_DEBUG_PLIST)]
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let nodes = &raw mut (*head).node_list;
        if !list_empty(nodes) {
            check_list(&raw mut (*node_entry((*nodes).next)).prio_list);
        }
        check_list(nodes);
    }
}

/// Add `node` to `head`.
///
/// # Safety
/// `node` is initialised and not in a list; `head` is initialised. The caller
/// holds the lock of the list.
#[no_mangle]
pub unsafe extern "C" fn plist_add(node: *mut PlistNode, head: *mut PlistHead) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let nodes = &raw mut (*head).node_list;
        let mut node_next = nodes;

        check_head(head);
        super::warn_on(!list_empty(&raw const (*node).node_list));
        super::warn_on(!list_empty(&raw const (*node).prio_list));

        if !list_empty(nodes) {
            let first = node_entry((*nodes).next);
            let last = prio_entry((*first).prio_list.prev);
            let mut iter = first;
            let mut reverse_iter = last;
            let mut prev: *mut PlistNode = null_mut();

            // Search from both ends.
            loop {
                if (*node).prio < (*iter).prio {
                    node_next = &raw mut (*iter).node_list;
                    break;
                } else if (*node).prio >= (*reverse_iter).prio {
                    prev = reverse_iter;
                    iter = prio_entry((*reverse_iter).prio_list.next);
                    if reverse_iter != last {
                        node_next = &raw mut (*iter).node_list;
                    }
                    break;
                }

                prev = iter;
                iter = prio_entry((*iter).prio_list.next);
                reverse_iter = prio_entry((*reverse_iter).prio_list.prev);
                if iter == first {
                    break;
                }
            }

            if prev.is_null() || (*prev).prio != (*node).prio {
                list_add_tail(&raw mut (*node).prio_list, &raw mut (*iter).prio_list);
            }
        }
        list_add_tail(&raw mut (*node).node_list, node_next);

        check_head(head);
    }
}

/// Remove a `node` from `head`.
///
/// # Safety
/// `node` is in the list of `head`, whose lock the caller holds.
#[no_mangle]
pub unsafe extern "C" fn plist_del(node: *mut PlistNode, head: *mut PlistHead) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let prio_list = &raw mut (*node).prio_list;

        check_head(head);

        if !list_empty(prio_list) {
            if (*node).node_list.next != &raw mut (*head).node_list {
                let next = &raw mut (*node_entry((*node).node_list.next)).prio_list;

                // Add the next plist_node into prio_list.
                if list_empty(next) {
                    list_add(next, prio_list);
                }
            }
            list_del_init(prio_list);
        }

        list_del_init(&raw mut (*node).node_list);

        check_head(head);
    }
}

/// Requeue `node` at the end of the entries with the same priority.
///
/// This is essentially an optimized plist_del() followed by plist_add().
///
/// # Safety
/// `node` is in the list of `head`, whose lock the caller holds.
#[no_mangle]
pub unsafe extern "C" fn plist_requeue(node: *mut PlistNode, head: *mut PlistHead) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let nodes = &raw mut (*head).node_list;
        let mut node_next = nodes;

        check_head(head);
        assert!(!list_empty(nodes));
        assert!(!list_empty(&raw const (*node).node_list));

        if node == node_entry((*nodes).prev) {
            return;
        }

        let mut iter = node_entry((*node).node_list.next);
        if (*node).prio != (*iter).prio {
            return;
        }

        plist_del(node, head);

        // After plist_del(), iter is the replacement of the node. If the node
        // was on prio_list, take shortcut to find node_next instead of looping.
        //
        // prio_list is a headless ring, so from the last bucket next wraps
        // round to the first one; in that case node_next is the list head.
        if !list_empty(&raw const (*iter).prio_list) {
            let first = node_entry((*nodes).next);
            if (*iter).prio_list.next != &raw mut (*first).prio_list {
                iter = prio_entry((*iter).prio_list.next);
                node_next = &raw mut (*iter).node_list;
            }
        } else {
            loop {
                let next = (*iter).node_list.next;
                if next == nodes {
                    break;
                }
                iter = node_entry(next);
                if (*node).prio != (*iter).prio {
                    node_next = next;
                    break;
                }
            }
        }
        list_add_tail(&raw mut (*node).node_list, node_next);

        check_head(head);
    }
}
