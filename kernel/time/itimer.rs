// SPDX-License-Identifier: GPL-2.0
/*
 * Copyright (C) 1992 Darren Senn
 */

/* These are all the functions necessary to implement itimers */

use core::ffi::{c_int, c_long, c_void};

use crate::layout::{hrtimer, itimerspec64, pid, signal_struct, task_struct, timespec64};

const EFAULT: c_int = 14;
const EINVAL: c_int = 22;

const ITIMER_REAL: c_int = 0;
const ITIMER_VIRTUAL: c_int = 1;
const ITIMER_PROF: c_int = 2;

const CPUCLOCK_PROF: u32 = 0;
const CPUCLOCK_VIRT: u32 = 1;
const CPUCLOCK_MAX: usize = 3;

const PIDTYPE_TGID: usize = 1;

const NSEC_PER_SEC: i64 = 1_000_000_000;
const NSEC_PER_USEC: i64 = 1000;
const USEC_PER_SEC: u64 = 1_000_000;

const ZERO: itimerspec64 = itimerspec64 {
    it_interval: timespec64 {
        tv_sec: 0,
        tv_nsec: 0,
    },
    it_value: timespec64 {
        tv_sec: 0,
        tv_nsec: 0,
    },
};

/// `struct __kernel_old_timeval` and `struct old_timeval32`, for `T` = `i64` and `i32`.
#[repr(C)]
#[derive(Copy, Clone)]
struct TimeVal<T> {
    sec: T,
    usec: T,
}

/// `struct __kernel_old_itimerval` and `struct old_itimerval32`.
#[repr(C)]
#[derive(Copy, Clone)]
struct IntervalVal<T> {
    interval: TimeVal<T>,
    value: TimeVal<T>,
}

// Many structures of the kernel have empty ones for lockdep, which are only used behind
// pointers here.
#[allow(improper_ctypes)]
extern "C" {
    fn ns_to_timespec64(nsec: i64) -> timespec64;
    fn __hrtimer_get_remaining(timer: *const hrtimer, adjust: bool) -> i64;
    fn hrtimer_active(timer: *const hrtimer) -> bool;
    fn hrtimer_try_to_cancel(timer: *mut hrtimer) -> c_int;
    fn thread_group_sample_cputime(tsk: *mut task_struct, samples: *mut u64);
    fn set_process_cpu_timer(tsk: *mut task_struct, clock: u32, newval: *mut u64, old: *mut u64);
    fn _copy_to_user(to: *mut c_void, from: *const c_void, n: usize) -> usize;
    fn _copy_from_user(to: *mut c_void, from: *const c_void, n: usize) -> usize;

    // The current task, locks, inline functions of timers, the signal and tracepoints, in
    // itimer_helpers.c.
    static lupos_itimer_tick_nsec: u64;
    fn lupos_itimer_current() -> *mut task_struct;
    fn lupos_itimer_lock(tsk: *mut task_struct);
    fn lupos_itimer_unlock(tsk: *mut task_struct);
    fn lupos_itimer_queued(timer: *mut hrtimer) -> bool;
    fn lupos_itimer_restart(timer: *mut hrtimer, interval: i64);
    fn lupos_itimer_start(timer: *mut hrtimer, expires: i64);
    fn lupos_itimer_wait_running(timer: *mut hrtimer);
    fn lupos_itimer_expire(leader: *mut pid);
    fn lupos_itimer_trace(which: c_int, value: *const itimerspec64, expires: u64);
    fn lupos_itimer_warn_null(compat: bool);
}

/// `timespec64_to_ns()`.
fn to_ns(ts: &timespec64) -> i64 {
    // Prevent multiplication overflow / underflow
    if ts.tv_sec >= i64::MAX / NSEC_PER_SEC {
        return i64::MAX;
    }

    if ts.tv_sec <= i64::MIN / NSEC_PER_SEC {
        return i64::MIN;
    }

    (ts.tv_sec * NSEC_PER_SEC).wrapping_add(ts.tv_nsec as i64)
}

/// `timespec64_to_ktime()`.
fn to_ktime(ts: &timespec64) -> i64 {
    if ts.tv_sec >= i64::MAX / NSEC_PER_SEC {
        return i64::MAX;
    }

    ts.tv_sec
        .wrapping_mul(NSEC_PER_SEC)
        .wrapping_add(ts.tv_nsec as i64)
}

