// SPDX-License-Identifier: GPL-2.0+
/*
 * RCU segmented callback lists, function definitions
 *
 * Copyright IBM Corporation, 2017
 *
 * Authors: Paul E. McKenney <paulmck@linux.ibm.com>
 */

use core::array;
use core::ffi::c_int;
use core::ptr::null_mut;
use core::sync::atomic::AtomicIsize;
use core::sync::atomic::Ordering::{Relaxed, SeqCst};

use crate::barrier::smp_mb;
use crate::layout::{callback_head, rcu_cblist, rcu_gp_seq, rcu_segcblist};

/// Also RCU_WAIT head.
const DONE_TAIL: usize = 0;
/// Also RCU_NEXT_READY head.
const WAIT_TAIL: usize = 1;
/// Also RCU_NEXT head.
const NEXT_READY_TAIL: usize = 2;
const NEXT_TAIL: usize = 3;
const NSEGS: usize = 4;

const ENABLED: u8 = 1 << 0;

/// `RCU_GET_STATE_NOT_TRACKED`.
const NOT_TRACKED: usize = 2;

type Head = callback_head;
type List = rcu_cblist;
type SegList = rcu_segcblist;

extern "C" {
    fn poll_state_synchronize_rcu_full(gsp: *mut rcu_gp_seq) -> bool;

    // In rcu_segcblist_helpers.c.
    fn lupos_segcblist_warn();
    fn lupos_segcblist_assert_cpus_held();
}

/// `WARN_ON_ONCE()`.
fn warn_on(condition: bool) {
    if condition {
        // SAFETY: The function has no requirements.
        unsafe { lupos_segcblist_warn() };
    }
}

/// `ULONG_CMP_LT()`: whether `a` is before `b`, with wrapping.
fn before(a: usize, b: usize) -> bool {
    usize::MAX / 2 < a.wrapping_sub(b)
}

// Other CPUs read the lengths, the flags and the pointers without a lock, so that all of
// them are read and written as a whole.

/// `rsclp->len`.
///
/// # Safety
/// `rsclp` is valid.
unsafe fn total<'a>(rsclp: *mut SegList) -> &'a AtomicIsize {
    // SAFETY: Guaranteed by the caller. This is a `long`, with or without NOCB.
    unsafe { AtomicIsize::from_ptr((&raw mut (*rsclp).len).cast()) }
}

/// `rsclp->tails[seg]`.
///
/// # Safety
/// `rsclp` is valid.
unsafe fn tail(rsclp: *mut SegList, seg: usize) -> *mut *mut Head {
    // SAFETY: Guaranteed by the caller.
    unsafe { (&raw const (*rsclp).tails[seg]).read_volatile() }
}

/// # Safety
/// `rsclp` is valid, and the caller may change it.
unsafe fn set_tail(rsclp: *mut SegList, seg: usize, value: *mut *mut Head) {
    // SAFETY: Guaranteed by the caller.
    unsafe { (&raw mut (*rsclp).tails[seg]).write_volatile(value) };
}

/// # Safety
/// `rsclp` is valid, and the caller may change it.
unsafe fn set_seglen(rsclp: *mut SegList, seg: usize, v: isize) {
    // SAFETY: Guaranteed by the caller.
    unsafe { (&raw mut (*rsclp).seglen[seg]).write_volatile(v) };
}

/// # Safety
/// `rsclp` is valid.
unsafe fn seglen(rsclp: *mut SegList, seg: usize) -> isize {
    // SAFETY: Guaranteed by the caller.
    unsafe { (&raw const (*rsclp).seglen[seg]).read_volatile() }
}

/// Increase the numeric length of a segment by a specified amount.
///
/// # Safety
/// `rsclp` is valid, and the caller may change it.
unsafe fn add_seglen(rsclp: *mut SegList, seg: usize, v: isize) {
    // SAFETY: Guaranteed by the caller.
    unsafe { set_seglen(rsclp, seg, seglen(rsclp, seg).wrapping_add(v)) };
}

