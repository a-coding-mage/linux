// SPDX-License-Identifier: GPL-2.0
// Source repair of the existing ext.rs against the pinned native baseline
// 126a30fae3bba11420ec2fcbde51a0a01bab1b5b. Not a completed translation.
// Native leaves are an explicit, unqualified C runtime boundary.
#![allow(
    non_snake_case,
    non_upper_case_globals,
    missing_docs,
    unreachable_pub,
    // The re-exports below also name bodies that only native C calls.
    unused_imports
)]


use core::{mem::MaybeUninit, ptr};
use kernel::bindings::sched_ext_core_native::*;
use kernel::ffi::{c_char, c_int, c_long, c_uint, c_ulong};

// bindgen gives an enumerator the type of its whole enum. Each constant below
// takes the type of the field or argument it is used with; values stay native.
macro_rules! native_consts {
    ($ty:ty: $($name:ident)*) => {
        $(
            pub(crate) const $name: $ty = kernel::bindings::sched_ext_core_native::$name as $ty;
        )*
    };
}

// enum scx_ent_flags: sched_ext_entity.flags
native_consts!(u32:
    SCX_TASK_QUEUED SCX_TASK_IN_CUSTODY SCX_TASK_RESET_RUNNABLE_AT SCX_TASK_DEQD_FOR_SLEEP
    SCX_TASK_SUB_INIT SCX_TASK_IMMED SCX_TASK_PROTECTED SCX_TASK_CURSOR
    SCX_TASK_STATE_MASK SCX_TASK_NONE SCX_TASK_INIT_BEGIN SCX_TASK_INIT SCX_TASK_READY
    SCX_TASK_ENABLED SCX_TASK_DEAD
    SCX_TASK_REENQ_REASON_MASK SCX_TASK_REENQ_KFUNC SCX_TASK_REENQ_IMMED
    SCX_TASK_REENQ_PREEMPTED SCX_TASK_REENQ_CAP
);

// enum scx_public_consts, scx_dsq_id_flags: slices and DSQ ids
native_consts!(u64:
    SCX_SLICE_DFL SCX_SLICE_INF
    SCX_DSQ_FLAG_BUILTIN SCX_DSQ_INVALID SCX_DSQ_GLOBAL SCX_DSQ_LOCAL SCX_DSQ_BYPASS
    SCX_DSQ_REJECT SCX_DSQ_RESCUE SCX_DSQ_LOCAL_ON SCX_DSQ_LOCAL_CPU_MASK
);

// enum scx_ops_flags, scx_exit_flags, scx_sched_pcpu_flags, scx_cap_flags
native_consts!(u64:
    SCX_OPS_KEEP_BUILTIN_IDLE SCX_OPS_ENQ_LAST SCX_OPS_ENQ_EXITING SCX_OPS_SWITCH_PARTIAL
    SCX_OPS_ALLOW_QUEUED_WAKEUP
    SCX_OPS_ENQ_MIGRATION_DISABLED SCX_OPS_BUILTIN_IDLE_PER_NODE SCX_OPS_ALWAYS_ENQ_IMMED
    SCX_OPS_TID_TO_TASK SCX_OPS_ALL_FLAGS SCX_OPS_HAS_CPU_PREEMPT
    SCX_EFLAG_INITIALIZED SCX_SCHED_PCPU_BYPASSING
    __SCX_CAP_ALL SCX_CAP_BASE
);

// enum scx_enq_flags, scx_deq_flags, scx_reenq_flags, scx_kick_flags
native_consts!(u64:
    SCX_ENQ_HEAD SCX_ENQ_CPU_SELECTED SCX_ENQ_PREEMPT SCX_ENQ_IMMED SCX_ENQ_RESCUE
    SCX_ENQ_REENQ SCX_ENQ_LAST SCX_ENQ_CLEAR_OPSS SCX_ENQ_DSQ_PRIQ SCX_ENQ_NESTED
    SCX_ENQ_GDSQ_FALLBACK SCX_ENQ_IGNORE_CAPS SCX_ENQ_APPLY_SLICE SCX_ENQ_SLICE_DFL
    SCX_DEQ_SLEEP SCX_DEQ_CORE_SCHED_EXEC SCX_DEQ_SCHED_CHANGE
    SCX_REENQ_ANY SCX_REENQ_CAP_REVOKE SCX_REENQ_TSR_RQ_OPEN SCX_REENQ_TSR_NOT_FIRST
    __SCX_REENQ_FILTER_MASK __SCX_REENQ_TSR_MASK
    SCX_KICK_IDLE SCX_KICK_PREEMPT SCX_KICK_WAIT
);