/// Get remaining time for the timer.
///
/// Returns the delta between the expiry time and now, which can be
/// less than zero or 1usec for an pending expired timer
///
/// # Safety
/// `timer` is valid.
unsafe fn remaining_time(timer: *const hrtimer) -> timespec64 {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let rem = __hrtimer_get_remaining(timer, true);

        // Racy but safe: if the itimer expires after the above
        // call but before this condition
        // then we return 0 - which is correct.
        ns_to_timespec64(if !hrtimer_active(timer) {
            0
        } else if rem <= 0 {
            NSEC_PER_USEC
        } else {
            rem
        })
    }
}

/// # Safety
/// `tsk` is the current task, and `clock` is `CPUCLOCK_VIRT` or `CPUCLOCK_PROF`.
unsafe fn get_cpu_itimer(tsk: *mut task_struct, clock: u32) -> itimerspec64 {
    // SAFETY: Guaranteed by the caller. The values are only used with the lock held.
    unsafe {
        let it = &raw mut (*(*tsk).signal).it[clock as usize];

        lupos_itimer_lock(tsk);

        let mut value = (*it).expires;
        let interval = (*it).incr;
        if value != 0 {
            let mut samples = [0; CPUCLOCK_MAX];

            thread_group_sample_cputime(tsk, samples.as_mut_ptr());
            let now = samples[clock as usize];

            value = if value <= now {
                // about to fire
                lupos_itimer_tick_nsec
            } else {
                value - now
            };
        }

        lupos_itimer_unlock(tsk);

        itimerspec64 {
            it_value: ns_to_timespec64(value as i64),
            it_interval: ns_to_timespec64(interval as i64),
        }
    }
}

fn do_getitimer(which: c_int) -> Result<itimerspec64, c_int> {
    // SAFETY: The current task has signals, and the lock protects the timer.
    unsafe {
        let tsk = lupos_itimer_current();

        Ok(match which {
            ITIMER_REAL => {
                lupos_itimer_lock(tsk);
                let signal = (*tsk).signal;
                let value = itimerspec64 {
                    it_value: remaining_time(&raw const (*signal).real_timer),
                    it_interval: ns_to_timespec64((*signal).it_real_incr),
                };
                lupos_itimer_unlock(tsk);
                value
            }
            ITIMER_VIRTUAL => get_cpu_itimer(tsk, CPUCLOCK_VIRT),
            ITIMER_PROF => get_cpu_itimer(tsk, CPUCLOCK_PROF),
            _ => return Err(-EINVAL),
        })
    }
}

/// `put_itimerval()` and `put_old_itimerval32()`.
///
/// # Safety
/// Called by the system calls. `to` is any address of the user.
unsafe fn put_itimerval(to: *mut c_void, value: &itimerspec64, compat: bool) -> c_int {
    let (i, v) = (&value.it_interval, &value.it_value);
    let (i_usec, v_usec) = (
        i.tv_nsec as i64 / NSEC_PER_USEC,
        v.tv_nsec as i64 / NSEC_PER_USEC,
    );

    // SAFETY: The structures have no padding, and the function checks the address.
    let left = unsafe {
        if compat {
            let v = IntervalVal::<i32> {
                interval: TimeVal {
                    sec: i.tv_sec as i32,
                    usec: i_usec as i32,
                },
                value: TimeVal {
                    sec: v.tv_sec as i32,
                    usec: v_usec as i32,
                },
            };
            _copy_to_user(to, (&raw const v).cast(), size_of_val(&v))
        } else {
            let v = IntervalVal::<i64> {
                interval: TimeVal {
                    sec: i.tv_sec,
                    usec: i_usec,
                },
                value: TimeVal {
                    sec: v.tv_sec,
                    usec: v_usec,
                },
            };
            _copy_to_user(to, (&raw const v).cast(), size_of_val(&v))
        }
    };
    if left != 0 {
        -EFAULT
    } else {
        0
    }
}

/// The `getitimer()` system call, also for 32-bit programs.
///
/// # Safety
/// Called by the system call. `value` is any address of the user.
#[no_mangle]
pub unsafe extern "C" fn lupos_getitimer(which: c_int, value: *mut c_void, compat: bool) -> c_long {
    match do_getitimer(which) {
        // SAFETY: Guaranteed by the caller.
        Ok(current) => unsafe { put_itimerval(value, &current, compat) as c_long },
        Err(error) => error as c_long,
    }
}

