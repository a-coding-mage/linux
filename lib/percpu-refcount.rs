// SPDX-License-Identifier: GPL-2.0-only

use core::ffi::{c_int, c_uint, c_ulong, c_void};
use core::mem::offset_of;
use core::sync::atomic::{AtomicI64, AtomicUsize, Ordering::Relaxed, Ordering::Release};

use crate::percpu::{per_cpu_ptr, possible_cpus};
use crate::warn::warn_on_once;

type Gfp = c_uint;
/// `percpu_ref_func_t *`.
type Func = Option<unsafe extern "C" fn(*mut Ref)>;

const ENOMEM: c_int = 12;

/// `__PERCPU_REF_ATOMIC`: operating in atomic mode.
const ATOMIC: usize = 1 << 0;
/// `__PERCPU_REF_DEAD`: (being) killed.
const DEAD: usize = 1 << 1;
/// `__PERCPU_REF_FLAG_BITS`.
const FLAG_BITS: u32 = 2;

/// `PERCPU_REF_INIT_ATOMIC`.
const INIT_ATOMIC: c_uint = 1 << 0;
/// `PERCPU_REF_INIT_DEAD`.
const INIT_DEAD: c_uint = 1 << 1;
/// `PERCPU_REF_ALLOW_REINIT`.
const ALLOW_REINIT: c_uint = 1 << 2;

/// `force_atomic` and `allow_reinit` in the bit field of `struct percpu_ref_data`.
const DATA_FORCE_ATOMIC: u8 = 1 << 0;
const DATA_ALLOW_REINIT: u8 = 1 << 1;

// Initial CPU counts: percpu refcounts start with a bias, so that the atomic count
// can't hit 0 before all per-CPU counts have been added to it.
const BIAS: usize = 1 << (usize::BITS - 1);

/// `struct percpu_ref`.
#[repr(C)]
pub struct Ref {
    /// The address of the per-CPU counts with `ATOMIC` and `DEAD`.
    percpu_count_ptr: AtomicUsize,
    data: *mut Data,
}

/// `struct percpu_ref_data`.
#[repr(C)]
struct Data {
    count: AtomicI64,
    release: Func,
    confirm_switch: Func,
    flags: u8,
    /// `struct rcu_head`.
    rcu: [usize; 2],
    ref_: *mut Ref,
}

extern "C" {
    fn free_percpu(p: *mut c_void);
    fn kfree(p: *const c_void);

    // The allocator, the lock, the wait queue, RCU and the messages, in
    // percpu_refcount_helpers.c.
    fn lupos_percpu_ref_alloc_count(gfp: Gfp) -> *mut usize;
    fn lupos_percpu_ref_alloc_data(gfp: Gfp) -> *mut c_void;
    fn lupos_percpu_ref_lock() -> c_ulong;
    fn lupos_percpu_ref_unlock(flags: c_ulong);
    fn lupos_percpu_ref_wait_locked(data: *mut c_void);
    fn lupos_percpu_ref_wait(ref_: *mut Ref);
    fn lupos_percpu_ref_wake();
    fn lupos_percpu_ref_call_rcu(data: *mut c_void, func: unsafe extern "C" fn(*mut c_void));
    fn lupos_percpu_ref_get(ref_: *mut Ref);
    fn lupos_percpu_ref_put(ref_: *mut Ref);
    fn lupos_percpu_ref_debug(data: *mut c_void, count: c_ulong);
    fn lupos_percpu_ref_underflow(data: *mut c_void);
    fn lupos_percpu_ref_warn_killed(ref_: *mut Ref);
}

impl Ref {
    /// The per-CPU counts; only valid if they are not null.
    fn counts(&self) -> *mut usize {
        (self.percpu_count_ptr.load(Relaxed) & !(ATOMIC | DEAD)) as *mut usize
    }

    /// Whether one of these flags is set.
    fn is(&self, flags: usize) -> bool {
        self.percpu_count_ptr.load(Relaxed) & flags != 0
    }

    /// Set flags. The writers are serialized by the lock, so this needs no locked
    /// instruction.
    fn set(&self, flags: usize) {
        let ptr = self.percpu_count_ptr.load(Relaxed);
        self.percpu_count_ptr.store(ptr | flags, Relaxed);
    }
}

