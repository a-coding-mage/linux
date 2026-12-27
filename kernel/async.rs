// SPDX-License-Identifier: GPL-2.0-only
/*
 * async.c: Asynchronous function calls for boot performance
 *
 * (C) Copyright 2009 Intel Corporation
 * Author: Arjan van de Ven <arjan@linux.intel.com>
 */

/*

Goals and Theory of Operation

The primary goal of this feature is to reduce the kernel boot time,
by doing various independent hardware delays and discovery operations
decoupled and not strictly serialized.

More specifically, the asynchronous function call concept allows
certain operations (primarily during system boot) to happen
asynchronously, out of order, while these operations still
have their externally visible parts happen sequentially and in-order.
(not unlike how out-of-order CPUs retire their instructions in order)

Key to the asynchronous function call implementation is the concept of
a "sequence cookie" (which, although it has an abstracted type, can be
thought of as a monotonically incrementing number).

The async core will assign each scheduled event such a sequence cookie and
pass this to the called functions.

The asynchronously called function should before doing a globally visible
operation, such as registering device numbers, call the
async_synchronize_cookie() function and pass in its own cookie. The
async_synchronize_cookie() function will make sure that all asynchronous
operations that were scheduled prior to the operation corresponding with the
cookie have completed.

Subsystem/driver initialization code that scheduled asynchronous probe
functions, but which shares global resources with other drivers/subsystems
that do not use the asynchronous call feature, need to do a full
synchronization with the async_synchronize_full() function, before returning
from their init function. This is to maintain strict ordering between the
asynchronous and synchronous parts of the kernel.

*/

use core::ffi::{c_int, c_uint, c_void};
use core::mem::{offset_of, size_of};
use core::ptr::null_mut;
use core::sync::atomic::AtomicI32;
use core::sync::atomic::Ordering::Relaxed;

use crate::layout::{device, work_struct, workqueue_struct, GFP_ATOMIC, GFP_KERNEL};
use crate::list::{list_add_tail, list_del_init, list_empty, ListHead};

/// `async_cookie_t`.
type Cookie = u64;
/// `async_func_t`.
type Function = unsafe extern "C" fn(data: *mut c_void, cookie: Cookie);
type WorkFunction = unsafe extern "C" fn(work: *mut work_struct);

const MAX_WORK: c_int = 32768;
/// infinity cookie
const COOKIE_MAX: Cookie = Cookie::MAX;

/// `struct async_domain`.
#[repr(C)]
pub struct Domain {
    pending: ListHead,
    /// Bit 0: async_synchronize_full() waits for this domain too.
    registered: c_uint,
}

/// `struct async_entry`.
#[repr(C)]
struct Entry {
    domain_list: ListHead,
    global_list: ListHead,
    work: work_struct,
    cookie: Cookie,
    func: Function,
    data: *mut c_void,
}

// A work has empty structures without lockdep.
#[allow(improper_ctypes)]
extern "C" {
    fn kfree(p: *const c_void);
    fn queue_work_node(node: c_int, wq: *mut workqueue_struct, work: *mut work_struct) -> bool;

    // The allocator, the lock, the wait queue, the workqueue and the messages, in
    // async_helpers.c.
    fn lupos_async_zalloc(size: usize, gfp: c_uint) -> *mut c_void;
    fn lupos_async_lock() -> usize;
    fn lupos_async_unlock(flags: usize);
    fn lupos_async_init_work(work: *mut work_struct, func: WorkFunction);
    fn lupos_async_wake();
    fn lupos_async_wait(cookie: Cookie, domain: *mut Domain);
    fn lupos_async_node(dev: *mut device) -> c_int;
    fn lupos_async_worker_function() -> Option<WorkFunction>;
    fn lupos_async_alloc_workqueue() -> *mut workqueue_struct;
    fn lupos_async_debug_call(cookie: Cookie, func: Function) -> i64;
    fn lupos_async_debug_return(cookie: Cookie, func: Function, start: i64);
}

// The lock protects these three.
static mut NEXT_COOKIE: Cookie = 1;
/// pending from all registered doms
static mut GLOBAL_PENDING: ListHead = ListHead {
    next: &raw mut GLOBAL_PENDING,
    prev: &raw mut GLOBAL_PENDING,
};
static mut DEFAULT_DOMAIN: Domain = Domain {
    pending: ListHead {
        next: (&raw mut DEFAULT_DOMAIN).cast(),
        prev: (&raw mut DEFAULT_DOMAIN).cast(),
    },
    registered: 1,
};

/// Only written by `async_init()`.
static mut WORKQUEUE: *mut workqueue_struct = null_mut();

static ENTRY_COUNT: AtomicI32 = AtomicI32::new(0);

