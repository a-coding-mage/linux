// SPDX-License-Identifier: GPL-2.0
/*
 * Dynamic byte queue limits.  See include/linux/dynamic_queue_limits.h
 *
 * Copyright (c) 2011, Tom Herbert <therbert@google.com>
 */

use core::ffi::{c_int, c_uint, c_ulong, c_ushort};
use core::sync::atomic::{fence, Ordering};

const DQL_HIST_LEN: usize = 4;
const DQL_MAX_OBJECT: c_uint = c_uint::MAX / 16;
const DQL_MAX_LIMIT: c_uint = c_uint::MAX / 2 - DQL_MAX_OBJECT;
const BITS_PER_LONG: c_ulong = c_ulong::BITS as c_ulong;

/// `struct dql`. dynamic_queue_limits_helpers.c checks the layout.
#[repr(C)]
pub struct Dql {
    // Fields accessed in enqueue path (dql_queued).
    num_queued: c_uint,
    adj_limit: c_uint,
    last_obj_cnt: c_uint,
    stall_thrs: c_ushort,
    history_head: c_ulong,
    history: [c_ulong; DQL_HIST_LEN],
    // Fields accessed only by completion path (dql_completed).
    c: Completion,
}

/// The second cache line of `struct dql`.
#[repr(C, align(64))]
struct Completion {
    limit: c_uint,
    num_completed: c_uint,
    prev_ovlimit: c_uint,
    prev_num_queued: c_uint,
    prev_last_obj_cnt: c_uint,
    lowest_slack: c_uint,
    slack_start_time: c_ulong,
    max_limit: c_uint,
    min_limit: c_uint,
    slack_hold_time: c_uint,
    stall_max: c_ushort,
    last_reap: c_ulong,
    stall_cnt: c_ulong,
}

extern "C" {
    static mut jiffies: c_ulong;

    /// The dql_stall_detected trace event.
    fn lupos_dql_trace_stall(dql: *mut Dql, len: c_ulong, now: c_ulong);
}

#[inline(always)]
fn now() -> c_ulong {
    // SAFETY: jiffies is always readable; the timer interrupt changes it.
    unsafe { (&raw const jiffies).read_volatile() }
}

/// `time_after(a, b)`; `time_before()` with exchanged arguments.
#[inline(always)]
fn time_after(a: c_ulong, b: c_ulong) -> bool {
    (b.wrapping_sub(a) as isize) < 0
}

/// `time_after_eq(a, b)`; `time_before_eq()` with exchanged arguments.
#[inline(always)]
fn time_after_eq(a: c_ulong, b: c_ulong) -> bool {
    a.wrapping_sub(b) as isize >= 0
}

/// a - b, or 0 if that is negative.
#[inline(always)]
fn posdiff(a: c_uint, b: c_uint) -> c_uint {
    let diff = a.wrapping_sub(b);
    if diff as c_int > 0 {
        diff
    } else {
        0
    }
}

/// # Safety
/// `dql` is initialised and only this caller completes.
unsafe fn check_stall(dql: *mut Dql, stall_thrs: c_ushort) {
    if stall_thrs == 0 {
        return;
    }

    let stall_thrs = c_ulong::from(stall_thrs);
    let now = now();

    // SAFETY: Guaranteed by the caller. Other CPUs change only the history,
    // which is read with volatile accesses.
    unsafe {
        let c = &raw mut (*dql).c;

        // Check for a potential stall.
        if time_after_eq(now, (*c).last_reap.wrapping_add(stall_thrs)) {
            // We are trying to detect a period of at least @stall_thrs
            // jiffies without any Tx completions, but during first half
            // of which some Tx was posted.
            loop {
                let hist_head = (&raw const (*dql).history_head).read_volatile();
                // Pairs with smp_wmb() in dql_queued(). This is smp_rmb().
                fence(Ordering::Acquire);

                // Get the previous entry in the ring buffer, which is the
                // oldest sample.
                let mut t = hist_head
                    .wrapping_sub(DQL_HIST_LEN as c_ulong)
                    .wrapping_add(1)
                    .wrapping_mul(BITS_PER_LONG);

                // Advance start to continue from the last reap time.
                let after_reap = (*c).last_reap.wrapping_add(1);
                if time_after(after_reap, t) {
                    t = after_reap;
                }

                // Newest sample we should have already seen a completion for.
                let mut end = hist_head
                    .wrapping_mul(BITS_PER_LONG)
                    .wrapping_add(BITS_PER_LONG - 1);

                // Shrink the search space to [start, (now - start_thrs/2)] if
                // `end` is beyond the stall zone.
                if time_after(end.wrapping_add(stall_thrs / 2), now) {
                    end = now.wrapping_sub(stall_thrs / 2);
                }

                // Search for the queued time in [t, end].
                while time_after_eq(end, t) {
                    let bit = t as usize % (DQL_HIST_LEN * c_ulong::BITS as usize);
                    let word = (&raw const (*dql).history)
                        .cast::<c_ulong>()
                        .add(bit / c_ulong::BITS as usize)
                        .read_volatile();
                    if word >> (bit % c_ulong::BITS as usize) & 1 != 0 {
                        break;
                    }
                    t = t.wrapping_add(1);
                }

                // Variable t contains the time of the queue.
                if !time_after_eq(end, t) {
                    break;
                }

                // The ring buffer was modified in the meantime, retry.
                if hist_head != (&raw const (*dql).history_head).read_volatile() {
                    continue;
                }

                let len = now.wrapping_sub(t);
                (*c).stall_cnt = (*c).stall_cnt.wrapping_add(1);
                (*c).stall_max = (*c).stall_max.max(len as c_ushort);
                lupos_dql_trace_stall(dql, len, now);
                break;
            }
        }
        (*c).last_reap = now;
    }
}