/// Initialize a percpu refcount.
///
/// Initializes `ref_`. `ref_` starts out in percpu mode with a refcount of 1 unless
/// `flags` contains PERCPU_REF_INIT_ATOMIC or PERCPU_REF_INIT_DEAD. These flags
/// change the start state to atomic with the latter setting the initial refcount
/// to 0. See the definitions of PERCPU_REF_INIT_* flags for flag behaviors.
///
/// Note that `release` must not sleep - it may potentially be called from RCU
/// callback context by percpu_ref_kill().
///
/// # Safety
/// `ref_` is valid for writes and `release` can be called.
#[no_mangle]
pub unsafe extern "C" fn percpu_ref_init(
    ref_: *mut Ref,
    release: Func,
    flags: c_uint,
    gfp: Gfp,
) -> c_int {
    // SAFETY: Guaranteed by the caller. The new data is only used here, and all
    // zeroes are valid.
    unsafe {
        let counts = lupos_percpu_ref_alloc_count(gfp);
        let mut ptr = counts as usize;
        (&raw mut (*ref_).percpu_count_ptr).write(AtomicUsize::new(ptr));
        if counts.is_null() {
            return -ENOMEM;
        }

        let data = lupos_percpu_ref_alloc_data(gfp).cast::<Data>();
        if data.is_null() {
            free_percpu(counts.cast());
            (&raw mut (*ref_).percpu_count_ptr).write(AtomicUsize::new(0));
            return -ENOMEM;
        }

        let mut start_count = 0;
        let mut data_flags = 0;
        if flags & INIT_ATOMIC != 0 {
            data_flags |= DATA_FORCE_ATOMIC;
        }
        if flags & ALLOW_REINIT != 0 {
            data_flags |= DATA_ALLOW_REINIT;
        }

        if flags & (INIT_ATOMIC | INIT_DEAD) != 0 {
            ptr |= ATOMIC;
            data_flags |= DATA_ALLOW_REINIT;
        } else {
            start_count += BIAS;
        }

        if flags & INIT_DEAD != 0 {
            ptr |= DEAD;
        } else {
            start_count += 1;
        }

        (*data).flags = data_flags;
        (*data).count = AtomicI64::new(start_count as i64);
        (*data).release = release;
        (*data).confirm_switch = None;
        (*data).ref_ = ref_;
        (*ref_).percpu_count_ptr.store(ptr, Relaxed);
        (*ref_).data = data;
    }
    0
}

/// Free the per-CPU counts.
///
/// # Safety
/// `ref_` is initialized and nobody uses its per-CPU counts.
unsafe fn free_counts(ref_: *mut Ref) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let counts = (*ref_).counts();

        if !counts.is_null() {
            let data = (*ref_).data;
            // non-NULL confirm_switch indicates switching in progress
            warn_on_once!(!data.is_null() && (*data).confirm_switch.is_some());
            free_percpu(counts.cast());
            (*ref_).percpu_count_ptr.store(ATOMIC | DEAD, Relaxed);
        }
    }
}

/// Undo percpu_ref_init().
///
/// This function exits `ref_`. The caller is responsible for ensuring that `ref_` is
/// no longer in active use. The usual places to invoke this function from are the
/// `release` callback or in init failure path where percpu_ref_init() succeeded but
/// other parts of the initialization of the embedding object failed.
///
/// # Safety
/// `ref_` is initialized, or zeroed, and not in use.
#[no_mangle]
pub unsafe extern "C" fn percpu_ref_exit(ref_: *mut Ref) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let data = (*ref_).data;

        free_counts(ref_);
        if data.is_null() {
            return;
        }

        let flags = lupos_percpu_ref_lock();
        (*ref_).set(((*data).count.load(Relaxed) as usize) << FLAG_BITS);
        (*ref_).data = core::ptr::null_mut();
        lupos_percpu_ref_unlock(flags);

        kfree(data.cast());
    }
}

/// The RCU callback when all CPUs have seen `ATOMIC`.
///
/// # Safety
/// `rcu` is in the data of a counter whose switch has begun.
unsafe extern "C" fn switch_to_atomic_rcu(rcu: *mut c_void) {
    // SAFETY: Guaranteed by the caller. The switch holds a reference.
    unsafe {
        let data = rcu.wrapping_byte_sub(offset_of!(Data, rcu)).cast::<Data>();
        let ref_ = (*data).ref_;
        let counts = (*ref_).counts();
        let count = possible_cpus().fold(0usize, |sum, cpu| {
            sum.wrapping_add(per_cpu_ptr(counts, cpu).read_volatile())
        });

        lupos_percpu_ref_debug(data.cast(), count as c_ulong);

        // It's crucial that we sum the percpu counters _before_ adding the sum
        // to &ref->count; since gets could be happening on one cpu while puts
        // happen on another, adding a single cpu's count could cause
        // @ref->count to hit 0 before we've got a consistent value - but the
        // sum of all the counts will be consistent and correct.
        //
        // Subtracting the bias value then has to happen _after_ adding count to
        // &ref->count; we need the bias value to prevent &ref->count from
        // reaching 0 before we add the percpu counts. But doing it at the same
        // time is equivalent and saves us atomic operations:
        (*data)
            .count
            .fetch_add(count.wrapping_sub(BIAS) as i64, Relaxed);

        if (*data).count.load(Relaxed) <= 0 {
            lupos_percpu_ref_underflow(data.cast());
        }

        // @ref is viewed as dead on all CPUs, send out switch confirmation
        if let Some(confirm_switch) = (*data).confirm_switch {
            confirm_switch(ref_);
        }
        (&raw mut (*data).confirm_switch).write_volatile(None);
        lupos_percpu_ref_wake();

        if (*data).flags & DATA_ALLOW_REINIT == 0 {
            free_counts(ref_);
        }

        // drop ref from switch_to_atomic()
        lupos_percpu_ref_put(ref_);
    }
}

