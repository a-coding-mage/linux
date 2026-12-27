// SPDX-License-Identifier: GPL-2.0

use core::ffi::{c_int, c_uint};
use core::hint::spin_loop;
use core::mem::size_of;
use core::ptr::null_mut;
use core::sync::atomic::Ordering::{Acquire, Relaxed, Release, SeqCst};
use core::sync::atomic::{fence, AtomicI32, AtomicPtr};

use crate::layout::optimistic_spin_queue;
use crate::percpu::{per_cpu_ptr, raw_cpu_id};

/// `OSQ_UNLOCKED_VAL`.
const UNLOCKED: c_int = 0;

/// `struct optimistic_spin_node`, as in osq_lock_helpers.c.
///
/// An MCS like lock especially tailored for optimistic spinning for sleeping
/// lock implementations (mutex, rwsem, etc).
#[repr(C)]
pub(crate) struct Node {
    next: AtomicPtr<Node>,
    prev: AtomicPtr<Node>,
    /// 1 if lock acquired.
    locked: AtomicI32,
    /// encoded CPU # + 1 value
    cpu: AtomicI32,
}

extern "C" {
    /// Using a single mcs node per CPU is safe because sleeping locks should not be
    /// called from interrupt context and we have preemption disabled while
    /// spinning.
    static mut lupos_osq_node: Node;

    /// `need_resched() || vcpu_is_preempted(cpu)`, in osq_lock_helpers.c.
    fn lupos_osq_stop_waiting(cpu: c_int) -> bool;
}

/// We use the value 0 to represent "no CPU", thus the encoded value
/// will be the CPU number incremented by 1.
#[inline(always)]
fn encoded_cpu() -> c_int {
    raw_cpu_id() as c_int + 1
}

/// `decode_cpu()`.
///
/// # Safety
/// `encoded` is from `encoded_cpu()`.
#[inline(always)]
unsafe fn decode_cpu(encoded: c_int) -> &'static Node {
    // SAFETY: Guaranteed by the caller. The nodes exist for ever, and all fields are atomic.
    unsafe { &*per_cpu_ptr(&raw mut lupos_osq_node, (encoded - 1) as c_uint) }
}

/// The tail of a queue.
///
/// # Safety
/// `lock` is valid.
#[inline(always)]
unsafe fn tail<'a>(lock: *mut optimistic_spin_queue) -> &'a AtomicI32 {
    const { assert!(size_of::<optimistic_spin_queue>() == 4) };
    // SAFETY: Guaranteed by the caller. The structure is one `atomic_t`.
    unsafe { AtomicI32::from_ptr(lock.cast()) }
}

/// `osq_wait_next()`.
///
/// Get a stable `node.next` pointer, either for unlock() or unqueue() purposes.
/// Can return null in case we were the last queued and we updated the tail instead.
///
/// If `osq_lock()` is being cancelled there must be a previous node
/// and `old_cpu` is its CPU #.
/// For `osq_unlock()` there is never a previous node and `old_cpu` is
/// set to `UNLOCKED`.
#[inline(always)]
fn wait_next(tail: &AtomicI32, node: &Node, old_cpu: c_int) -> *mut Node {
    let curr = encoded_cpu();

    loop {
        if tail.load(Relaxed) == curr
            && tail
                .compare_exchange(curr, old_cpu, Release, Relaxed)
                .is_ok()
        {
            // We were the last queued, we moved the tail back. The previous node
            // will now observe it and will complete its unlock()/unqueue().
            return null_mut();
        }

        // We must swap the next pointer, because if we were to
        // leave it in, a concurrent unlock()/unqueue() from
        // the next node might complete Step-A and think its previous node is
        // still valid.
        //
        // If the concurrent unlock()/unqueue() wins the race, we'll
        // wait for either the tail to point to us, through its Step-B, or
        // wait for a new next pointer from its Step-C.
        if !node.next.load(Relaxed).is_null() {
            let next = node.next.swap(null_mut(), SeqCst);
            if !next.is_null() {
                return next;
            }
        }

        spin_loop();
    }
}

/// `osq_link_next()`.
///
/// Set `prev.next`; this is the counterpart of `wait_next()` in that
/// by setting the next pointer the wait is terminated and progress is resumed.
#[inline(always)]
fn link_next(prev: &Node, next: *mut Node) {
    // Suppose CPU1 -> CPU2 -> CPU3 (the tail), and this is CPU2 doing the
    // self-unqueue concurrent against CPU1's unlock()/unqueue(). CPU1 will be
    // stuck in osq_wait_next() until the below store of 'prev->next'.
    //
    // CPU2                         CPU1
    //
    // next->prev = prev;           osq_wait_next()
    // WMB                          MB
    // prev->next = next;           next->prev = prev
    //
    // Without the WMB the store of CPU2 to CPU3's prev pointer could come after
    // the one of CPU1, which would result in list corruption.
    fence(Release);
    prev.next.store(next, Relaxed);
}