// enum scx_ops_state: sched_ext_entity.ops_state
native_consts!(c_ulong: SCX_OPSS_NONE SCX_OPSS_QUEUEING SCX_OPSS_QUEUED SCX_OPSS_DISPATCHING);

// internal.h macros over enum operands, carried by enumerators.
pub(crate) const SCX_OPSS_STATE_MASK: c_ulong =
    kernel::bindings::sched_ext_core_native::LUPOS_SCX_CORE_OPSS_STATE_MASK as c_ulong;
pub(crate) const SCX_OPSS_QSEQ_MASK: c_ulong =
    kernel::bindings::sched_ext_core_native::LUPOS_SCX_CORE_OPSS_QSEQ_MASK as c_ulong;

// Existing identities now project F01's exact native enum authority.
pub const SCX_SLICE_OOB_DUR_BITS: u32 =
    kernel::bindings::sched_ext_core_native::SCX_SLICE_OOB_DUR_BITS as u32;
pub const SCX_SLICE_OOB_ID_BITS: u32 =
    kernel::bindings::sched_ext_core_native::SCX_SLICE_OOB_ID_BITS as u32;
pub const SCX_SLICE_OOB_DUR_MASK: u64 =
    kernel::bindings::sched_ext_core_native::SCX_SLICE_OOB_DUR_MASK as u64;
pub const SCX_SLICE_OOB_ID_SHIFT: u32 =
    kernel::bindings::sched_ext_core_native::SCX_SLICE_OOB_ID_SHIFT as u32;
pub const SCX_SLICE_OOB_ID_MASK: u64 =
    kernel::bindings::sched_ext_core_native::SCX_SLICE_OOB_ID_MASK as u64;
pub const SCX_SLICE_OOB_PENDING: u64 =
    kernel::bindings::sched_ext_core_native::SCX_SLICE_OOB_PENDING as u64;

mod sched_ext_core_slice_cursor;
// Select the Rust-owned body over internal.h's native declaration glob.
pub(crate) use sched_ext_core_slice_cursor::{scx_task_slice_ended, update_curr_scx};

mod sched_ext_core_task_lifetime;
// Explicit owned identities take precedence over matching native declarations.
pub(crate) use sched_ext_core_task_lifetime::{
    __scx_disable_and_exit_task, __scx_enable_task, __scx_init_task,
    __scx_task_iter_maybe_relock, __scx_task_iter_rq_unlock, init_scx_entity,
    lupos_scx_core_task_dead_unpublish_body,
    lupos_scx_core_task_post_fork_publish_body,
    lupos_scx_core_task_prio_changed_body, lupos_scx_core_task_reweight_body,
    lupos_scx_core_task_switched_from_body, lupos_scx_core_task_switched_to_body,
    lupos_scx_core_task_switching_to_body, sched_ext_dead, scx_alloc_tid,
    scx_allow_ttwu_queue, scx_cancel_fork, scx_check_setscheduler,
    scx_disable_and_exit_task, scx_disable_task, scx_enable_task, scx_fork,
    scx_get_task_state, scx_post_fork, scx_pre_fork, scx_set_task_state,
    scx_sub_init_cancel_task, scx_task_iter_next, scx_task_iter_next_locked,
    scx_task_iter_relock, scx_task_iter_start, scx_task_iter_stop,
    scx_task_iter_unlock, scx_tid_hash_insert, task_dead_and_done, task_should_scx,
};
#[cfg(CONFIG_EXT_GROUP_SCHED)]
pub(crate) use sched_ext_core_task_lifetime::tg_cgrp;
pub(crate) use sched_ext_core_slice_cursor::*;

