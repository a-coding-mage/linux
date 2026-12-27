// SPDX-License-Identifier: GPL-2.0
/*
 *  Kernel internal schedule timeout and sleeping functions
 */
use core::ffi::{c_int, c_long, c_uint};
use core::mem::MaybeUninit;

use crate::layout::{hrtimer, hrtimer_sleeper, task_struct, timer_list};
use crate::warn::warn_on_once;

const EINTR: c_int = 4;
const MAX_SCHEDULE_TIMEOUT: c_long = c_long::MAX;
const NSEC_PER_USEC: usize = 1000;
const CLOCK_MONOTONIC: c_int = 1;
const HRTIMER_MODE_ABS: c_uint = 0;

const TASK_RUNNING: c_uint = 0;
const TASK_INTERRUPTIBLE: c_uint = 1;
const TASK_UNINTERRUPTIBLE: c_uint = 2;
const TASK_KILLABLE: c_uint = 0x100 | TASK_UNINTERRUPTIBLE;
const TASK_IDLE: c_uint = 0x400 | TASK_UNINTERRUPTIBLE;

#[allow(improper_ctypes)]
extern "C" {
    static jiffies: usize;

    fn schedule();
    fn dump_stack();
    fn wake_up_process(task: *mut task_struct) -> c_int;
    fn add_timer(timer: *mut timer_list);
    fn timer_delete_sync(timer: *mut timer_list) -> c_int;
    fn ktime_get() -> i64;
    fn hrtimer_setup_sleeper_on_stack(sleeper: *mut hrtimer_sleeper, clock: c_int, mode: c_uint);
    fn hrtimer_sleeper_start_expires(sleeper: *mut hrtimer_sleeper, mode: c_uint);
    fn hrtimer_cancel(timer: *mut hrtimer) -> c_int;

    // In sleep_timeout_helpers.c.
    fn lupos_sleep_current() -> *mut task_struct;
    fn lupos_sleep_set_state(state: c_uint);
    fn lupos_sleep_signal_pending() -> bool;
    fn lupos_sleep_msecs_to_jiffies(msecs: c_uint) -> usize;
    fn lupos_sleep_jiffies_to_msecs(j: usize) -> c_uint;
    fn lupos_sleep_print_wrong(timeout: c_long);
    fn lupos_sleep_timer_setup(
        timer: *mut timer_list,
        function: unsafe extern "C" fn(*mut timer_list),
    );
    fn lupos_sleep_timer_destroy(timer: *mut timer_list);
    fn lupos_sleep_set_expires(timer: *mut hrtimer, expires: i64, delta: u64);
    fn lupos_sleep_hrtimer_destroy(timer: *mut hrtimer);
}

/// Since schedule_timeout()'s timer is defined on the stack, it must store
/// the target task on the stack as well.
#[repr(C)]
struct ProcessTimer {
    timer: timer_list,
    task: *mut task_struct,
}

/// # Safety
/// `timer` is the first field of a `ProcessTimer`.
unsafe extern "C" fn process_timeout(timer: *mut timer_list) {
    // SAFETY: Guaranteed by the caller; the task waits until its timer is gone.
    unsafe { wake_up_process((*timer.cast::<ProcessTimer>()).task) };
}

fn now() -> usize {
    // SAFETY: The counter is always there; C has it volatile, too.
    unsafe { (&raw const jiffies).read_volatile() }
}