/// Invoked from dequeue_signal() when SIG_ALRM is delivered.
///
/// Restart the ITIMER_REAL timer if it is armed as periodic timer.  Doing
/// this in the signal delivery path instead of self rearming prevents a DoS
/// with small increments in the high reolution timer case and reduces timer
/// noise in general.
///
/// # Safety
/// `tsk` is valid, and the caller holds the lock of its signals.
#[no_mangle]
pub unsafe extern "C" fn posixtimer_rearm_itimer(tsk: *mut task_struct) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let signal = (*tsk).signal;
        let timer = &raw mut (*signal).real_timer;

        if !lupos_itimer_queued(timer) && (*signal).it_real_incr != 0 {
            lupos_itimer_restart(timer, (*signal).it_real_incr);
        }
    }
}

/// Interval timers are restarted in the signal delivery path.  See
/// posixtimer_rearm_itimer().
///
/// # Safety
/// `timer` is the `real_timer` of signals.
#[no_mangle]
pub unsafe extern "C" fn it_real_fn(timer: *mut hrtimer) -> c_int {
    const HRTIMER_NORESTART: c_int = 0;

    let signal: *mut signal_struct = timer
        .wrapping_byte_sub(core::mem::offset_of!(signal_struct, real_timer))
        .cast();
    // SAFETY: Guaranteed by the caller.
    unsafe { lupos_itimer_expire((*signal).pids[PIDTYPE_TGID]) };

    HRTIMER_NORESTART
}

/// # Safety
/// `tsk` is the current task, and `clock` is `CPUCLOCK_VIRT` or `CPUCLOCK_PROF`.
unsafe fn set_cpu_itimer(
    tsk: *mut task_struct,
    clock: u32,
    value: &itimerspec64,
    old: Option<&mut itimerspec64>,
) {
    // SAFETY: Guaranteed by the caller. The values are only used with the lock held.
    unsafe {
        let it = &raw mut (*(*tsk).signal).it[clock as usize];

        let mut new_value = to_ns(&value.it_value) as u64;
        let new_interval = to_ns(&value.it_interval) as u64;

        lupos_itimer_lock(tsk);

        let mut old_value = (*it).expires;
        let old_interval = (*it).incr;
        if old_value != 0 || new_value != 0 {
            if new_value > 0 {
                new_value = new_value.wrapping_add(lupos_itimer_tick_nsec);
            }
            set_process_cpu_timer(tsk, clock, &mut new_value, &mut old_value);
        }
        (*it).expires = new_value;
        (*it).incr = new_interval;
        lupos_itimer_trace(
            if clock == CPUCLOCK_VIRT {
                ITIMER_VIRTUAL
            } else {
                ITIMER_PROF
            },
            value,
            new_value,
        );

        lupos_itimer_unlock(tsk);

        if let Some(old) = old {
            old.it_value = ns_to_timespec64(old_value as i64);
            old.it_interval = ns_to_timespec64(old_interval as i64);
        }
    }
}

fn do_setitimer(which: c_int, value: &itimerspec64, mut old: Option<&mut itimerspec64>) -> c_int {
    // SAFETY: The current task has signals, and the lock protects the timer.
    unsafe {
        let tsk = lupos_itimer_current();

        match which {
            ITIMER_REAL => {
                let signal = (*tsk).signal;
                let timer = &raw mut (*signal).real_timer;
                loop {
                    lupos_itimer_lock(tsk);
                    if let Some(old) = &mut old {
                        old.it_value = remaining_time(timer);
                        old.it_interval = ns_to_timespec64((*signal).it_real_incr);
                    }
                    // We are sharing ->siglock with it_real_fn()
                    if hrtimer_try_to_cancel(timer) >= 0 {
                        break;
                    }
                    lupos_itimer_unlock(tsk);
                    lupos_itimer_wait_running(timer);
                }
                let expires = to_ktime(&value.it_value);
                if expires != 0 {
                    (*signal).it_real_incr = to_ktime(&value.it_interval);
                    lupos_itimer_start(timer, expires);
                } else {
                    (*signal).it_real_incr = 0;
                }

                lupos_itimer_trace(ITIMER_REAL, value, 0);
                lupos_itimer_unlock(tsk);
            }
            ITIMER_VIRTUAL => set_cpu_itimer(tsk, CPUCLOCK_VIRT, value, old),
            ITIMER_PROF => set_cpu_itimer(tsk, CPUCLOCK_PROF, value, old),
            _ => return -EINVAL,
        }
    }
    0
}