mod sched_ext_core_cgroup;
pub(crate) use sched_ext_core_cgroup::{
    root_cgroup, scx_cgroup_exit, scx_cgroup_init, scx_cgroup_lock, scx_cgroup_unlock,
};
#[cfg(CONFIG_EXT_GROUP_SCHED)]
pub(crate) use sched_ext_core_cgroup::{
    lupos_scx_core_cgroup_tg_cgrp, scx_cgroup_can_attach, scx_cgroup_cancel_attach,
    scx_cgroup_move_task, scx_cgroup_task_sched, scx_group_set_bandwidth,
    scx_group_set_idle, scx_group_set_weight, scx_tg_init, scx_tg_knob_sched,
    scx_tg_offline, scx_tg_online, scx_tg_sched,
};

mod sched_ext_core_object_lifetime;
pub(crate) use sched_ext_core_object_lifetime::{
    alloc_exit_info, alloc_pnode, destroy_dsq, exit_dsq, free_exit_info, free_pnode,
    lupos_scx_core_object_enable_seq_body, lupos_scx_core_object_events_body,
    lupos_scx_core_object_free_dsq_irq_body, lupos_scx_core_object_free_dsq_rcu_body,
    lupos_scx_core_object_hotplug_seq_body, lupos_scx_core_object_link_locked_body,
    lupos_scx_core_object_nr_rejected_body, lupos_scx_core_object_ops_body,
    lupos_scx_core_object_release_body, lupos_scx_core_object_sched_free_body,
    lupos_scx_core_object_state_body, lupos_scx_core_object_switch_all_body,
    lupos_scx_core_object_uevent_body, lupos_scx_core_object_unlink_locked_body,
    scx_alloc_and_add_sched, scx_exit_reason, scx_init_dsq, scx_link_sched,
    scx_alloc_kern_arena_objs, scx_free_kern_arena_objs, scx_sched_sysfs_add,
    scx_unlink_sched,
};
#[cfg(CONFIG_EXT_SUB_SCHED)]
pub(crate) use sched_ext_core_object_lifetime::{
    lupos_scx_core_object_caps_body, lupos_scx_core_object_caps_one_body,
};

mod sched_ext_core_exit_dump;
pub(crate) use sched_ext_core_exit_dump::{
    lupos_scx_exit_bpf_dump_bstr, lupos_scx_exit_bpf_error_bstr,
    lupos_scx_exit_bpf_exit_bstr, lupos_scx_exit_bstr_format_body,
    lupos_scx_exit_disable_dump_locked, lupos_scx_exit_disable_irq_workfn,
    lupos_scx_exit_disable_workfn, lupos_scx_exit_dump_line,
    lupos_scx_exit_dump_state_locked, lupos_scx_exit_handle_lockup,
    lupos_scx_exit_propagate_irq_workfn, lupos_scx_exit_vexit, print_scx_info,
    scx_claim_exit, scx_disable, scx_dump_state, scx_exit_bstr, scx_finish_exit,
    scx_flush_disable_work, scx_hardlockup, scx_log_sched_disable,
    scx_rcu_cpu_stall, scx_softlockup,
};

mod sched_ext_core_enqueue;
pub(crate) use sched_ext_core_enqueue::{
    clear_direct_dispatch, clr_task_runnable, dequeue_task_scx,
    direct_dispatch, dispatch_dequeue_locked, dsq_dec_nr, dsq_inc_nr,
    enqueue_task_scx, find_dsq_for_dispatch, lupos_scx_core_enq_priq_less_body,
    mark_direct_dispatch, ops_dequeue, refill_task_slice_dfl, rq_owned_post_enq,
    scx_dispatch_dequeue, scx_dispatch_enqueue, scx_do_enqueue_task, scx_rq_online,
    scx_task_unlink_from_dsq, set_task_runnable, task_leave_custody, task_runnable,
    task_scx_migrating,
    wakeup_preempt_scx, yield_task_scx, yield_to_task_scx,
};

mod sched_ext_core_consume;
pub(crate) use sched_ext_core_consume::{
    dispatch_to_local_dsq, finish_dispatch, maybe_queue_balance_callback,
    move_task_between_dsqs, scx_consume_dispatch_q, scx_consume_global_dsq,
    scx_flush_dispatch_buf, scx_move_local_task_to_local_dsq,
    task_can_run_on_remote_rq, unlink_dsq_and_switch_rq_lock,
};

