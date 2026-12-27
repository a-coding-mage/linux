// SPDX-License-Identifier: GPL-2.0-only
/*
 * Light-weight single-linked queue.
 *
 * Entries are enqueued to the head of an llist, with no blocking.
 * This can happen in any context.
 *
 * Entries are dequeued using a spinlock to protect against multiple
 * access.  The llist is staged in reverse order, and refreshed
 * from the llist when it exhausts.
 *
 * This is particularly suitable when work items are queued in BH or
 * IRQ context, and where work items are handled one at a time by
 * dedicated threads.
 */

// The queue stays opaque: spinlock_t depends on the configuration, so
// lib/lwq_helpers.c resolves the lock and field addresses.

use core::ptr::{addr_of_mut, null_mut};
use kernel::bindings::{llist_head, llist_node};

/// Opaque `struct lwq`.
#[repr(C)]
pub struct lwq {
    _opaque: [u8; 0],
}

extern "C" {
    fn lupos_lwq_empty(q: *mut lwq) -> bool;
    fn lupos_lwq_lock(q: *mut lwq);
    fn lupos_lwq_unlock(q: *mut lwq);
    fn lupos_lwq_ready(q: *mut lwq) -> *mut *mut llist_node;
    fn lupos_lwq_new(q: *mut lwq) -> *mut llist_head;
    fn lupos_lwq_mark_refill(q: *mut lwq);
    fn lupos_lwq_llist_empty(head: *const llist_head) -> bool;
    fn lupos_lwq_llist_del_all(head: *mut llist_head) -> *mut llist_node;
    fn llist_reverse_order(head: *mut llist_node) -> *mut llist_node;
}

/// Removes and returns the oldest entry, or NULL for an empty queue.
///
/// # Safety
/// `q` points to an initialized `struct lwq`, and the caller may take its lock.
#[no_mangle]
pub unsafe extern "C" fn __lwq_dequeue(q: *mut lwq) -> *mut llist_node {
    // SAFETY: q is a live queue. `ready` and the staged chain are only used
    // with the lock held, as in the C implementation.
    unsafe {
        if lupos_lwq_empty(q) {
            return null_mut();
        }
        lupos_lwq_lock(q);
        let ready = lupos_lwq_ready(q);
        let new = lupos_lwq_new(q);
        let mut this = *ready;
        if this.is_null() && !lupos_lwq_llist_empty(new) {
            /* ensure queue doesn't appear transiently lwq_empty */
            lupos_lwq_mark_refill(q);
            this = llist_reverse_order(lupos_lwq_llist_del_all(new));
            if this.is_null() {
                *ready = null_mut();
            }
        }
        if !this.is_null() {
            *ready = (*this).next;
        }
        lupos_lwq_unlock(q);
        this
    }
}

/// Dequeues all currently enqueued objects.
///
/// Remove and return a linked list of llist_nodes of all the objects that were
/// in the queue. The first on the list will be the object that was least
/// recently enqueued.
///
/// # Safety
/// `q` points to an initialized `struct lwq`, and the caller may take its lock.
#[no_mangle]
pub unsafe extern "C" fn lwq_dequeue_all(q: *mut lwq) -> *mut llist_node {
    // SAFETY: q is a live queue. After the unlock, both chains belong to the
    // caller alone, so walking and joining them needs no lock.
    unsafe {
        if lupos_lwq_empty(q) {
            return null_mut();
        }

        lupos_lwq_lock(q);
        let ready = lupos_lwq_ready(q);
        let mut r = *ready;
        *ready = null_mut();
        let t = lupos_lwq_llist_del_all(lupos_lwq_new(q));
        lupos_lwq_unlock(q);

        let mut ep: *mut *mut llist_node = addr_of_mut!(r);
        while !(*ep).is_null() {
            ep = addr_of_mut!((**ep).next);
        }
        *ep = llist_reverse_order(t);
        r
    }
}