/// Move from's segment length to to's segment.
///
/// # Safety
/// `rsclp` is valid, and the caller may change it.
unsafe fn move_seglen(rsclp: *mut SegList, from: usize, to: usize) {
    if from == to {
        return;
    }

    // SAFETY: Guaranteed by the caller.
    unsafe {
        let len = seglen(rsclp, from);
        if len == 0 {
            return;
        }

        add_seglen(rsclp, to, len);
        set_seglen(rsclp, from, 0);
    }
}

/// `rcu_segcblist_is_enabled()`.
///
/// # Safety
/// `rsclp` is valid.
unsafe fn is_enabled(rsclp: *mut SegList) -> bool {
    // SAFETY: Guaranteed by the caller.
    unsafe { (&raw const (*rsclp).flags).read_volatile() & ENABLED != 0 }
}

/// `rcu_segcblist_restempty()`: Are all segments following the specified segment empty?
///
/// # Safety
/// `rsclp` is valid.
unsafe fn rest_empty(rsclp: *mut SegList, seg: usize) -> bool {
    // SAFETY: Guaranteed by the caller. The tails always point to a valid pointer.
    unsafe { tail(rsclp, seg).read_volatile().is_null() }
}

/// `rcu_segcblist_segempty()`: Is the specified segment empty of callbacks?
///
/// # Safety
/// `rsclp` is valid.
unsafe fn segment_empty(rsclp: *mut SegList, seg: usize) -> bool {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let start = if seg == DONE_TAIL {
            &raw mut (*rsclp).head
        } else {
            tail(rsclp, seg - 1)
        };
        start == tail(rsclp, seg)
    }
}

/// Initialize simple callback list.
///
/// # Safety
/// `rclp` may be written.
#[no_mangle]
pub unsafe extern "C" fn rcu_cblist_init(rclp: *mut List) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        (*rclp).head = null_mut();
        (*rclp).tail = &raw mut (*rclp).head;
        (*rclp).len = 0;
    }
}

/// Enqueue an rcu_head structure onto the specified callback list.
///
/// # Safety
/// Both are valid, and the caller may change them.
#[no_mangle]
pub unsafe extern "C" fn rcu_cblist_enqueue(rclp: *mut List, rhp: *mut Head) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        *(*rclp).tail = rhp;
        (*rclp).tail = &raw mut (*rhp).next;
        (&raw mut (*rclp).len).write_volatile((*rclp).len.wrapping_add(1));
    }
}

/// Flush the second rcu_cblist structure onto the first one, obliterating
/// any contents of the first.  If rhp is non-NULL, enqueue it as the sole
/// element of the second rcu_cblist structure, but ensuring that the second
/// rcu_cblist structure, if initially non-empty, always appears non-empty
/// throughout the process.  If rdp is NULL, the second rcu_cblist structure
/// is instead initialized to empty.
///
/// # Safety
/// The lists are valid, `rhp` is null or valid, and the caller may change them.
#[no_mangle]
pub unsafe extern "C" fn rcu_cblist_flush_enqueue(
    drclp: *mut List,
    srclp: *mut List,
    rhp: *mut Head,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        (*drclp).head = (*srclp).head;
        (*drclp).tail = if (*drclp).head.is_null() {
            &raw mut (*drclp).head
        } else {
            (*srclp).tail
        };
        (*drclp).len = (*srclp).len;
        if rhp.is_null() {
            rcu_cblist_init(srclp);
        } else {
            (*rhp).next = null_mut();
            (*srclp).head = rhp;
            (*srclp).tail = &raw mut (*rhp).next;
            (&raw mut (*srclp).len).write_volatile(1);
        }
    }
}

/// Dequeue the oldest rcu_head structure from the specified callback
/// list.
///
/// # Safety
/// `rclp` is valid, and the caller may change it.
#[no_mangle]
pub unsafe extern "C" fn rcu_cblist_dequeue(rclp: *mut List) -> *mut Head {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let rhp = (*rclp).head;
        if rhp.is_null() {
            return null_mut();
        }
        (*rclp).len = (*rclp).len.wrapping_sub(1);
        (*rclp).head = (*rhp).next;
        if (*rclp).head.is_null() {
            (*rclp).tail = &raw mut (*rclp).head;
        }
        rhp
    }
}