/// `lowest_in_progress()`, for the loop in async_helpers.c.
///
/// # Safety
/// `domain` is null or valid.
#[no_mangle]
pub(crate) unsafe extern "C" fn lupos_async_lowest(domain: *mut Domain) -> Cookie {
    let mut ret = COOKIE_MAX;

    // SAFETY: Guaranteed by the caller. The lock keeps the entries on the lists.
    unsafe {
        let flags = lupos_async_lock();

        let (list, offset) = if domain.is_null() {
            (&raw mut GLOBAL_PENDING, offset_of!(Entry, global_list))
        } else {
            (&raw mut (*domain).pending, offset_of!(Entry, domain_list))
        };
        if !list_empty(list) {
            let first = (*list).next.wrapping_byte_sub(offset).cast::<Entry>();
            ret = (*first).cookie;
        }

        lupos_async_unlock(flags);
    }
    ret
}

/// `async_run_entry_fn()`: pick the first pending entry and run it
unsafe extern "C" fn run_entry(work: *mut work_struct) {
    let entry = work
        .wrapping_byte_sub(offset_of!(Entry, work))
        .cast::<Entry>();

    // SAFETY: The work belongs to an entry, which only this function frees.
    unsafe {
        // 1) run (and print duration)
        let start = lupos_async_debug_call((*entry).cookie, (*entry).func);

        ((*entry).func)((*entry).data, (*entry).cookie);

        lupos_async_debug_return((*entry).cookie, (*entry).func, start);

        // 2) remove self from the pending queues
        let flags = lupos_async_lock();
        list_del_init(&raw mut (*entry).domain_list);
        list_del_init(&raw mut (*entry).global_list);

        // 3) free the entry
        kfree(entry.cast());
        ENTRY_COUNT.fetch_sub(1, Relaxed);

        lupos_async_unlock(flags);

        // 4) wake up any waiters
        lupos_async_wake();
    }
}

/// The next cookie.
///
/// # Safety
/// The caller holds the lock.
unsafe fn new_cookie() -> Cookie {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let cookie = NEXT_COOKIE;
        NEXT_COOKIE = cookie.wrapping_add(1);
        cookie
    }
}

/// `__async_schedule_node_domain()`.
///
/// # Safety
/// `entry` is new, `domain` is valid and `func` takes `data`.
unsafe fn schedule_entry(
    func: Function,
    data: *mut c_void,
    node: c_int,
    domain: *mut Domain,
    entry: *mut Entry,
) -> Cookie {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        for list in [&raw mut (*entry).domain_list, &raw mut (*entry).global_list] {
            (*list).next = list;
            (*list).prev = list;
        }
        lupos_async_init_work(&raw mut (*entry).work, run_entry);
        (*entry).func = func;
        (*entry).data = data;

        let flags = lupos_async_lock();

        // allocate cookie and queue
        let cookie = new_cookie();
        (*entry).cookie = cookie;

        list_add_tail(&raw mut (*entry).domain_list, &raw mut (*domain).pending);
        if (*domain).registered & 1 != 0 {
            list_add_tail(&raw mut (*entry).global_list, &raw mut GLOBAL_PENDING);
        }

        ENTRY_COUNT.fetch_add(1, Relaxed);
        lupos_async_unlock(flags);

        // schedule for execution
        queue_work_node(node, WORKQUEUE, &raw mut (*entry).work);

        cookie
    }
}

/// A new entry, or null if we're out of memory or if there's too much work pending already.
fn new_entry(gfp: c_uint) -> *mut Entry {
    // SAFETY: These functions have no requirements.
    unsafe {
        let entry = lupos_async_zalloc(size_of::<Entry>(), gfp).cast::<Entry>();

        if !entry.is_null() && ENTRY_COUNT.load(Relaxed) > MAX_WORK {
            kfree(entry.cast());
            return null_mut();
        }
        entry
    }
}

/// NUMA specific version of async_schedule_domain.
///
/// Returns an async_cookie_t that may be used for checkpointing later.
/// `domain` may be used in the async_synchronize_*_domain() functions to
/// wait within a certain synchronization domain rather than globally.
///
/// Note: This function may be called from atomic or non-atomic contexts.
///
/// The node requested will be honored on a best effort basis. If the node
/// has no CPUs associated with it then the work is distributed among all
/// available CPUs.
///
/// # Safety
/// `domain` stays valid until the function has run, and `func` takes `data`.
#[no_mangle]
pub unsafe extern "C" fn async_schedule_node_domain(
    func: Function,
    data: *mut c_void,
    node: c_int,
    domain: *mut Domain,
) -> Cookie {
    // allow irq-off callers
    let entry = new_entry(GFP_ATOMIC);

    // SAFETY: Guaranteed by the caller.
    unsafe {
        // If we're out of memory or if there's too much work
        // pending already, we execute synchronously.
        if entry.is_null() {
            let flags = lupos_async_lock();
            let cookie = new_cookie();
            lupos_async_unlock(flags);

            // low on memory.. run synchronously
            func(data, cookie);
            return cookie;
        }

        schedule_entry(func, data, node, domain, entry)
    }
}

