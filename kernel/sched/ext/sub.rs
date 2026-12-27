// SPDX-License-Identifier: GPL-2.0
// Continuation of the existing sub.rs against 126a30fae3bba11420ec2fcbde51a0a01bab1b5b.
// Native headers own every layout. Native leaves are an explicit, unqualified
// C runtime boundary; no old sub.c algorithm is used as an implementation.
#![allow(non_snake_case, non_upper_case_globals, missing_docs)]


use kernel::bindings::sched_ext_sub_native::*;
use kernel::ffi::{c_char, c_int};
#[cfg(CONFIG_EXT_SUB_SCHED)]
use kernel::ffi::{c_ulong, c_void};
#[cfg(CONFIG_EXT_SUB_SCHED)]
use core::ptr;

// bindgen gives an enumerator the type of its whole enum. Each constant below
// takes the type of the field or argument it is used with; values stay native.
#[cfg(CONFIG_EXT_SUB_SCHED)]
macro_rules! native_consts {
    ($ty:ty: $($name:ident)*) => {
        $(const $name: $ty = kernel::bindings::sched_ext_sub_native::$name as $ty;)*
    };
}

// enum scx_ent_flags: sched_ext_entity.flags
#[cfg(CONFIG_EXT_SUB_SCHED)]
native_consts!(u32:
    SCX_TASK_QUEUED SCX_TASK_RUN_TRACKED SCX_TASK_IMMED SCX_TASK_PROTECTED
    SCX_TASK_REENQ_REASON_MASK SCX_TASK_REENQ_CAP
);

// enum scx_dsq_id_flags, scx_cap_flags, scx_enq_flags, scx_reenq_flags
#[cfg(CONFIG_EXT_SUB_SCHED)]
native_consts!(u64:
    SCX_DSQ_RESCUE
    __SCX_CAP_ALL SCX_CAP_BASE SCX_CAPS_REENQ_ON_LOSS
    SCX_ENQ_HEAD SCX_ENQ_PREEMPT SCX_ENQ_IMMED SCX_ENQ_RESCUE SCX_ENQ_REENQ
    SCX_ENQ_IGNORE_CAPS SCX_ENQ_APPLY_SLICE SCX_ENQ_SLICE_DFL
    SCX_REENQ_CAP_REVOKE
    SCX_CID_SCHED_NONE SCX_CID_SCHED_SELF
);
#[cfg(CONFIG_EXT_SUB_SCHED)]
include!("sched_ext_sub_tree.rs");
#[cfg(CONFIG_EXT_SUB_SCHED)]
include!("sched_ext_sub_cid_sched.rs");
#[cfg(CONFIG_EXT_SUB_SCHED)]
include!("sched_ext_sub_rescue.rs");
#[cfg(CONFIG_EXT_SUB_SCHED)]
include!("sched_ext_sub_ecaps.rs");
#[cfg(CONFIG_EXT_SUB_SCHED)]
include!("sched_ext_sub_caps.rs");
#[cfg(CONFIG_EXT_SUB_SCHED)]
include!("sched_ext_sub_lifecycle.rs");
#[cfg(not(CONFIG_EXT_SUB_SCHED))]
include!("sched_ext_sub_disabled.rs");

/// Disabled-config fallback retained from the original Rust owner.
///
/// # Safety
/// No pointer is read or written in this configuration.
#[cfg(not(CONFIG_EXT_SUB_SCHED))]
pub unsafe fn scx_bpf_sub_grant(_: u64, _: u64, _: *const scx_cmask,
                                _: *mut scx_cmask, _: *const bpf_prog_aux) -> i32 { -95 }
/// Disabled-config fallback retained from the original Rust owner.
///
/// # Safety
/// No pointer is read or written in this configuration.
#[cfg(not(CONFIG_EXT_SUB_SCHED))]
pub unsafe fn scx_bpf_sub_revoke(_: u64, _: u64, _: *const scx_cmask, _: *const bpf_prog_aux) {}
/// Disabled-config fallback retained from the original Rust owner.
///
/// # Safety
/// No pointer is read or written in this configuration.
#[cfg(not(CONFIG_EXT_SUB_SCHED))]
pub unsafe fn scx_bpf_sub_caps(_: u64, _: u64, _: *mut scx_cmask, _: *const bpf_prog_aux) -> i32 { -95 }
/// Disabled-config fallback retained from the original Rust owner.
///
/// # Safety
/// No pointer is read or written in this configuration.
#[cfg(not(CONFIG_EXT_SUB_SCHED))]
pub unsafe fn scx_bpf_sub_kill_bstr(_: u64, _: *mut c_char, _: *mut u64, _: u32, _: *const bpf_prog_aux) -> i32 { -95 }

// SOURCE-COMMIT: d482bb509b7d065808de40ce78b5bca39f40b783