/// Get the length of a segment of the rcu_segcblist structure.
///
/// # Safety
/// `rsclp` is valid, and `seg` is one of its segments.
#[no_mangle]
pub unsafe extern "C" fn rcu_segcblist_get_seglen(rsclp: *mut SegList, seg: c_int) -> isize {
    // SAFETY: Guaranteed by the caller.
    unsafe { seglen(rsclp, seg as usize) }
}

/// Return number of callbacks in segmented callback list by summing seglen.
///
/// # Safety
/// `rsclp` is valid.
#[no_mangle]
pub unsafe extern "C" fn rcu_segcblist_n_segment_cbs(rsclp: *mut SegList) -> isize {
    // SAFETY: Guaranteed by the caller.
    (0..NSEGS).fold(0, |len, i| len.wrapping_add(unsafe { seglen(rsclp, i) }))
}

/// Increase the numeric length of an rcu_segcblist structure by the
/// specified amount, which can be negative.  This can cause the ->len
/// field to disagree with the actual number of callbacks on the structure.
/// This increase is fully ordered with respect to the callers accesses
/// both before and after.
///
/// So why on earth is a memory barrier required both before and after
/// the update to the ->len field???
///
/// The reason is that rcu_barrier() locklessly samples each CPU's ->len
/// field, and if a given CPU's field is zero, avoids IPIing that CPU.
/// This can of course race with both queuing and invoking of callbacks.
/// Failing to correctly handle either of these races could result in
/// rcu_barrier() failing to IPI a CPU that actually had callbacks queued
/// which rcu_barrier() was obligated to wait on.  And if rcu_barrier()
/// failed to wait on such a callback, unloading certain kernel modules
/// would result in calls to functions whose code was no longer present in
/// the kernel, for but one example.
///
/// Therefore, ->len transitions from 1->0 and 0->1 have to be carefully
/// ordered with respect with both list modifications and the rcu_barrier().
///
/// The queuing case is CASE 1 and the invoking case is CASE 2.
///
/// CASE 1: Suppose that CPU 0 has no callbacks queued, but invokes
/// call_rcu() just as CPU 1 invokes rcu_barrier().  CPU 0's ->len field
/// will transition from 0->1, which is one of the transitions that must
/// be handled carefully.  Without the full memory barriers after the ->len
/// update and at the beginning of rcu_barrier(), the following could happen:
///
/// ```text
/// CPU 0                               CPU 1
///
/// call_rcu().
///                                     rcu_barrier() sees ->len as 0.
/// set ->len = 1.
///                                     rcu_barrier() does nothing.
///                                     module is unloaded.
/// callback invokes unloaded function!
/// ```
///
/// With the full barriers, any case where rcu_barrier() sees ->len as 0 will
/// have unambiguously preceded the return from the racing call_rcu(), which
/// means that this call_rcu() invocation is OK to not wait on.  After all,
/// you are supposed to make sure that any problematic call_rcu() invocations
/// happen before the rcu_barrier().
///
/// CASE 2: Suppose that CPU 0 is invoking its last callback just as
/// CPU 1 invokes rcu_barrier().  CPU 0's ->len field will transition from
/// 1->0, which is one of the transitions that must be handled carefully.
/// Without the full memory barriers before the ->len update and at the
/// end of rcu_barrier(), the following could happen:
///
/// ```text
/// CPU 0                               CPU 1
///
/// start invoking last callback
/// set ->len = 0 (reordered)
///                                     rcu_barrier() sees ->len as 0
///                                     rcu_barrier() does nothing.
///                                     module is unloaded
/// callback executing after unloaded!
/// ```
///
/// With the full barriers, any case where rcu_barrier() sees ->len as 0
/// will be fully ordered after the completion of the callback function,
/// so that the module unloading operation is completely safe.
///
/// # Safety
/// `rsclp` is valid, and the caller may change it.
#[no_mangle]
pub unsafe extern "C" fn rcu_segcblist_add_len(rsclp: *mut SegList, v: isize) {
    // The locked instruction is a full barrier on x86, before and after.
    // SAFETY: Guaranteed by the caller.
    unsafe { total(rsclp).fetch_add(v, SeqCst) };
}

