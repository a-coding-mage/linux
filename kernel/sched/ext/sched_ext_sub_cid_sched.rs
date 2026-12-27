// SPDX-License-Identifier: GPL-2.0
// Which sched runs on each cid, for ops.sub_cid_sched_updated(). See sub.c.

/// Loaded scheds which implement ops.sub_cid_sched_updated(), under the enable mutex.
static mut SCX_NR_OPS_CID_SCHED_UPDATED: i32 = 0;

/// Resolve what `from` sees when `sch` runs on a cid.
///
/// NONE when sch is NULL or outside from's subtree, SELF for from itself, or the
/// cgroup id of the direct child of from on the way down to sch.
///
/// # Safety
/// from and a non-NULL sch are live.
unsafe fn scx_cid_sched_id_from(sch: *mut scx_sched, from: *mut scx_sched) -> u64 {
    // SAFETY: A proper descendant of from has an ancestor one level below it.
    unsafe {
        if sch.is_null() || !lupos_scx_sub_is_descendant(sch, from) {
            return SCX_CID_SCHED_NONE;
        }
        if sch == from {
            return SCX_CID_SCHED_SELF;
        }
        let child = lupos_scx_sub_ancestor(sch, ((*from).level + 1) as u32);
        (*lupos_scx_sub_ops(child)).sub_cgroup_id
    }
}

/// Notify from of what it now sees running on rq's cid.
///
/// # Safety
/// rq is locked; from and a non-NULL sch are live.
unsafe fn scx_cid_notify_sched_updated(rq: *mut rq, sch: *mut scx_sched, from: *mut scx_sched) {
    // SAFETY: See above.
    unsafe {
        if lupos_scx_sub_has_cid_sched_op(from) {
            lupos_scx_sub_call_cid_sched_op(from, rq, lupos_scx_sub_cpu_cid(lupos_scx_sub_cpu(rq)),
                scx_cid_sched_id_from(sch, from));
        }
    }
}

/// Update rq->scx.sched and notify the scheds affected.
///
/// Every sched whose scx_cid_sched_id_from() value changes is notified of the new
/// one. Above the deepest common ancestor of the two scheds, both map to the same
/// child, so the walk stops there. When the task on one side is not an ext task,
/// there is no common ancestor and only the other side is walked.
///
/// # Safety
/// rq is locked and its CPU's running session opens for sch, or closes if sch is
/// NULL. Both scheds are live.
#[no_mangle]
pub unsafe extern "C" fn scx_cid_sched_update(rq: *mut rq, sch: *mut scx_sched) {
    // SAFETY: Levels index each sched's own ancestors array.
    unsafe {
        let prev = (*rq).scx.sched;
        lupos_scx_sub_assert_cid_sched_rq(rq);
        if !lupos_scx_sub_cid_sched_updated_on() || prev == sch {
            return;
        }
        (*rq).scx.sched = sch;
        let mut common = -1;
        if !prev.is_null() && !sch.is_null() {
            let mut level = (*prev).level.min((*sch).level);
            while level >= 0 {
                if lupos_scx_sub_ancestor(prev, level as u32) == lupos_scx_sub_ancestor(sch, level as u32) {
                    break;
                }
                level -= 1;
            }
            common = level;
            scx_cid_notify_sched_updated(rq, sch, lupos_scx_sub_ancestor(prev, common as u32));
        }
        for from in [prev, sch] {
            if from.is_null() {
                continue;
            }
            let mut level = common + 1;
            while level <= (*from).level {
                scx_cid_notify_sched_updated(rq, sch, lupos_scx_sub_ancestor(from, level as u32));
                level += 1;
            }
        }
    }
}

/// Maintain rq->scx.sched if sch has the op.
///
/// The first such sched turns the key on and then initializes every rq from the
/// task running there, in that order so that no session change in between goes
/// unrecorded. While the key is off every rq->scx.sched is NULL.
///
/// # Safety
/// Caller holds the enable mutex and sch's has_op is filled in.
#[no_mangle]
pub unsafe extern "C" fn scx_ops_cid_sched_updated_enable(sch: *mut scx_sched) {
    // SAFETY: The enable mutex protects the count, each rq lock its rq.
    unsafe {
        lupos_scx_sub_assert_cid_sched_enable();
        if !lupos_scx_sub_has_cid_sched_op(sch) {
            return;
        }
        SCX_NR_OPS_CID_SCHED_UPDATED += 1;
        if SCX_NR_OPS_CID_SCHED_UPDATED != 1 {
            return;
        }
        lupos_scx_sub_cid_sched_updated_set(true);
        let limit = lupos_scx_sub_possible_limit();
        let mut cpu = lupos_scx_sub_possible_scan(0);
        while cpu < limit {
            let rq = lupos_scx_sub_cpu_rq(cpu as c_int);
            let mut rf = core::mem::MaybeUninit::<rq_flags>::uninit();
            lupos_scx_sub_rq_lock(rq, rf.as_mut_ptr());
            let p = lupos_scx_sub_rq_donor(rq);
            if lupos_scx_sub_lifecycle_task_is_ext(p)
                && scx_shared_flags_read(ptr::addr_of!((*p).scx)) & SCX_TASK_RUN_TRACKED != 0
            {
                (*rq).scx.sched = lupos_scx_sub_task_sched(p);
            }
            lupos_scx_sub_rq_unlock(rq, rf.as_mut_ptr());
            cpu = lupos_scx_sub_possible_scan(cpu.wrapping_add(1));
        }
    }
}

/// Stop maintaining rq->scx.sched for sch.
///
/// Close the session on every rq that still points at sch, before ops.exit(), so
/// that no sched is notified of sch once it is gone. A task that blocked while its
/// cpu's dispatch had the rq lock dropped is put and set next again without a
/// restart, so rq->scx.sched keeps sch until the pick completes. The last sched
/// with the op turns the key off first and clears every rq. A sched whose enable
/// failed before its has_op fill was never counted, so has_op gates the decrement.
///
/// # Safety
/// Caller holds the enable mutex and sch's tasks are all gone.
#[no_mangle]
pub unsafe extern "C" fn scx_ops_cid_sched_updated_disable(sch: *mut scx_sched) {
    // SAFETY: The enable mutex protects the count, each rq lock its rq.
    unsafe {
        lupos_scx_sub_assert_cid_sched_disable();
        let mut last = false;
        if lupos_scx_sub_has_cid_sched_op(sch) {
            SCX_NR_OPS_CID_SCHED_UPDATED -= 1;
            last = SCX_NR_OPS_CID_SCHED_UPDATED == 0;
        }
        if last {
            lupos_scx_sub_cid_sched_updated_set(false);
        }
        let limit = lupos_scx_sub_possible_limit();
        let mut cpu = lupos_scx_sub_possible_scan(0);
        while cpu < limit {
            let rq = lupos_scx_sub_cpu_rq(cpu as c_int);
            let mut rf = core::mem::MaybeUninit::<rq_flags>::uninit();
            lupos_scx_sub_rq_lock(rq, rf.as_mut_ptr());
            if (*rq).scx.sched == sch {
                scx_cid_sched_update(rq, ptr::null_mut());
            }
            if last {
                (*rq).scx.sched = ptr::null_mut();
            }
            lupos_scx_sub_rq_unlock(rq, rf.as_mut_ptr());
            cpu = lupos_scx_sub_possible_scan(cpu.wrapping_add(1));
        }
    }
}