/// Make the current task sleep until `timeout` jiffies have elapsed.
///
/// The function behavior depends on the current task state
/// (see also set_current_state() description):
///
/// - `TASK_RUNNING`: the scheduler is called, but the task does not sleep
///   at all. That happens because sched_submit_work() does nothing for
///   tasks in `TASK_RUNNING` state.
/// - `TASK_UNINTERRUPTIBLE`: at least `timeout` jiffies are guaranteed to
///   pass before the routine returns unless the current task is explicitly
///   woken up, (e.g. by wake_up_process()).
/// - `TASK_INTERRUPTIBLE`: the routine may return early if a signal is
///   delivered to the current task or the current task is explicitly woken
///   up.
///
/// The current task state is guaranteed to be `TASK_RUNNING` when this
/// routine returns.
///
/// Specifying a `timeout` value of `MAX_SCHEDULE_TIMEOUT` will schedule
/// the CPU away without a bound on the timeout. In this case the return
/// value will be `MAX_SCHEDULE_TIMEOUT`.
///
/// Returns 0 when the timer has expired otherwise the remaining time in
/// jiffies will be returned. In all cases the return value is guaranteed
/// to be non-negative.
///
/// # Safety
/// The caller can sleep.
#[no_mangle]
#[link_section = ".sched.text"]
pub unsafe extern "C" fn schedule_timeout(timeout: c_long) -> c_long {
    // SAFETY: Guaranteed by the caller; the timer is gone before its memory is.
    unsafe {
        if timeout == MAX_SCHEDULE_TIMEOUT {
            // These two special cases are useful to be comfortable
            // in the caller. Nothing more. We could take
            // MAX_SCHEDULE_TIMEOUT from one of the negative value
            // but I' d like to return a valid offset (>=0) to allow
            // the caller to do everything it want with the retval.
            schedule();
            return timeout;
        }
        if timeout < 0 {
            // Another bit of PARANOID. Note that the retval will be
            // 0 since no piece of kernel is supposed to do a check
            // for a negative retval of schedule_timeout() (since it
            // should never happens anyway). You just have the printk()
            // that will tell you if something is gone wrong and where.
            lupos_sleep_print_wrong(timeout);
            dump_stack();
            lupos_sleep_set_state(TASK_RUNNING);
            return 0;
        }

        let expire = (timeout as usize).wrapping_add(now());

        let mut on_stack = MaybeUninit::<ProcessTimer>::uninit();
        let process = on_stack.as_mut_ptr();
        let timer = &raw mut (*process).timer;
        (&raw mut (*process).task).write(lupos_sleep_current());
        lupos_sleep_timer_setup(timer, process_timeout);
        (*timer).expires = expire;
        add_timer(timer);
        schedule();
        timer_delete_sync(timer);

        // Remove the timer from the object tracker
        lupos_sleep_timer_destroy(timer);

        (expire.wrapping_sub(now()) as c_long).max(0)
    }
}

/// Define functions that set the state and then sleep.
///
/// We can use __set_current_state() here because schedule_timeout() calls
/// schedule() unconditionally.
macro_rules! schedule_timeout_state {
    ($($(#[$attr:meta])* $name:ident($state:expr);)+) => {$(
        $(#[$attr])*
        ///
        /// # Safety
        /// The caller can sleep.
        #[no_mangle]
        #[link_section = ".sched.text"]
        pub unsafe extern "C" fn $name(timeout: c_long) -> c_long {
            // SAFETY: Guaranteed by the caller.
            unsafe {
                lupos_sleep_set_state($state);
                schedule_timeout(timeout)
            }
        }
    )+};
}

schedule_timeout_state! {
    /// Sleep until the timeout, a signal or a wakeup, see `schedule_timeout()`.
    schedule_timeout_interruptible(TASK_INTERRUPTIBLE);
    /// Sleep until the timeout, a fatal signal or a wakeup, see `schedule_timeout()`.
    schedule_timeout_killable(TASK_KILLABLE);
    /// Sleep until the timeout or a wakeup, see `schedule_timeout()`.
    schedule_timeout_uninterruptible(TASK_UNINTERRUPTIBLE);
    /// Like `schedule_timeout_uninterruptible()`, except this task will not contribute
    /// to load average.
    schedule_timeout_idle(TASK_IDLE);
}

/// Sleep until `expires`, or up to `delta` ns later, on the given clock.
/// Without `expires` the sleep has no end.
///
/// Returns 0 when the timer has expired. If the task was woken before the timer
/// expired by a signal or by an explicit wakeup, it returns -EINTR.
///
/// # Safety
/// `expires` is NULL or valid, and the caller can sleep.
#[no_mangle]
#[link_section = ".sched.text"]
pub unsafe extern "C" fn schedule_hrtimeout_range_clock(
    expires: *mut i64,
    delta: u64,
    mode: c_uint,
    clock_id: c_int,
) -> c_int {
    // SAFETY: Guaranteed by the caller; the timer is gone before its memory is.
    unsafe {
        // Optimize when a zero timeout value is given. It does not
        // matter whether this is an absolute or a relative time.
        if !expires.is_null() && *expires == 0 {
            lupos_sleep_set_state(TASK_RUNNING);
            return 0;
        }

        // A NULL parameter means "infinite"
        if expires.is_null() {
            schedule();
            return -EINTR;
        }

        let mut on_stack = MaybeUninit::<hrtimer_sleeper>::uninit();
        let sleeper = on_stack.as_mut_ptr();
        let timer = &raw mut (*sleeper).timer;
        // The timer clears it when it wakes the task.
        let task = &raw const (*sleeper).task;
        hrtimer_setup_sleeper_on_stack(sleeper, clock_id, mode);
        lupos_sleep_set_expires(timer, *expires, delta);
        hrtimer_sleeper_start_expires(sleeper, mode);

        if !task.read_volatile().is_null() {
            schedule();
        }

        hrtimer_cancel(timer);
        lupos_sleep_hrtimer_destroy(timer);

        lupos_sleep_set_state(TASK_RUNNING);

        if task.read_volatile().is_null() {
            0
        } else {
            -EINTR
        }
    }
}

/// Sleep until `expires`, or up to `delta` ns later, on the monotonic clock.
/// See `schedule_hrtimeout_range_clock()`.
///
/// # Safety
/// `expires` is NULL or valid, and the caller can sleep.
#[no_mangle]
#[link_section = ".sched.text"]
pub unsafe extern "C" fn schedule_hrtimeout_range(
    expires: *mut i64,
    delta: u64,
    mode: c_uint,
) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe { schedule_hrtimeout_range_clock(expires, delta, mode, CLOCK_MONOTONIC) }
}

/// Sleep until `expires`. See `schedule_hrtimeout_range()`.
///
/// # Safety
/// `expires` is NULL or valid, and the caller can sleep.
#[no_mangle]
#[link_section = ".sched.text"]
pub unsafe extern "C" fn schedule_hrtimeout(expires: *mut i64, mode: c_uint) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe { schedule_hrtimeout_range(expires, 0, mode) }
}