/// Increase the numeric length of an rcu_segcblist structure by one.
/// This can cause the ->len field to disagree with the actual number of
/// callbacks on the structure.  This increase is fully ordered with respect
/// to the callers accesses both before and after.
///
/// # Safety
/// `rsclp` is valid, and the caller may change it.
#[no_mangle]
pub unsafe extern "C" fn rcu_segcblist_inc_len(rsclp: *mut SegList) {
    // SAFETY: Guaranteed by the caller.
    unsafe { rcu_segcblist_add_len(rsclp, 1) };
}

/// Initialize an rcu_segcblist structure.
///
/// # Safety
/// `rsclp` is valid, and the caller may change it.
#[no_mangle]
pub unsafe extern "C" fn rcu_segcblist_init(rsclp: *mut SegList) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        (*rsclp).head = null_mut();
        for i in 0..NSEGS {
            set_tail(rsclp, i, &raw mut (*rsclp).head);
            set_seglen(rsclp, i, 0);
        }
        total(rsclp).store(0, Relaxed);
        (&raw mut (*rsclp).flags).write_volatile((*rsclp).flags | ENABLED);
    }
}

/// Disable the specified rcu_segcblist structure, so that callbacks can
/// no longer be posted to it.  This structure must be empty.
///
/// # Safety
/// `rsclp` is valid, and the caller may change it.
#[no_mangle]
pub unsafe extern "C" fn rcu_segcblist_disable(rsclp: *mut SegList) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        warn_on(!(&raw const (*rsclp).head).read_volatile().is_null());
        warn_on(total(rsclp).load(Relaxed) != 0);
        (&raw mut (*rsclp).flags).write_volatile((*rsclp).flags & !ENABLED);
    }
}

/// Does the specified rcu_segcblist structure contain callbacks that
/// are ready to be invoked?
///
/// # Safety
/// `rsclp` is valid.
#[no_mangle]
pub unsafe extern "C" fn rcu_segcblist_ready_cbs(rsclp: *mut SegList) -> bool {
    // SAFETY: Guaranteed by the caller.
    unsafe { is_enabled(rsclp) && !segment_empty(rsclp, DONE_TAIL) }
}

/// Does the specified rcu_segcblist structure contain callbacks that
/// are still pending, that is, not yet ready to be invoked?
///
/// # Safety
/// `rsclp` is valid.
#[no_mangle]
pub unsafe extern "C" fn rcu_segcblist_pend_cbs(rsclp: *mut SegList) -> bool {
    // SAFETY: Guaranteed by the caller.
    unsafe { is_enabled(rsclp) && !rest_empty(rsclp, DONE_TAIL) }
}

/// Return a pointer to the first callback in the specified rcu_segcblist
/// structure.  This is useful for diagnostics.
///
/// # Safety
/// `rsclp` is valid.
#[no_mangle]
pub unsafe extern "C" fn rcu_segcblist_first_cb(rsclp: *mut SegList) -> *mut Head {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if is_enabled(rsclp) {
            (*rsclp).head
        } else {
            null_mut()
        }
    }
}

/// Return a pointer to the first pending callback in the specified
/// rcu_segcblist structure.  This is useful just after posting a given
/// callback -- if that callback is the first pending callback, then
/// you cannot rely on someone else having already started up the required
/// grace period.
///
/// # Safety
/// `rsclp` is valid.
#[no_mangle]
pub unsafe extern "C" fn rcu_segcblist_first_pend_cb(rsclp: *mut SegList) -> *mut Head {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if is_enabled(rsclp) {
            *tail(rsclp, DONE_TAIL)
        } else {
            null_mut()
        }
    }
}