/// Records completed count and recalculates the queue limit.
///
/// # Safety
/// `dql` is initialised and only this caller completes.
#[no_mangle]
pub unsafe extern "C" fn dql_completed(dql: *mut Dql, count: c_uint) {
    // SAFETY: Guaranteed by the caller. Other CPUs change only the fields of
    // the first cache line, which are read with volatile accesses.
    unsafe {
        let c = &mut (*dql).c;
        let num_queued = (&raw const (*dql).num_queued).read_volatile();
        // Read stall_thrs in advance since it belongs to the same (first)
        // cache line as ->num_queued. This way, check_stall() does not
        // need to touch the first cache line again later, reducing the window
        // of possible false sharing.
        let stall_thrs = (&raw const (*dql).stall_thrs).read_volatile();

        // Can't complete more than what's in queue.
        assert!(count <= num_queued.wrapping_sub(c.num_completed));

        let completed = c.num_completed.wrapping_add(count);
        let mut limit = c.limit;
        let mut ovlimit = posdiff(num_queued.wrapping_sub(c.num_completed), limit);
        let inprogress = num_queued.wrapping_sub(completed);
        let prev_inprogress = c.prev_num_queued.wrapping_sub(c.num_completed);
        let all_prev_completed = completed.wrapping_sub(c.prev_num_queued) as c_int >= 0;

        if (ovlimit != 0 && inprogress == 0) || (c.prev_ovlimit != 0 && all_prev_completed) {
            // Queue considered starved if:
            //   - The queue was over-limit in the last interval,
            //     and there is no more data in the queue.
            //  OR
            //   - The queue was over-limit in the previous interval and
            //     when enqueuing it was possible that all queued data
            //     had been consumed.  This covers the case when queue
            //     may have becomes starved between completion processing
            //     running and next time enqueue was scheduled.
            //
            //     When queue is starved increase the limit by the amount
            //     of bytes both sent and completed in the last interval,
            //     plus any previous over-limit.
            limit = limit
                .wrapping_add(posdiff(completed, c.prev_num_queued))
                .wrapping_add(c.prev_ovlimit);
            c.slack_start_time = now();
            c.lowest_slack = c_uint::MAX;
        } else if inprogress != 0 && prev_inprogress != 0 && !all_prev_completed {
            // Queue was not starved, check if the limit can be decreased.
            // A decrease is only considered if the queue has been busy in
            // the whole interval (the check above).
            //
            // If there is slack, the amount of excess data queued above
            // the amount needed to prevent starvation, the queue limit
            // can be decreased.  To avoid hysteresis we consider the
            // minimum amount of slack found over several iterations of the
            // completion routine.
            //
            // Slack is the maximum of
            //   - The queue limit plus previous over-limit minus twice
            //     the number of objects completed.  Note that two times
            //     number of completed bytes is a basis for an upper bound
            //     of the limit.
            //   - Portion of objects in the last queuing operation that
            //     was not part of non-zero previous over-limit.  That is
            //     "round down" by non-overlimit portion of the last
            //     queueing operation.
            let slack = posdiff(
                limit.wrapping_add(c.prev_ovlimit),
                completed.wrapping_sub(c.num_completed).wrapping_mul(2),
            );
            let slack_last_objs = if c.prev_ovlimit != 0 {
                posdiff(c.prev_last_obj_cnt, c.prev_ovlimit)
            } else {
                0
            };

            c.lowest_slack = c.lowest_slack.min(slack.max(slack_last_objs));

            let hold = c_ulong::from(c.slack_hold_time);
            if time_after(now(), c.slack_start_time.wrapping_add(hold)) {
                limit = posdiff(limit, c.lowest_slack);
                c.slack_start_time = now();
                c.lowest_slack = c_uint::MAX;
            }
        }

        // Enforce bounds on limit. An administrator may set min above max.
        if limit >= c.max_limit {
            limit = c.max_limit;
        } else if limit <= c.min_limit {
            limit = c.min_limit;
        }

        if limit != c.limit {
            c.limit = limit;
            ovlimit = 0;
        }

        (*dql).adj_limit = limit.wrapping_add(completed);
        c.prev_ovlimit = ovlimit;
        c.prev_last_obj_cnt = (&raw const (*dql).last_obj_cnt).read_volatile();
        c.num_completed = completed;
        c.prev_num_queued = num_queued;

        check_stall(dql, stall_thrs);
    }
}

/// Reset all dynamic values.
///
/// # Safety
/// `dql` is valid and not in use.
#[no_mangle]
pub unsafe extern "C" fn dql_reset(dql: *mut Dql) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let c = &raw mut (*dql).c;

        (*c).limit = (*c).min_limit;
        (*dql).num_queued = 0;
        (*c).num_completed = 0;
        (*dql).last_obj_cnt = 0;
        (*c).prev_num_queued = 0;
        (*c).prev_last_obj_cnt = 0;
        (*c).prev_ovlimit = 0;
        (*c).lowest_slack = c_uint::MAX;
        (*c).slack_start_time = now();

        (*c).last_reap = now();
        (*dql).history_head = now() / BITS_PER_LONG;
        (*dql).history = [0; DQL_HIST_LEN];
    }
}

/// # Safety
/// `dql` is valid for writes.
#[no_mangle]
pub unsafe extern "C" fn dql_init(dql: *mut Dql, hold_time: c_uint) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        (*dql).c.max_limit = DQL_MAX_LIMIT;
        (*dql).c.min_limit = 0;
        (*dql).c.slack_hold_time = hold_time;
        (*dql).stall_thrs = 0;
        dql_reset(dql);
    }
}