/// Sleep safely even with waitqueue interruptions, for at least `msecs` milliseconds.
///
/// # Safety
/// The caller can sleep.
#[no_mangle]
pub unsafe extern "C" fn msleep(msecs: c_uint) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let mut timeout = lupos_sleep_msecs_to_jiffies(msecs);

        while timeout != 0 {
            timeout = schedule_timeout_uninterruptible(timeout as c_long) as usize;
        }
    }
}

/// Sleep waiting for signals. Returns the remaining time of the sleep in milliseconds.
///
/// # Safety
/// The caller can sleep.
#[no_mangle]
pub unsafe extern "C" fn msleep_interruptible(msecs: c_uint) -> usize {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let mut timeout = lupos_sleep_msecs_to_jiffies(msecs);

        while timeout != 0 && !lupos_sleep_signal_pending() {
            timeout = schedule_timeout_interruptible(timeout as c_long) as usize;
        }
        lupos_sleep_jiffies_to_msecs(timeout) as usize
    }
}

/// Sleep for at least `min` and at most `max` microseconds, in the given state.
///
/// In non-atomic context where the exact wakeup time is flexible, use
/// usleep_range() or its variants instead of udelay(). The sleep improves
/// responsiveness by avoiding the CPU-hogging busy-wait of udelay(), and the
/// range reduces power usage by allowing hrtimers to take advantage of an
/// already-scheduled interrupt instead of scheduling a new one just for this
/// sleep.
///
/// # Safety
/// The caller can sleep.
#[no_mangle]
#[link_section = ".sched.text"]
pub unsafe extern "C" fn usleep_range_state(min: usize, max: usize, state: c_uint) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let mut expires = ktime_get().wrapping_add(min.wrapping_mul(NSEC_PER_USEC) as i64);
        let mut delta = max.wrapping_sub(min).wrapping_mul(NSEC_PER_USEC) as u64;

        if warn_on_once!(max < min) {
            delta = 0;
        }

        loop {
            lupos_sleep_set_state(state);
            // Do not return before the requested sleep time has elapsed
            if schedule_hrtimeout_range(&mut expires, delta, HRTIMER_MODE_ABS) == 0 {
                break;
            }
        }
    }
}