mod sched_ext_core_bypass;
pub(crate) use sched_ext_core_bypass::{
    bypass_lb_cpu, bypass_lb_node, dec_bypass_depth, enable_bypass_dsp,
    inc_bypass_depth, lupos_scx_core_bypass_cpu_cursor_body, scx_bypass,
    scx_bypass_lb_timerfn, scx_disable_bypass_dsp, unbypass_renotify_idle,
};

mod sched_ext_core_root_transition;
pub(crate) use sched_ext_core_root_transition::{
    lupos_scx_root_attach_bw_body, lupos_scx_root_detach_fair_body,
    lupos_scx_root_disable_change_body, lupos_scx_root_enable_body,
    lupos_scx_root_enable_change_body, lupos_scx_root_enable_work_body,
    lupos_scx_root_restore_bw_body, lupos_scx_root_set_enable_state,
    scx_root_disable, scx_validate_ops,
};

mod sched_ext_core_placement_tick;
pub(crate) use sched_ext_core_placement_tick::{
    lupos_scx_core_pt_check_timeouts_locked_body,
    lupos_scx_core_pt_refresh_interval_rcu_body,
    lupos_scx_core_pt_rq_offline_body, lupos_scx_core_pt_rq_online_body,
    lupos_scx_core_pt_select_task_rq_body, lupos_scx_core_pt_set_cpus_allowed_body,
    lupos_scx_core_pt_task_tick_body, lupos_scx_core_pt_task_woken_body,
    lupos_scx_core_pt_watchdog_work_body, refresh_watchdog,
    scx_rq_activate, scx_rq_deactivate, scx_tick,
};
#[cfg(CONFIG_NO_HZ_FULL)]
pub(crate) use sched_ext_core_placement_tick::scx_can_stop_tick;

mod sched_ext_core_query_events;
pub(crate) use sched_ext_core_query_events::{__scx_bpf_now, scx_read_events};

mod sched_ext_core_structops_btf;

mod inlines_header;
pub(crate) use inlines_header::scx_dispatch_sched;

mod sched_ext_core_pick;
pub(crate) use sched_ext_core_pick::{
    ext_server_init, ext_server_pick_task, kick_sync_wait_bal_cb, pick_task_scx,
    put_prev_task_scx, set_next_task_scx,
};
#[cfg(CONFIG_SCHED_CORE)]
pub(crate) use sched_ext_core_pick::scx_prio_less;

mod sched_ext_core_deferred_kick;
pub(crate) use sched_ext_core_deferred_kick::{
    alloc_kick_syncs, free_kick_syncs, reenq_local, run_deferred,
    schedule_deferred_locked, schedule_dsq_reenq, scx_kick_cpu, scx_wait_dispatching,
    lupos_scx_core_deferred_bal_body, lupos_scx_core_deferred_irq_body,
    lupos_scx_core_deferred_kick_irq_body,
    lupos_scx_core_deferred_add_local_body, lupos_scx_core_deferred_add_user_body,
    lupos_scx_core_deferred_pop_local_body, lupos_scx_core_deferred_pop_user_body,
    lupos_scx_core_deferred_reenq_local_body, lupos_scx_core_deferred_reenq_user_body,
};

mod sched_ext_core_kfunc_dispatch;
mod sched_ext_core_kfunc_dsq;

mod sched_ext_core_registration_init;

pub fn u32_before(a: u32, b: u32) -> bool {
    (a.wrapping_sub(b) as i32) < 0
}

/// Check signed range before converting to the native CPU index (ext.c:970-973).
///
/// # Safety
/// Native CPU topology state is initialized and available in the caller's
/// scheduler context. No validity precondition is imposed on cpu: its lower
/// and upper bounds are checked before consulting the possible-CPU bitmap.
unsafe fn __cpu_valid(cpu: i32) -> bool {
    // SAFETY: nr_cpu_ids is native configured state. cpu_possible is only
    // called for a nonnegative in-range CPU, so no invalid bit is accessed.
    unsafe {
        lupos_scx_core_likely_cpu_valid(
            cpu >= 0
                && (cpu as u32) < lupos_scx_core_nr_cpu_ids()
                && lupos_scx_core_cpu_possible(cpu),
        )
    }
}