/// Return false if there are no CBs awaiting grace periods, otherwise,
/// return true and store the nearest waited-upon grace period state into *gsp.
///
/// # Safety
/// `rsclp` is valid and `gsp` may be written.
#[no_mangle]
pub unsafe extern "C" fn rcu_segcblist_nextgp(rsclp: *mut SegList, gsp: *mut rcu_gp_seq) -> bool {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if !rcu_segcblist_pend_cbs(rsclp) {
            return false;
        }
        *gsp = (*rsclp).gp_seq[WAIT_TAIL];
    }
    true
}

/// Enqueue the specified callback onto the specified rcu_segcblist
/// structure, updating accounting as needed.  Note that the ->len
/// field may be accessed locklessly, hence the volatile writes.
/// The ->len field is used by rcu_barrier() and friends to determine
/// if it must post a callback on this structure, and it is OK
/// for rcu_barrier() to sometimes post callbacks needlessly, but
/// absolutely not OK for it to ever miss posting a callback.
///
/// # Safety
/// Both are valid, and the caller may change them.
#[no_mangle]
pub unsafe extern "C" fn rcu_segcblist_enqueue(rsclp: *mut SegList, rhp: *mut Head) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        rcu_segcblist_inc_len(rsclp);
        add_seglen(rsclp, NEXT_TAIL, 1);
        (*rhp).next = null_mut();
        tail(rsclp, NEXT_TAIL).write_volatile(rhp);
        set_tail(rsclp, NEXT_TAIL, &raw mut (*rhp).next);
    }
}

/// Entrain the specified callback onto the specified rcu_segcblist at
/// the end of the last non-empty segment.  If the entire rcu_segcblist
/// is empty, make no change, but return false.
///
/// This is intended for use by rcu_barrier()-like primitives, -not-
/// for normal grace-period use.  IMPORTANT:  The callback you enqueue
/// will wait for all prior callbacks, NOT necessarily for a grace
/// period.  You have been warned.
///
/// # Safety
/// Both are valid, and the caller may change them.
#[no_mangle]
pub unsafe extern "C" fn rcu_segcblist_entrain(rsclp: *mut SegList, rhp: *mut Head) -> bool {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if total(rsclp).load(Relaxed) == 0 {
            return false;
        }
        rcu_segcblist_inc_len(rsclp);
        smp_mb(); // Ensure counts are updated before callback is entrained.
        (*rhp).next = null_mut();
        let i = (WAIT_TAIL..NSEGS)
            .rev()
            .find(|&i| !segment_empty(rsclp, i))
            .unwrap_or(DONE_TAIL);
        add_seglen(rsclp, i, 1);
        tail(rsclp, i).write_volatile(rhp);
        for i in i..NSEGS {
            set_tail(rsclp, i, &raw mut (*rhp).next);
        }
    }
    true
}

/// Extract only those callbacks ready to be invoked from the specified
/// rcu_segcblist structure and place them in the specified rcu_cblist
/// structure.
///
/// # Safety
/// Both are valid, and the caller may change them.
#[no_mangle]
pub unsafe extern "C" fn rcu_segcblist_extract_done_cbs(rsclp: *mut SegList, rclp: *mut List) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if !rcu_segcblist_ready_cbs(rsclp) {
            return; // Nothing to do.
        }
        let done = tail(rsclp, DONE_TAIL);
        (*rclp).len = seglen(rsclp, DONE_TAIL);
        *(*rclp).tail = (*rsclp).head;
        (&raw mut (*rsclp).head).write_volatile(*done);
        done.write_volatile(null_mut());
        (*rclp).tail = done;
        for i in (0..NSEGS).rev() {
            if tail(rsclp, i) == done {
                set_tail(rsclp, i, &raw mut (*rsclp).head);
            }
        }
        set_seglen(rsclp, DONE_TAIL, 0);
    }
}