/// Stop all interval timers of the current process.
#[cfg(CONFIG_SECURITY_SELINUX)]
#[no_mangle]
pub extern "C" fn clear_itimer() {
    for which in ITIMER_REAL..=ITIMER_PROF {
        do_setitimer(which, &ZERO, None);
    }
}

/// Set alarm in seconds; 0 disables the alarm.
///
/// Returns the remaining time in seconds of a pending timer or 0 when
/// the timer is not active.
#[no_mangle]
pub extern "C" fn lupos_alarm(seconds: u32) -> u32 {
    let (mut new, mut old) = (ZERO, ZERO);
    new.it_value.tv_sec = seconds.into();

    do_setitimer(ITIMER_REAL, &new, Some(&mut old));

    // We can't return 0 if we have an alarm pending ...  And we'd
    // better return too much than too little anyway
    let left = &old.it_value;
    let round_up =
        (left.tv_sec == 0 && left.tv_nsec != 0) || left.tv_nsec as i64 >= NSEC_PER_SEC / 2;
    left.tv_sec.wrapping_add(round_up.into()) as u32
}

/// Convert a timeval, if it is in canonical form.
fn from_timeval(sec: i64, usec: i64) -> Option<timespec64> {
    (sec >= 0 && (usec as u64) < USEC_PER_SEC).then(|| timespec64 {
        tv_sec: sec,
        tv_nsec: (usec * NSEC_PER_USEC) as _,
    })
}

/// `get_itimerval()` and `get_old_itimerval32()`.
///
/// # Safety
/// Called by the system calls. `from` is any address of the user.
unsafe fn get_itimerval(from: *const c_void, compat: bool) -> Result<itimerspec64, c_int> {
    let mut v = IntervalVal::<i64> {
        interval: TimeVal { sec: 0, usec: 0 },
        value: TimeVal { sec: 0, usec: 0 },
    };

    // SAFETY: Any bytes are valid integers, and the function checks the address.
    let left = unsafe {
        if compat {
            let mut v32 = IntervalVal::<i32> {
                interval: TimeVal { sec: 0, usec: 0 },
                value: TimeVal { sec: 0, usec: 0 },
            };
            let left = _copy_from_user((&raw mut v32).cast(), from, size_of_val(&v32));
            v.interval.sec = v32.interval.sec.into();
            v.interval.usec = v32.interval.usec.into();
            v.value.sec = v32.value.sec.into();
            v.value.usec = v32.value.usec.into();
            left
        } else {
            _copy_from_user((&raw mut v).cast(), from, size_of_val(&v))
        }
    };
    if left != 0 {
        return Err(-EFAULT);
    }

    // Validate the timevals in value.
    match (
        from_timeval(v.interval.sec, v.interval.usec),
        from_timeval(v.value.sec, v.value.usec),
    ) {
        (Some(it_interval), Some(it_value)) => Ok(itimerspec64 {
            it_interval,
            it_value,
        }),
        _ => Err(-EINVAL),
    }
}

/// The `setitimer()` system call, also for 32-bit programs.
///
/// # Safety
/// Called by the system call. `value` and `ovalue` are any addresses of the user.
#[no_mangle]
pub unsafe extern "C" fn lupos_setitimer(
    which: c_int,
    value: *const c_void,
    ovalue: *mut c_void,
    compat: bool,
) -> c_long {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let new = if value.is_null() {
            lupos_itimer_warn_null(compat);
            ZERO
        } else {
            match get_itimerval(value, compat) {
                Ok(new) => new,
                Err(error) => return error as c_long,
            }
        };

        let mut old = ZERO;
        let wants_old = !ovalue.is_null();
        let error = do_setitimer(which, &new, wants_old.then_some(&mut old));
        if error != 0 || !wants_old {
            return error as c_long;
        }

        put_itimerval(ovalue, &old, compat) as c_long
    }
}