/// Check a BPF CPU argument and request scheduler error exit on failure.
///
/// # Safety
/// sch must be live under the caller's original scheduler lifetime protection.
/// where_ is NULL or a readable NUL-terminated string for the whole synchronous
/// native diagnostic call; that call must be legal in the caller's context.
#[no_mangle]
pub unsafe extern "C" fn scx_cpu_valid(
    sch: *mut scx_sched,
    cpu: i32,
    where_: *const c_char,
) -> bool {
    // SAFETY: The caller pins sch and the optional diagnostic string. The
    // native leaf expands the real scx_error macro and preserves NULL handling.
    unsafe {
        if __cpu_valid(cpu) {
            true
        } else {
            lupos_scx_core_error_invalid_cpu(sch, cpu, where_);
            false
        }
    }
}

/// Set an unprotected task's slice, superseding its pending out-of-band request.
///
/// # Safety
/// p is live and the caller holds p's current rq lock, stabilizing task flags,
/// rq association and slice ownership. slice is a native u64 duration or
/// SCX_SLICE_INF. The native lock assertion and atomic primitives remain live.
#[no_mangle]
pub unsafe extern "C" fn scx_set_task_slice(p: *mut task_struct, slice: u64) -> bool {
    // SAFETY: The caller pins p under its rq lock. Protected-task rejection
    // returns without changing either slice or OOB; successful slice assignment
    // precedes the native read-then-set clearing of a pending request.
    unsafe {
        if !set_task_slice_keep_oob(p, slice) {
            return false;
        }
        clear_task_slice_oob(p);
        true
    }
}

/// Apply the original bypass-slice parameter range (100us through 100ms).
///
/// # Safety
/// Only the native parameter callback may supply its live parameter descriptor
/// and readable NUL-terminated input; the descriptor's unsigned-int storage is
/// writable under the native parameter subsystem's serialization.
#[export_name = "lupos_scx_core_set_slice_us"]
pub unsafe extern "C" fn set_slice_us(val: *const c_char, kp: *const kernel_param) -> c_int {
    // SAFETY: Native parser keeps configured parameter behavior and owns the
    // descriptor's layout; arguments retain the callback's lifetime.
    unsafe {
        lupos_scx_core_param_set_uint_minmax(
            val, kp, 100, 100 * LUPOS_SCX_CORE_USEC_PER_MSEC as c_uint,
        )
    }
}

/// Apply the original bypass load-balance range (disabled through 10s).
///
/// # Safety
/// Same parameter descriptor, input and subsystem-serialization requirements
/// as set_slice_us; kp must refer to the unsigned-int interval parameter.
#[export_name = "lupos_scx_core_set_bypass_lb_intv_us"]
pub unsafe extern "C" fn set_bypass_lb_intv_us(
    val: *const c_char, kp: *const kernel_param,
) -> c_int {
    // SAFETY: Native parser receives the original inclusive limits and live kp.
    unsafe {
        lupos_scx_core_param_set_uint_minmax(
            val, kp, 0, 10 * LUPOS_SCX_CORE_USEC_PER_SEC as c_uint,
        )
    }
}

/// Read the negotiated TID lookup static key.
///
/// # Safety
/// Caller must obey the surrounding scheduler lifetime protocol when using the
/// result to access the TID table. Reading a key does not pin that table.
pub(crate) unsafe fn scx_tid_to_task_enabled() -> bool {
    // SAFETY: This leaf reads the single native key using static_branch_likely.
    unsafe { lupos_scx_core_tid_to_task_enabled() }
}

/// Test whether a DSQ's lock domain is the containing rq.
///
/// # Safety
/// dsq points to a live initialized DSQ under the original caller lifetime
/// protocol. Pinning its storage does not make its id immutable.
pub(crate) unsafe fn dsq_is_rq_owned(dsq: *mut scx_dispatch_q) -> bool {
    // SAFETY: The native plain load is paired with live invalidation's native
    // store. Native race semantics remain held; no stable-id promise is added.
    unsafe {
        let id = scx_shared_dsq_id_read(dsq);
        id == SCX_DSQ_LOCAL
            || id == SCX_DSQ_REJECT
            || id == SCX_DSQ_RESCUE
    }
}