/// Extract only those callbacks still pending (not yet ready to be
/// invoked) from the specified rcu_segcblist structure and place them in
/// the specified rcu_cblist structure.  Note that this loses information
/// about any callbacks that might have been partway done waiting for
/// their grace period.  Too bad!  They will have to start over.
///
/// # Safety
/// Both are valid, and the caller may change them.
#[no_mangle]
pub unsafe extern "C" fn rcu_segcblist_extract_pend_cbs(rsclp: *mut SegList, rclp: *mut List) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if !rcu_segcblist_pend_cbs(rsclp) {
            return; // Nothing to do.
        }
        let done = tail(rsclp, DONE_TAIL);
        (*rclp).len = 0;
        *(*rclp).tail = *done;
        (*rclp).tail = tail(rsclp, NEXT_TAIL);
        done.write_volatile(null_mut());
        for i in WAIT_TAIL..NSEGS {
            (*rclp).len = (*rclp).len.wrapping_add(seglen(rsclp, i));
            set_tail(rsclp, i, done);
            set_seglen(rsclp, i, 0);
        }
    }
}

/// Insert counts from the specified rcu_cblist structure in the
/// specified rcu_segcblist structure.
///
/// # Safety
/// Both are valid, and the caller may change them.
#[no_mangle]
pub unsafe extern "C" fn rcu_segcblist_insert_count(rsclp: *mut SegList, rclp: *mut List) {
    // SAFETY: Guaranteed by the caller.
    unsafe { rcu_segcblist_add_len(rsclp, (*rclp).len) };
}

/// Move callbacks from the specified rcu_cblist to the beginning of the
/// done-callbacks segment of the specified rcu_segcblist.
///
/// # Safety
/// Both are valid, and the caller may change them.
#[no_mangle]
pub unsafe extern "C" fn rcu_segcblist_insert_done_cbs(rsclp: *mut SegList, rclp: *mut List) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if (*rclp).head.is_null() {
            return; // No callbacks to move.
        }
        add_seglen(rsclp, DONE_TAIL, (*rclp).len);
        *(*rclp).tail = (*rsclp).head;
        (&raw mut (*rsclp).head).write_volatile((*rclp).head);
        for i in 0..NSEGS {
            if tail(rsclp, i) != &raw mut (*rsclp).head {
                break;
            }
            set_tail(rsclp, i, (*rclp).tail);
        }
        (*rclp).head = null_mut();
        (*rclp).tail = &raw mut (*rclp).head;
    }
}

/// Move callbacks from the specified rcu_cblist to the end of the
/// new-callbacks segment of the specified rcu_segcblist.
///
/// # Safety
/// Both are valid, and the caller may change them.
#[no_mangle]
pub unsafe extern "C" fn rcu_segcblist_insert_pend_cbs(rsclp: *mut SegList, rclp: *mut List) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if (*rclp).head.is_null() {
            return; // Nothing to do.
        }

        add_seglen(rsclp, NEXT_TAIL, (*rclp).len);
        tail(rsclp, NEXT_TAIL).write_volatile((*rclp).head);
        set_tail(rsclp, NEXT_TAIL, (*rclp).tail);
    }
}