/// NUMA specific version of async_schedule.
///
/// Returns an async_cookie_t that may be used for checkpointing later.
/// Note: This function may be called from atomic or non-atomic contexts.
///
/// The node requested will be honored on a best effort basis. If the node
/// has no CPUs associated with it then the work is distributed among all
/// available CPUs.
///
/// # Safety
/// `func` takes `data`.
#[no_mangle]
pub unsafe extern "C" fn async_schedule_node(
    func: Function,
    data: *mut c_void,
    node: c_int,
) -> Cookie {
    // SAFETY: Guaranteed by the caller.
    unsafe { async_schedule_node_domain(func, data, node, &raw mut DEFAULT_DOMAIN) }
}

/// A simplified variant of async_schedule_dev().
///
/// `dev` is used as both the argument for the function and to provide NUMA
/// context for where to run the function.
///
/// If the asynchronous execution of `func` is scheduled successfully, return
/// true. Otherwise, do nothing and return false, unlike async_schedule_dev()
/// that will run the function synchronously then.
///
/// # Safety
/// `dev` is valid and `func` takes it.
#[no_mangle]
pub unsafe extern "C" fn async_schedule_dev_nocall(func: Function, dev: *mut device) -> bool {
    let entry = new_entry(GFP_KERNEL);

    // Give up if there is no memory or too much work.
    if entry.is_null() {
        return false;
    }

    // SAFETY: Guaranteed by the caller.
    unsafe {
        let node = lupos_async_node(dev);
        schedule_entry(func, dev.cast(), node, &raw mut DEFAULT_DOMAIN, entry);
    }
    true
}

/// Synchronize all asynchronous function calls.
///
/// This function waits until all asynchronous function calls have been done.
#[no_mangle]
pub extern "C" fn async_synchronize_full() {
    // SAFETY: Null is for all registered domains.
    unsafe { async_synchronize_full_domain(null_mut()) };
}

/// Synchronize all asynchronous function within a certain domain.
///
/// This function waits until all asynchronous function calls for the
/// synchronization domain specified by `domain` have been done.
///
/// # Safety
/// `domain` is null or valid.
#[no_mangle]
pub unsafe extern "C" fn async_synchronize_full_domain(domain: *mut Domain) {
    // SAFETY: Guaranteed by the caller.
    unsafe { async_synchronize_cookie_domain(COOKIE_MAX, domain) };
}

/// Synchronize asynchronous function calls within a certain domain with cookie checkpointing.
///
/// This function waits until all asynchronous function calls for the
/// synchronization domain specified by `domain` (null for all registered domains)
/// submitted prior to `cookie` have been done.
///
/// # Safety
/// `domain` is null or valid.
#[no_mangle]
pub unsafe extern "C" fn async_synchronize_cookie_domain(cookie: Cookie, domain: *mut Domain) {
    // SAFETY: Guaranteed by the caller.
    unsafe { lupos_async_wait(cookie, domain) };
}

/// Synchronize asynchronous function calls with cookie checkpointing.
///
/// This function waits until all asynchronous function calls prior to `cookie`
/// have been done.
#[no_mangle]
pub extern "C" fn async_synchronize_cookie(cookie: Cookie) {
    // SAFETY: The domain is always valid.
    unsafe { async_synchronize_cookie_domain(cookie, &raw mut DEFAULT_DOMAIN) };
}

/// Is the current task an async worker task?
#[no_mangle]
pub extern "C" fn current_is_async() -> bool {
    // SAFETY: The function has no requirements.
    let func = unsafe { lupos_async_worker_function() };

    func.is_some_and(|func| func as usize == run_entry as WorkFunction as usize)
}

/// Allocate the workqueue at boot.
#[no_mangle]
#[link_section = ".init.text"]
pub extern "C" fn async_init() {
    // Async can schedule a number of interdependent work items. However,
    // unbound workqueues can handle only upto min_active interdependent
    // work items. The default min_active of 8 isn't sufficient for async
    // and can lead to stalls. Let's use a dedicated workqueue with raised
    // min_active.
    // SAFETY: Called once at boot, before anyone uses the workqueue.
    unsafe { WORKQUEUE = lupos_async_alloc_workqueue() };
}