/// Convert a wrap-aware jiffies delta with the original signed-long result.
///
/// # Safety
/// at/now obey the native time_after range convention. The caller must keep
/// the original representable signed-long millisecond-delta domain; no new
/// arithmetic admission or change to native conversion policy is implied.
pub(crate) unsafe fn jiffies_delta_msecs(at: c_ulong, now: c_ulong) -> c_long {
    // SAFETY: Native time_after and conversion preserve configured HZ/word
    // width. Unsigned jiffies subtraction wraps just as in the native source.
    unsafe {
        if lupos_scx_core_time_after(at, now) {
            lupos_scx_core_jiffies_to_msecs(at.wrapping_sub(now)) as c_long
        } else {
            (lupos_scx_core_jiffies_to_msecs(now.wrapping_sub(at)) as c_long).wrapping_neg()
        }
    }
}

/// Test the original stable hierarchy's ancestor identity.
///
/// # Safety
/// Both schedulers and sch's complete flexible ancestor array are initialized
/// and pinned by the caller's original enable/RCU protection. Levels are the
/// nonnegative hierarchy indices established when the schedulers were linked.
#[no_mangle]
pub unsafe extern "C" fn scx_is_descendant(
    sch: *mut scx_sched, ancestor: *mut scx_sched,
) -> bool {
    // SAFETY: Compare levels before indexing sch's native flexible array.
    unsafe {
        if (*sch).level < (*ancestor).level {
            return false;
        }
        lupos_scx_core_ancestor_at(sch, (*ancestor).level) == ancestor
    }
}

/// Locate a scheduler's NUMA-node global DSQ for a valid CPU.
///
/// # Safety
/// sch's pnode array, its selected entry and the CPU topology are initialized
/// and pinned by the caller's original scheduler/hotplug lifetime protection.
pub(crate) unsafe fn find_global_dsq(sch: *mut scx_sched, cpu: i32) -> *mut scx_dispatch_q {
    // SAFETY: A valid possible CPU supplies an allocated native pnode index.
    unsafe {
        let node = lupos_scx_core_cpu_to_node(cpu);
        let pnode = *(*sch).pnode.add(node as usize);
        ptr::addr_of_mut!((*pnode).global_dsq)
    }
}

/// Look up a user DSQ under the caller's hash/RCU lifetime protection.
///
/// # Safety
/// sch's DSQ hash is initialized and pinned. Caller provides the native hash
/// reader protection and must continue it while using the returned DSQ.
pub(crate) unsafe fn find_user_dsq(sch: *mut scx_sched, dsq_id: u64) -> *mut scx_dispatch_q {
    // SAFETY: The native lookup borrows this stack key synchronously and uses
    // the one original dsq_hash_params instance with native offsets.
    unsafe { lupos_scx_core_dsq_lookup(ptr::addr_of_mut!((*sch).dsq_hash), &dsq_id) }
}

/// Choose a task's underlying policy class, preserving stop-task identity.
///
/// # Safety
/// p is live and its class, policy and priority are stable under the caller's
/// original scheduler locks. Returned native class storage has static lifetime.
pub(crate) unsafe fn scx_setscheduler_class(p: *mut task_struct) -> *const sched_class {
    // SAFETY: The task's native fields and class symbols remain valid here.
    unsafe {
        let stop = lupos_scx_core_stop_class();
        if scx_shared_class_read(p) == stop {
            stop
        } else {
            lupos_scx_core_setscheduler_class((*p).policy as c_int, (*p).prio)
        }
    }
}