/// The common part of `rcu_segcblist_advance()` and `srcu_segcblist_advance()`: `done` tells
/// whether a grace period has ended.
///
/// # Safety
/// `rsclp` is valid, and the caller may change it.
unsafe fn advance(rsclp: *mut SegList, done: impl Fn(*mut rcu_gp_seq) -> bool) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        warn_on(!is_enabled(rsclp));
        if rest_empty(rsclp, DONE_TAIL) {
            return;
        }

        // Find all callbacks whose grace periods have completed and put them
        // into the RCU_DONE_TAIL segment.
        let mut i = WAIT_TAIL;
        while i < NEXT_TAIL && done(&raw mut (*rsclp).gp_seq[i]) {
            set_tail(rsclp, DONE_TAIL, tail(rsclp, i));
            move_seglen(rsclp, i, DONE_TAIL);
            i += 1;
        }

        // If no callbacks moved, nothing more need be done.
        if i == WAIT_TAIL {
            return;
        }

        // Clean up tail pointers that might have been misordered above.
        for j in WAIT_TAIL..i {
            set_tail(rsclp, j, tail(rsclp, DONE_TAIL));
        }

        // Callbacks moved, so there might be an empty RCU_WAIT_TAIL
        // and a non-empty RCU_NEXT_READY_TAIL.  If so, copy the
        // RCU_NEXT_READY_TAIL segment to fill the RCU_WAIT_TAIL gap
        // created by the now-ready-to-invoke segments.
        for (i, j) in (i..NEXT_TAIL).zip(WAIT_TAIL..) {
            if tail(rsclp, j) == tail(rsclp, NEXT_TAIL) {
                break; // No more callbacks.
            }
            set_tail(rsclp, j, tail(rsclp, i));
            move_seglen(rsclp, i, j);
            (*rsclp).gp_seq[j] = (*rsclp).gp_seq[i];
        }
    }
}

/// Advance the callbacks in the specified rcu_segcblist structure based
/// on the current grace-period state.  Checks both normal and expedited
/// grace periods, advancing callbacks when either GP type completes.
///
/// # Safety
/// `rsclp` is valid, and the caller may change it.
#[no_mangle]
pub unsafe extern "C" fn rcu_segcblist_advance(rsclp: *mut SegList) {
    // We check against the current global GP state, which includes
    // proper memory barriers and handles special completion values.
    // SAFETY: Guaranteed by the caller. The state is one of the list.
    unsafe { advance(rsclp, |gsp| poll_state_synchronize_rcu_full(gsp)) };
}

/// "Accelerate" callbacks based on more-accurate grace-period information.
/// The reason for this is that RCU does not synchronize the beginnings and
/// ends of grace periods, and that callbacks are posted locally.  This in
/// turn means that the callbacks must be labelled conservatively early
/// on, as getting exact information would degrade both performance and
/// scalability.  When more accurate grace-period information becomes
/// available, previously posted callbacks can be "accelerated", marking
/// them to complete at the end of the earlier grace period.
///
/// This function operates on an rcu_segcblist structure, and also the
/// grace-period state gsp at which new callbacks would become
/// ready to invoke.  Returns true if there are callbacks that won't be
/// ready to invoke until the grace period represented by gsp, false otherwise.
///
/// # Safety
/// Both are valid, and the caller may change the list.
#[no_mangle]
pub unsafe extern "C" fn rcu_segcblist_accelerate(
    rsclp: *mut SegList,
    gsp: *mut rcu_gp_seq,
) -> bool {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        warn_on(!is_enabled(rsclp));
        if rest_empty(rsclp, DONE_TAIL) {
            return false;
        }

        // Find the segment preceding the oldest segment of callbacks
        // whose grace period completion is at or after that passed in via
        // "gsp", skipping any empty segments.  This oldest segment, along
        // with any later segments, can be merged in with any newly arrived
        // callbacks in the RCU_NEXT_TAIL segment, and assigned "gsp"
        // as their grace-period completion state.
        let older = (WAIT_TAIL..=NEXT_READY_TAIL)
            .rev()
            .find(|&i| !segment_empty(rsclp, i) && before((*rsclp).gp_seq[i].norm, (*gsp).norm))
            .unwrap_or(DONE_TAIL);

        // If all the segments contain callbacks that correspond to
        // earlier grace-period sequence numbers than "gsp", leave.
        // Assuming that the rcu_segcblist structure has enough
        // segments in its arrays, this can only happen if some of
        // the non-done segments contain callbacks that really are
        // ready to invoke.  This situation will get straightened
        // out by the next call to rcu_segcblist_advance().
        //
        // Also advance to the oldest segment of callbacks whose
        // ->gp_seq[] completion is at or after that passed in via "gsp",
        // skipping any empty segments.
        //
        // Note that segment "older" (and any lower-numbered segments
        // containing older callbacks) will be unaffected, and their
        // grace-period states remain unchanged.  For example, if older ==
        // WAIT_TAIL, then neither WAIT_TAIL nor DONE_TAIL will be touched.
        // Instead, the CBs in NEXT_TAIL will be merged with those in
        // NEXT_READY_TAIL and the grace-period state of NEXT_READY_TAIL
        // would be updated.  NEXT_TAIL would then be empty.
        let first = older + 1;
        if rest_empty(rsclp, older) || first >= NEXT_TAIL {
            return false;
        }

        // Accounting: everything after first is about to get merged into it.
        for j in first + 1..NSEGS {
            move_seglen(rsclp, j, first);
        }

        // Merge all later callbacks, including newly arrived callbacks,
        // into the segment located above.  Assign "gsp"
        // as the grace-period state in order to correctly handle the case
        // where there were no pending callbacks in the rcu_segcblist
        // structure other than in the RCU_NEXT_TAIL segment.
        for i in first..NEXT_TAIL {
            set_tail(rsclp, i, tail(rsclp, NEXT_TAIL));
            (*rsclp).gp_seq[i] = *gsp;
        }
    }
    true
}

