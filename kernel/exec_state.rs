// SPDX-License-Identifier: GPL-2.0
/* Copyright (c) 2026 Christian Brauner <brauner@kernel.org> */
use core::cell::UnsafeCell;
use core::ffi::c_int;
use core::mem::offset_of;
use core::ptr::{null_mut, NonNull};
use core::sync::atomic::{AtomicPtr, Ordering};

use crate::layout::{callback_head, kmem_cache, refcount_t, task_struct, user_namespace};

const ENOMEM: c_int = 12;
const TASK_DUMPABLE_OFF: u32 = 0;
const TASK_DUMPABLE_ROOT: u32 = 2;

/// `struct task_exec_state`; exec_state_helpers.c checks that this is the layout of C.
#[repr(C)]
#[allow(missing_docs, non_camel_case_types)]
pub struct task_exec_state {
    pub count: refcount_t,
    pub dumpable: u32,
    pub user_ns: *mut user_namespace,
    pub rcu: callback_head,
}

#[allow(improper_ctypes)]
extern "C" {
    static mut init_task_exec_state: task_exec_state;

    fn kmem_cache_free(cache: *mut kmem_cache, object: *mut core::ffi::c_void);
    fn call_rcu(head: *mut callback_head, func: Option<unsafe extern "C" fn(*mut callback_head)>);

    // Inline functions and checks of C, in exec_state_helpers.c.
    fn lupos_exec_state_create_cache() -> *mut kmem_cache;
    fn lupos_exec_state_alloc(cache: *mut kmem_cache) -> *mut task_exec_state;
    fn lupos_exec_state_get_ns(ns: *mut user_namespace) -> *mut user_namespace;
    fn lupos_exec_state_put_ns(ns: *mut user_namespace);
    fn lupos_exec_state_put(count: *mut refcount_t) -> bool;
    fn lupos_exec_state_current() -> *mut task_struct;
    fn lupos_exec_state_of(tsk: *const task_struct) -> *mut task_exec_state;
    fn lupos_exec_state_assert_locked(tsk: *mut task_struct);
    fn lupos_exec_state_rcu_lock();
    fn lupos_exec_state_rcu_unlock();
    fn lupos_exec_state_rcu_deref(tsk: *mut task_struct) -> *mut task_exec_state;
}

struct Cache(UnsafeCell<*mut kmem_cache>);

// SAFETY: Written once, before there is a second task.
unsafe impl Sync for Cache {}

static TASK_EXEC_STATE_CACHEP: Cache = Cache(UnsafeCell::new(null_mut()));

/// # Safety
/// Only called by RCU, for the head in a `task_exec_state` without references.
unsafe extern "C" fn free_task_exec_state(rcu: *mut callback_head) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let exec_state: *mut task_exec_state = rcu
            .wrapping_byte_sub(offset_of!(task_exec_state, rcu))
            .cast();

        lupos_exec_state_put_ns((*exec_state).user_ns);
        kmem_cache_free(*TASK_EXEC_STATE_CACHEP.0.get(), exec_state.cast());
    }
}

/// Drop a reference.
///
/// # Safety
/// The caller has a reference to `exec_state`, or it is NULL.
#[no_mangle]
pub unsafe extern "C" fn put_task_exec_state(exec_state: *mut task_exec_state) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if !exec_state.is_null() && lupos_exec_state_put(&raw mut (*exec_state).count) {
            call_rcu(&raw mut (*exec_state).rcu, Some(free_task_exec_state));
        }
    }
}

/// Allocate a state that is not dumpable. Returns NULL without memory.
///
/// # Safety
/// `user_ns` is valid. The caller can sleep.
#[no_mangle]
pub unsafe extern "C" fn alloc_task_exec_state(
    user_ns: *mut user_namespace,
) -> *mut task_exec_state {
    // SAFETY: Guaranteed by the caller; the new state is not shared yet.
    unsafe {
        let exec_state = lupos_exec_state_alloc(*TASK_EXEC_STATE_CACHEP.0.get());
        if exec_state.is_null() {
            return null_mut();
        }
        (*exec_state).count.refs.counter = 1;
        (*exec_state).dumpable = TASK_DUMPABLE_OFF;
        (*exec_state).user_ns = lupos_exec_state_get_ns(user_ns);
        exec_state
    }
}