/// Find the nearest non-bypassing ancestor's bypass DSQ, or the root's.
///
/// # Safety
/// The hierarchy and per-CPU scheduler storage remain live under the original
/// enqueue path's protection; cpu is valid and the appropriate rq is locked.
pub(crate) unsafe fn bypass_enq_target_dsq(
    sch: *mut scx_sched, cpu: i32,
) -> *mut scx_dispatch_q {
    // SAFETY: Hierarchy links are stable; the native per-CPU leaf only indexes
    // the caller's valid CPU. The disabled configuration does not walk parents.
    unsafe {
        #[cfg(CONFIG_EXT_SUB_SCHED)]
        let sch = {
            let mut at = sch;
            while !lupos_scx_core_parent(at).is_null()
                && lupos_scx_core_bypassing(at, cpu)
            {
                at = lupos_scx_core_parent(at);
            }
            at
        };
        lupos_scx_core_bypass_dsq(sch, cpu)
    }
}

/// Test immediate SCX execution availability while preserving dispatch promises.
///
/// # Safety
/// rq is live and its rq lock is held. Its next_class/current/SCX state remain
/// stable under that lock; enq_flags has the original enqueue flag semantics.
pub(crate) unsafe fn rq_is_open(rq: *mut rq, enq_flags: u64) -> bool {
    // SAFETY: The caller holds the rq lock; keep its native lockdep assertion
    // before any field read. Current is dereferenced only on the PREEMPT path.
    unsafe {
        lupos_scx_core_assert_rq_open(rq);
        let ext = lupos_scx_core_ext_class();
        if lupos_scx_core_class_above((*rq).next_class, ext) {
            return false;
        }
        if lupos_scx_core_class_above(ext, (*rq).next_class) {
            return true;
        }
        if (*rq).scx.flags & SCX_RQ_IN_DISPATCH != 0 {
            return true;
        }
        if enq_flags & SCX_ENQ_PREEMPT != 0 {
            // Native field access handles the configured curr/donor union.
            // Preserve the original plain rq->curr read, not READ_ONCE.
            let curr = lupos_scx_core_rq_curr(rq);
            return scx_shared_class_read(curr) != ext
                || lupos_scx_core_likely_not_protected(
                    scx_shared_flags_read(ptr::addr_of!((*curr).scx)) & SCX_TASK_PROTECTED == 0,
                );
        }
        false
    }
}

/// Account an rq unlock that may invalidate a core-wide scheduling pick.
///
/// # Safety
/// rq is live and locked, with current-CPU scheduling context pinned exactly
/// as required by the native pick/dispatch callsites.
pub(crate) unsafe fn scx_rq_lock_drop(rq: *mut rq) {
    // SAFETY: The native assertion is always retained. The configured field is
    // accessed only when CONFIG_SCHED_CORE supplies it and core scheduling is on.
    unsafe {
        lupos_scx_core_assert_rq_lock_drop(rq);
        #[cfg(CONFIG_SCHED_CORE)]
        if lupos_scx_core_sched_core_enabled(rq) {
            (*rq).scx.lock_drop_seq = (*rq).scx.lock_drop_seq.wrapping_add(1);
        }
    }
}

/// Transfer rq locking and any SCX callback lock tracking from one rq to another.
///
/// # Safety
/// Caller owns from's rq lock and is allowed to drop it and acquire to under
/// the original scheduler lock-order protocol. Both rqs remain live, local
/// per-CPU state is stable and IRQ/preemption context matches the native path.
/// No field borrowed under the old lock may remain assumed stable afterward.
pub(crate) unsafe fn switch_rq_lock(from: *mut rq, to: *mut rq) {
    // SAFETY: Keep tracking cleared before unlocking, count the drop while
    // from remains locked, and restore tracking only after locking to.
    unsafe {
        let tracked = lupos_scx_core_locked_rq() == from;
        if tracked {
            lupos_scx_core_update_locked_rq(ptr::null_mut());
        }
        scx_rq_lock_drop(from);
        lupos_scx_core_raw_spin_rq_unlock(from);
        lupos_scx_core_raw_spin_rq_lock(to);
        if tracked {
            lupos_scx_core_update_locked_rq(to);
        }
    }
}