/// Wait for the lock in a queue; false if the task should do something else.
///
/// # Safety
/// `lock` is valid and preemption is disabled.
#[no_mangle]
pub unsafe extern "C" fn osq_lock(lock: *mut optimistic_spin_queue) -> bool {
    let curr = encoded_cpu();
    // SAFETY: Guaranteed by the caller.
    let (tail, node) = unsafe { (tail(lock), decode_cpu(curr)) };
    let this = (&raw const *node).cast_mut();

    node.locked.store(0, Relaxed);
    node.next.store(null_mut(), Relaxed);
    node.cpu.store(curr, Relaxed);

    // We need both ACQUIRE (pairs with corresponding RELEASE in
    // unlock() uncontended, or fastpath) and RELEASE (to publish
    // the node fields we just initialised) semantics when updating
    // the lock tail.
    let old = tail.swap(curr, SeqCst);
    if old == UNLOCKED {
        return true;
    }

    // SAFETY: The tail is an encoded CPU.
    let mut prev = unsafe { decode_cpu(old) };
    node.prev.store((&raw const *prev).cast_mut(), Relaxed);

    link_next(prev, this);

    // Normally the previous node is untouchable after the above store; because at that
    // moment unlock can proceed and wipe the node element from stack.
    //
    // However, since our nodes are static per-cpu storage, we're
    // guaranteed their existence -- this allows us to apply
    // cmpxchg in an attempt to undo our queueing.

    // Wait to acquire the lock or cancellation. vcpu_is_preempted() relies on
    // polling, be careful.
    loop {
        if node.locked.load(Relaxed) != 0 {
            return true;
        }
        // SAFETY: The previous node is always one of the nodes.
        unsafe {
            let cpu = (*node.prev.load(Relaxed)).cpu.load(Relaxed) - 1;
            if lupos_osq_stop_waiting(cpu) {
                break;
            }
        }
        spin_loop();
    }

    // unqueue
    //
    // Step - A  -- stabilize the previous node
    //
    // Undo our assignment of its next pointer; this will make its
    // unlock()/unqueue() wait for a next pointer since the tail points to us
    // (or later).
    loop {
        if prev.next.load(Relaxed) == this
            && prev
                .next
                .compare_exchange(this, null_mut(), SeqCst, Relaxed)
                .is_ok()
        {
            break;
        }

        // We can only fail the exchange racing against an unlock(),
        // in which case we should observe `locked` becoming
        // true.
        if node.locked.load(Acquire) != 0 {
            return true;
        }

        spin_loop();

        // Or we race against a concurrent unqueue()'s step-B, in which
        // case its step-C will write us a new previous pointer.
        // SAFETY: The previous node is always one of the nodes.
        prev = unsafe { &*node.prev.load(Relaxed) };
    }

    // Step - B -- stabilize the next node
    //
    // Similar to unlock(), wait for the next pointer or move the tail from this node
    // back to the previous one.
    let next = wait_next(tail, node, prev.cpu.load(Relaxed));
    if next.is_null() {
        return false;
    }

    // Step - C -- unlink
    //
    // The previous node is stable because its still waiting for a new next
    // pointer, the next one is stable because our next pointer is null and
    // it will wait in Step-A.
    // SAFETY: The pointer is to one of the nodes.
    unsafe { &(*next).prev }.store((&raw const *prev).cast_mut(), Relaxed);
    link_next(prev, next);

    false
}

/// Pass the lock to the next CPU in the queue.
///
/// # Safety
/// `lock` is valid, and this CPU has it from `osq_lock()`.
#[no_mangle]
pub unsafe extern "C" fn osq_unlock(lock: *mut optimistic_spin_queue) {
    let curr = encoded_cpu();
    // SAFETY: Guaranteed by the caller.
    let tail = unsafe { tail(lock) };

    // Fast path for the uncontended case.
    if tail
        .compare_exchange(curr, UNLOCKED, Release, Relaxed)
        .is_ok()
    {
        return;
    }

    // Second most likely case.
    // SAFETY: The value is an encoded CPU.
    let node = unsafe { decode_cpu(curr) };
    let mut next = node.next.swap(null_mut(), SeqCst);
    if next.is_null() {
        next = wait_next(tail, node, UNLOCKED);
    }
    if !next.is_null() {
        // SAFETY: The pointer is to one of the nodes.
        unsafe { &(*next).locked }.store(1, Relaxed);
    }
}