/// The state of a task, with its lock or in an RCU section.
///
/// # Safety
/// `tsk` is valid, and the caller holds one of the locks.
#[no_mangle]
pub unsafe extern "C" fn task_exec_state_rcu(tsk: *const task_struct) -> *mut task_exec_state {
    // SAFETY: Guaranteed by the caller.
    let exec_state = unsafe { lupos_exec_state_of(tsk) };
    crate::warn::warn_on_once!(exec_state.is_null());
    exec_state
}

/// Give the task another state. Returns the old one.
///
/// # Safety
/// `tsk` is valid, and the caller holds its lock and `exec_update_lock`.
#[no_mangle]
pub unsafe extern "C" fn task_exec_state_replace(
    tsk: *mut task_struct,
    exec_state: *mut task_exec_state,
) -> *mut task_exec_state {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        // Updates must hold both locks so callers needing a consistent
        // snapshot of mm + dumpability are covered.
        lupos_exec_state_assert_locked(tsk);

        let slot = slot(tsk);
        let old = slot.load(Ordering::Relaxed);
        slot.store(exec_state, Ordering::Release);
        old
    }
}

/// `tsk->exec_state`.
///
/// # Safety
/// `tsk` is valid for `'a`.
unsafe fn slot<'a>(tsk: *mut task_struct) -> &'a AtomicPtr<task_exec_state> {
    // SAFETY: Guaranteed by the caller.
    unsafe { AtomicPtr::from_ptr((&raw mut (*tsk).exec_state).cast()) }
}

/// The non-CLONE_VM clone path: allocate a fresh exec_state and
/// inherit the parent's dumpable mode and user_ns reference.  CLONE_VM
/// siblings refcount-share via copy_exec_state() in fork.c; only this
/// path and execve() ever allocate.
///
/// # Safety
/// `tsk` is a new task that is not visible yet.
#[no_mangle]
pub unsafe extern "C" fn task_exec_state_copy(tsk: *mut task_struct) -> c_int {
    // SAFETY: Guaranteed by the caller; the state of the current task cannot go away.
    unsafe {
        let src = slot(lupos_exec_state_current()).load(Ordering::Relaxed);
        let Some(dst) = NonNull::new(alloc_task_exec_state((*src).user_ns)) else {
            return -ENOMEM;
        };
        let dst = dst.as_ptr();
        (*dst).dumpable = (&raw const (*src).dumpable).read_volatile();
        slot(tsk).store(dst, Ordering::Release);
    }
    0
}

/// Store TASK_DUMPABLE_* on current->exec_state.  All callers
/// (commit_creds, begin_new_exec, prctl(PR_SET_DUMPABLE)) act on the
/// running task, which guarantees ->exec_state is allocated and cannot
/// be replaced under us.
#[no_mangle]
pub extern "C" fn task_exec_state_set_dumpable(mut value: u32) {
    if crate::warn::warn_on_once!(value > TASK_DUMPABLE_ROOT) {
        value = TASK_DUMPABLE_OFF;
    }

    // SAFETY: As described above.
    unsafe {
        let exec_state = slot(lupos_exec_state_current()).load(Ordering::Relaxed);
        // mm-less tasks share init_task's exec_state; never mutate it
        if crate::warn::warn_on_once!(exec_state == &raw mut init_task_exec_state) {
            return;
        }
        (&raw mut (*exec_state).dumpable).write_volatile(value);
    }
}

/// The TASK_DUMPABLE_* of a task.
///
/// # Safety
/// `task` is valid.
#[no_mangle]
pub unsafe extern "C" fn task_exec_state_get_dumpable(task: *mut task_struct) -> u32 {
    // SAFETY: Guaranteed by the caller; RCU keeps the state.
    unsafe {
        lupos_exec_state_rcu_lock();
        let dumpable = (&raw const (*lupos_exec_state_rcu_deref(task)).dumpable).read_volatile();
        lupos_exec_state_rcu_unlock();
        dumpable
    }
}

/// Create the cache of the states.
///
/// # Safety
/// Only called once, at boot, before a state is allocated.
#[no_mangle]
#[link_section = ".init.text"]
pub unsafe extern "C" fn exec_state_init() {
    // SAFETY: Guaranteed by the caller.
    unsafe { *TASK_EXEC_STATE_CACHEP.0.get() = lupos_exec_state_create_cache() };
}