/// Build this CPU's arena cmask from a cpumask.
///
/// The scratch lives in BPF-writable arena memory and its header can't be
/// trusted, so it is rewritten from kernel geometry rather than read.
///
/// # Safety
/// sch is a live cid-form scheduler with its scratch allocated and the CID
/// tables published. Caller holds an rq lock, so this CPU is the sole kernel
/// writer for as long as the returned address is in use.
pub(crate) unsafe fn scx_fill_cmask_scratch(
    sch: *mut scx_sched, cpumask: *const cpumask,
) -> *mut scx_cmask {
    // SAFETY: The CID owner initializes the native reference completely before
    // it is read.
    unsafe {
        let kern_va = lupos_scx_core_this_cmask_scratch(sch);
        let mut cmask_ref = MaybeUninit::<scx_cmask_ref>::uninit();
        scx_cmask_ref_init_kern(
            sch, kern_va, 0, lupos_scx_core_num_possible_cpus(), cmask_ref.as_mut_ptr(),
        );
        scx_cmask_ref_from_cpumask(cmask_ref.as_ptr(), cpumask);
        kern_va
    }
}

/// Invoke the proper typed affinity callback, constructing a CID arena cmask.
///
/// # Safety
/// sch/task/cpumask and the applicable ops callback are live and authorized.
/// Caller holds the relevant task rq lock, pins the CPU, CID tables and per-CPU
/// scratch allocation, and supplies rq or NULL according to the original
/// callback-tracking contract. Scratch is initialized for kernel geometry and
/// exclusively writable by this CPU; callbacks must not nest task guards.
pub(crate) unsafe fn scx_call_op_set_cpumask(
    sch: *mut scx_sched, rq: *mut rq, task: *mut task_struct, cpumask: *const cpumask,
) {
    // SAFETY: The native SCX_CALL_* leaves preserve typed union dispatch,
    // nested rq save/restore, task guards, warnings and arena-address handling.
    unsafe {
        if lupos_scx_core_is_cid_type() {
            lupos_scx_core_call_set_cmask(sch, rq, task, scx_fill_cmask_scratch(sch, cpumask));
        } else {
            lupos_scx_core_call_set_cpumask(sch, rq, task, cpumask);
        }
    }
}

/// Read the original native enable-state atomic.
///
/// # Safety
/// Caller must not infer stronger memory ordering or scheduler lifetime
/// protection than the original atomic_read provides.
pub(crate) unsafe fn scx_enable_state() -> scx_enable_state {
    // SAFETY: The single F00 native atomic retains its original initialization.
    unsafe { lupos_scx_core_enable_state_read() as scx_enable_state }
}

/// Atomically replace enable state and return the previous state.
///
/// # Safety
/// to is a valid native enable state; caller owns the original enable/disable
/// transition protocol, including its external locks and lifecycle ordering.
pub(crate) unsafe fn scx_set_enable_state(to: scx_enable_state) -> scx_enable_state {
    // SAFETY: Native atomic_xchg preserves the original read-modify-write order.
    unsafe { lupos_scx_core_enable_state_xchg(to as c_int) as scx_enable_state }
}

/// Atomically change a matching enable state, preserving try-cmpxchg semantics.
///
/// # Safety
/// Both arguments are valid native states and the caller owns the original
/// enable/disable protocol. This helper alone does not authorize a transition.
pub(crate) unsafe fn scx_tryset_enable_state(
    to: scx_enable_state, from: scx_enable_state,
) -> bool {
    // SAFETY: The writable expected-value scratch lives through exactly one
    // native try-cmpxchg call, matching the original local int from_v.
    unsafe {
        let mut from_v = from as c_int;
        lupos_scx_core_enable_state_try_cmpxchg(&mut from_v, to as c_int)
    }
}

/// Wait for the full ops-state word to change, retaining load-acquire semantics.
///
/// # Safety
/// p remains live and its opss state is SCX_QUEUEING or SCX_DISPATCHING. The
/// caller's context permits this busy-wait and must not prevent the owning
/// enqueue/dispatch path from making progress. opss includes its original qseq.
pub(crate) unsafe fn wait_ops_state(p: *mut task_struct, opss: c_ulong) {
    // SAFETY: Relax is executed before each acquire load, including the first;
    // comparing as native unsigned long matches C's usual signed conversion.
    unsafe {
        loop {
            lupos_scx_core_cpu_relax();
            if lupos_scx_core_ops_state_read_acquire(p) as c_ulong != opss {
                break;
            }
        }
    }
}

// SOURCE-COMMIT: d482bb509b7d065808de40ce78b5bca39f40b783