/// Merge the source rcu_segcblist structure into the destination
/// rcu_segcblist structure, then initialize the source.  Any pending
/// callbacks from the source get to start over.  It is best to
/// advance and accelerate both the destination and the source
/// before merging.
///
/// # Safety
/// Both are valid, and the caller may change them.
#[no_mangle]
pub unsafe extern "C" fn rcu_segcblist_merge(dst_rsclp: *mut SegList, src_rsclp: *mut SegList) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        lupos_segcblist_assert_cpus_held();

        let mut lists: [List; 2] = array::from_fn(|_| List {
            head: null_mut(),
            tail: null_mut(),
            len: 0,
        });
        let [done, pending] = &mut lists;
        let (done, pending) = (&raw mut *done, &raw mut *pending);
        rcu_cblist_init(done);
        rcu_cblist_init(pending);

        rcu_segcblist_extract_done_cbs(src_rsclp, done);
        rcu_segcblist_extract_pend_cbs(src_rsclp, pending);

        // No need smp_mb() before setting length to 0, because CPU hotplug
        // lock excludes rcu_barrier.
        total(src_rsclp).store(0, Relaxed);

        rcu_segcblist_insert_count(dst_rsclp, done);
        rcu_segcblist_insert_count(dst_rsclp, pending);
        rcu_segcblist_insert_done_cbs(dst_rsclp, done);
        rcu_segcblist_insert_pend_cbs(dst_rsclp, pending);

        rcu_segcblist_init(src_rsclp);
    }
}

/// `rcu_segcblist_advance()` for SRCU: the callbacks up to `seq` are ready.
///
/// # Safety
/// `rsclp` is valid, and the caller may change it.
#[no_mangle]
pub unsafe extern "C" fn srcu_segcblist_advance(rsclp: *mut SegList, seq: usize) {
    // For SRCU, we only check norm.
    // SAFETY: Guaranteed by the caller. The state is one of the list.
    unsafe { advance(rsclp, |gsp| !before(seq, (*gsp).norm)) };
}

/// SRCU wrapper for rcu_segcblist_accelerate() - converts SRCU's unsigned
/// long GP sequence to rcu_gp_seq format with exp set to
/// RCU_GET_STATE_NOT_TRACKED (since SRCU does not use expedited GPs)
/// and calls the core rcu_segcblist_accelerate().
///
/// # Safety
/// `rsclp` is valid, and the caller may change it.
#[no_mangle]
pub unsafe extern "C" fn srcu_segcblist_accelerate(rsclp: *mut SegList, seq: usize) -> bool {
    let mut state = rcu_gp_seq {
        norm: seq,
        exp: NOT_TRACKED,
    };

    // SAFETY: Guaranteed by the caller.
    unsafe { rcu_segcblist_accelerate(rsclp, &mut state) }
}