unsafe extern "C" fn noop_confirm_switch(_ref: *mut Ref) {}

/// # Safety
/// The caller holds the lock and no switch is in progress.
unsafe fn switch_to_atomic(ref_: *mut Ref, confirm_switch: Func) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if (*ref_).is(ATOMIC) {
            if let Some(confirm_switch) = confirm_switch {
                confirm_switch(ref_);
            }
            return;
        }

        // switching from percpu to atomic
        (*ref_).set(ATOMIC);

        // Non-NULL ->confirm_switch is used to indicate that switching is
        // in progress.  Use noop one if unspecified.
        let data = (*ref_).data;
        (*data).confirm_switch = confirm_switch.or(Some(noop_confirm_switch));

        lupos_percpu_ref_get(ref_); // put after confirmation
        lupos_percpu_ref_call_rcu(data.cast(), switch_to_atomic_rcu);
    }
}

/// # Safety
/// The caller holds the lock and no switch is in progress.
unsafe fn switch_to_percpu(ref_: *mut Ref) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let counts = (*ref_).counts();

        assert!(!counts.is_null());

        if !(*ref_).is(ATOMIC) {
            return;
        }

        let data = (*ref_).data;
        if warn_on_once!((*data).flags & DATA_ALLOW_REINIT == 0) {
            return;
        }

        (*data).count.fetch_add(BIAS as i64, Relaxed);

        // Restore per-cpu operation.  The release store is paired
        // with READ_ONCE() in __ref_is_percpu() and guarantees that the
        // zeroing is visible to all percpu accesses which can see the
        // following __PERCPU_REF_ATOMIC clearing.
        for cpu in possible_cpus() {
            per_cpu_ptr(counts, cpu).write_volatile(0);
        }
        let ptr = (*ref_).percpu_count_ptr.load(Relaxed);
        (*ref_).percpu_count_ptr.store(ptr & !ATOMIC, Release);
    }
}

/// # Safety
/// The caller holds the lock.
unsafe fn switch_mode(ref_: *mut Ref, confirm_switch: Func) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let data = (*ref_).data;

        // If the previous ATOMIC switching hasn't finished yet, wait for
        // its completion.  If the caller ensures that ATOMIC switching
        // isn't in progress, this function can be called from any context.
        lupos_percpu_ref_wait_locked(data.cast());

        if (*data).flags & DATA_FORCE_ATOMIC != 0 || (*ref_).is(DEAD) {
            switch_to_atomic(ref_, confirm_switch);
        } else {
            switch_to_percpu(ref_);
        }
    }
}

/// Switch a percpu_ref to atomic mode.
///
/// There's no reason to use this function for the usual reference counting. Use
/// percpu_ref_kill[_and_confirm]().
///
/// Schedule switching of `ref_` to atomic mode. All its percpu counts will be
/// collected to the main atomic counter. On completion, when all CPUs are guaranteed
/// to be in atomic mode, `confirm_switch`, which may not block, is invoked. This
/// function may be invoked concurrently with all the get/put operations and can
/// safely be mixed with kill and reinit operations. Note that `ref_` will stay in
/// atomic mode across kill/reinit cycles until percpu_ref_switch_to_percpu() is
/// called.
///
/// This function may block if `ref_` is in the process of switching to atomic mode.
/// If the caller ensures that `ref_` is not in the process of switching to atomic
/// mode, this function can be called from any context.
///
/// # Safety
/// `ref_` is initialized.
#[no_mangle]
pub unsafe extern "C" fn percpu_ref_switch_to_atomic(ref_: *mut Ref, confirm_switch: Func) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let flags = lupos_percpu_ref_lock();
        (*(*ref_).data).flags |= DATA_FORCE_ATOMIC;
        switch_mode(ref_, confirm_switch);
        lupos_percpu_ref_unlock(flags);
    }
}

/// Switch a percpu_ref to atomic mode, and wait for the switch to complete. Caller
/// must ensure that no other thread will switch back to percpu mode.
///
/// # Safety
/// `ref_` is initialized, and the caller may sleep.
#[no_mangle]
pub unsafe extern "C" fn percpu_ref_switch_to_atomic_sync(ref_: *mut Ref) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        percpu_ref_switch_to_atomic(ref_, None);
        lupos_percpu_ref_wait(ref_);
    }
}

/// Switch a percpu_ref to percpu mode.
///
/// There's no reason to use this function for the usual reference counting. To
/// re-use an expired ref, use percpu_ref_reinit().
///
/// Switch `ref_` to percpu mode. This function may be invoked concurrently with all
/// the get/put operations and can safely be mixed with kill and reinit operations.
/// This function reverses the sticky atomic state set by PERCPU_REF_INIT_ATOMIC or
/// percpu_ref_switch_to_atomic(). If `ref_` is dying or dead, the actual switching
/// takes place on the following percpu_ref_reinit().
///
/// This function may block if `ref_` is in the process of switching to atomic mode.
///
/// # Safety
/// `ref_` is initialized.
#[no_mangle]
pub unsafe extern "C" fn percpu_ref_switch_to_percpu(ref_: *mut Ref) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let flags = lupos_percpu_ref_lock();
        (*(*ref_).data).flags &= !DATA_FORCE_ATOMIC;
        switch_mode(ref_, None);
        lupos_percpu_ref_unlock(flags);
    }
}

/// Drop the initial ref and schedule confirmation.
///
/// Equivalent to percpu_ref_kill() but also schedules kill confirmation if
/// `confirm_kill` is not NULL. `confirm_kill`, which may not block, will be called
/// after `ref_` is seen as dead from all CPUs at which point all further invocations
/// of percpu_ref_tryget_live() will fail.
///
/// This function normally doesn't block and can be called from any context but it
/// may block if `confirm_kill` is specified and `ref_` is in the process of
/// switching to atomic mode by percpu_ref_switch_to_atomic().
///
/// There are no implied RCU grace periods between kill and release.
///
/// # Safety
/// `ref_` is initialized.
#[no_mangle]
pub unsafe extern "C" fn percpu_ref_kill_and_confirm(ref_: *mut Ref, confirm_kill: Func) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let flags = lupos_percpu_ref_lock();

        if (*ref_).is(DEAD) {
            lupos_percpu_ref_warn_killed(ref_);
        }

        (*ref_).set(DEAD);
        switch_mode(ref_, confirm_kill);
        lupos_percpu_ref_put(ref_);

        lupos_percpu_ref_unlock(flags);
    }
}

/// Test whether a percpu refcount reached zero.
///
/// This function is safe to call as long as `ref_` is between init and exit.
///
/// # Safety
/// `ref_` is initialized.
#[no_mangle]
pub unsafe extern "C" fn percpu_ref_is_zero(ref_: *mut Ref) -> bool {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if !(*ref_).is(ATOMIC | DEAD) {
            return false;
        }

        // protect us from being destroyed
        let flags = lupos_percpu_ref_lock();
        let data = (*ref_).data;
        let count = if !data.is_null() {
            (*data).count.load(Relaxed) as usize
        } else {
            (*ref_).percpu_count_ptr.load(Relaxed) >> FLAG_BITS
        };
        lupos_percpu_ref_unlock(flags);

        count == 0
    }
}

/// Re-initialize a percpu refcount.
///
/// Re-initialize `ref_` so that it's in the same state as when it finished
/// percpu_ref_init() ignoring PERCPU_REF_INIT_DEAD. `ref_` must have been
/// initialized successfully and reached 0 but not exited.
///
/// Note that percpu_ref_tryget[_live]() are safe to perform on `ref_` while this
/// function is in progress.
///
/// # Safety
/// `ref_` is initialized.
#[no_mangle]
pub unsafe extern "C" fn percpu_ref_reinit(ref_: *mut Ref) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        warn_on_once!(!percpu_ref_is_zero(ref_));

        percpu_ref_resurrect(ref_);
    }
}

/// Modify a percpu refcount from dead to live.
///
/// Modify `ref_` so that it's in the same state as before percpu_ref_kill() was
/// called. `ref_` must be dead but must not yet have exited.
///
/// If `ref_->release()` frees `ref_` then the caller is responsible for guaranteeing
/// that `ref_->release()` does not get called while this function is in progress.
///
/// Note that percpu_ref_tryget[_live]() are safe to perform on `ref_` while this
/// function is in progress.
///
/// # Safety
/// `ref_` is initialized.
#[no_mangle]
pub unsafe extern "C" fn percpu_ref_resurrect(ref_: *mut Ref) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let flags = lupos_percpu_ref_lock();

        warn_on_once!(!(*ref_).is(DEAD));
        warn_on_once!(!(*ref_).is(ATOMIC | DEAD));

        let ptr = (*ref_).percpu_count_ptr.load(Relaxed);
        (*ref_).percpu_count_ptr.store(ptr & !DEAD, Relaxed);
        lupos_percpu_ref_get(ref_);
        switch_mode(ref_, None);

        lupos_percpu_ref_unlock(flags);
    }
}
