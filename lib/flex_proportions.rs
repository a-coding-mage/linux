// SPDX-License-Identifier: GPL-2.0
/*
 *  Floating proportions with flexible aging period
 *
 *   Copyright (C) 2011, SUSE, Jan Kara <jack@suse.cz>
 *
 * The goal of this code is: Given different types of event, measure proportion
 * of each type of event over time. The proportions are measured with
 * exponentially decaying history to give smooth transitions. A formula
 * expressing proportion of event of type 'j' is:
 *
 *   p_{j} = (\Sum_{i>=0} x_{i,j}/2^{i+1})/(\Sum_{i>=0} x_i/2^{i+1})
 *
 * Where x_{i,j} is j's number of events in i-th last time period and x_i is
 * total number of events in i-th last time period.
 *
 * Note that p_{j}'s are normalised, i.e.
 *
 *   \Sum_{j} p_{j} = 1,
 *
 * This formula can be straightforwardly computed by maintaining denominator
 * (let's call it 'd') and for each event type its numerator (let's call it
 * 'n_j'). When an event of type 'j' happens, we simply need to do:
 *   n_j++; d++;
 *
 * When a new period is declared, we could do:
 *   d /= 2
 *   for each j
 *     n_j /= 2
 *
 * To avoid iteration over all event types, we instead shift numerator of event
 * j lazily when someone asks for a proportion of event j or when event j
 * occurs. This can bit trivially implemented by remembering last period in
 * which something happened with proportion of type j.
 */

use core::ffi::{c_int, c_long, c_uint, c_ulong};

use crate::layout::{fprop_global, fprop_local_percpu, percpu_counter};

type Gfp = c_uint;

const FRAC_SHIFT: u32 = 10;
/// `FPROP_FRAC_BASE`.
const FRAC_BASE: u64 = 1 << FRAC_SHIFT;

extern "C" {
    static percpu_counter_batch: c_int;

    fn percpu_counter_add_batch(fbc: *mut percpu_counter, amount: i64, batch: i32);
    fn percpu_counter_set(fbc: *mut percpu_counter, amount: i64);
    fn percpu_counter_destroy_many(fbc: *mut percpu_counter, nr_counters: u32);
    fn __percpu_counter_sum(fbc: *mut percpu_counter) -> i64;

    // The locks and their classes for lockdep, in flex_proportions_helpers.c.
    fn lupos_fprop_counter_init(fbc: *mut percpu_counter, amount: i64, gfp: Gfp) -> c_int;
    fn lupos_fprop_global_lock_init(p: *mut fprop_global);
    fn lupos_fprop_local_lock_init(pl: *mut fprop_local_percpu);
    fn lupos_fprop_write_begin(p: *mut fprop_global) -> c_ulong;
    fn lupos_fprop_write_end(p: *mut fprop_global, flags: c_ulong);
    fn lupos_fprop_read_begin(p: *mut fprop_global) -> c_uint;
    fn lupos_fprop_read_retry(p: *mut fprop_global, seq: c_uint) -> bool;
    fn lupos_fprop_lock(pl: *mut fprop_local_percpu) -> c_ulong;
    fn lupos_fprop_unlock(pl: *mut fprop_local_percpu, flags: c_ulong);
    // `nr_cpu_ids` is a macro if the number of CPUs is fixed.
    #[cfg(not(CONFIG_FORCE_NR_CPUS))]
    static nr_cpu_ids: c_uint;
    #[cfg(CONFIG_FORCE_NR_CPUS)]
    fn lupos_fprop_nr_cpus() -> c_uint;
}

/// `percpu_counter_add()`.
///
/// # Safety
/// `fbc` is an initialized counter.
#[inline]
unsafe fn counter_add(fbc: *mut percpu_counter, amount: i64) {
    // SAFETY: Guaranteed by the caller. The batch only changes with the number of
    // CPUs and any value is good.
    unsafe {
        let batch = (&raw const percpu_counter_batch).read_volatile();
        percpu_counter_add_batch(fbc, amount, batch);
    }
}

/// `percpu_counter_read_positive()`.
///
/// # Safety
/// `fbc` is an initialized counter.
#[inline]
unsafe fn counter_read_positive(fbc: *const percpu_counter) -> i64 {
    // SAFETY: Guaranteed by the caller.
    unsafe { (&raw const (*fbc).count).read_volatile() }.max(0)
}

/// # Safety
/// `p` is valid for writes.
#[no_mangle]
pub unsafe extern "C" fn fprop_global_init(p: *mut fprop_global, gfp: Gfp) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        (*p).period = 0;
        // Use 1 to avoid dealing with periods with 0 events...
        let err = lupos_fprop_counter_init(&raw mut (*p).events, 1, gfp);
        if err == 0 {
            lupos_fprop_global_lock_init(p);
        }
        err
    }
}

/// # Safety
/// `p` is initialized and not in use.
#[no_mangle]
pub unsafe extern "C" fn fprop_global_destroy(p: *mut fprop_global) {
    // SAFETY: Guaranteed by the caller.
    unsafe { percpu_counter_destroy_many(&raw mut (*p).events, 1) }
}

/// Declare `periods` new periods. It is upto the caller to make sure period
/// transitions cannot happen in parallel.
///
/// The function returns true if the proportions are still defined and false
/// if aging zeroed out all events. This can be used to detect whether declaring
/// further periods has any effect.
///
/// # Safety
/// `p` is initialized.
#[no_mangle]
pub unsafe extern "C" fn fprop_new_period(p: *mut fprop_global, periods: c_int) -> bool {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let mut events = __percpu_counter_sum(&raw mut (*p).events);

        // Don't do anything if there are no events.
        if events <= 1 {
            return false;
        }
        let flags = lupos_fprop_write_begin(p);
        if periods < 64 {
            events -= events >> periods;
        }
        // Use addition to avoid losing events happening between sum and set
        counter_add(&raw mut (*p).events, -events);
        (*p).period = (*p).period.wrapping_add_signed(periods);
        lupos_fprop_write_end(p, flags);
    }
    true
}

/// `PROP_BATCH`, and the number of CPUs.
fn prop_batch() -> (c_uint, c_uint) {
    // SAFETY: Only written during early boot.
    #[cfg(not(CONFIG_FORCE_NR_CPUS))]
    let nr_cpus = unsafe { nr_cpu_ids };
    // SAFETY: No conditions.
    #[cfg(CONFIG_FORCE_NR_CPUS)]
    let nr_cpus = unsafe { lupos_fprop_nr_cpus() };

    (8 * (1 + nr_cpus.ilog2()), nr_cpus)
}

/// # Safety
/// `pl` is valid for writes.
#[no_mangle]
pub unsafe extern "C" fn fprop_local_init_percpu(pl: *mut fprop_local_percpu, gfp: Gfp) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let err = lupos_fprop_counter_init(&raw mut (*pl).events, 0, gfp);
        if err == 0 {
            (*pl).period = 0;
            lupos_fprop_local_lock_init(pl);
        }
        err
    }
}

/// # Safety
/// `pl` is initialized and not in use.
#[no_mangle]
pub unsafe extern "C" fn fprop_local_destroy_percpu(pl: *mut fprop_local_percpu) {
    // SAFETY: Guaranteed by the caller.
    unsafe { percpu_counter_destroy_many(&raw mut (*pl).events, 1) }
}

/// Age the events of `pl` for the periods that it missed.
///
/// # Safety
/// `p` and `pl` are initialized.
unsafe fn reflect_period(p: *mut fprop_global, pl: *mut fprop_local_percpu) {
    // SAFETY: Guaranteed by the caller. Only the lock holder changes the period of
    // `pl`.
    unsafe {
        let events = &raw mut (*pl).events;
        let period = (&raw const (*p).period).read_volatile();

        // Fast path - period didn't change
        if (&raw const (*pl).period).read_volatile() == period {
            return;
        }
        let flags = lupos_fprop_lock(pl);
        let old = (&raw const (*pl).period).read_volatile();
        // Someone updated pl->period while we were spinning?
        if old >= period {
            lupos_fprop_unlock(pl, flags);
            return;
        }
        // Aging zeroed our fraction?
        if period - old < c_long::BITS {
            let (batch, nr_cpus) = prop_batch();
            let mut val = (&raw const (*events).count).read_volatile();

            if val < i64::from(nr_cpus.wrapping_mul(batch)) {
                val = __percpu_counter_sum(events);
            }
            let change = (val >> (period - old)).wrapping_sub(val);
            percpu_counter_add_batch(events, change, batch as i32);
        } else {
            percpu_counter_set(events, 0);
        }
        (&raw mut (*pl).period).write_volatile(period);
        lupos_fprop_unlock(pl, flags);
    }
}

/// Event of type pl happened
///
/// # Safety
/// `p` and `pl` are initialized.
#[no_mangle]
pub unsafe extern "C" fn __fprop_add_percpu(
    p: *mut fprop_global,
    pl: *mut fprop_local_percpu,
    nr: c_long,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        reflect_period(p, pl);
        percpu_counter_add_batch(&raw mut (*pl).events, nr, prop_batch().0 as i32);
        counter_add(&raw mut (*p).events, nr);
    }
}

/// # Safety
/// `p` and `pl` are initialized, and the other two are valid for writes.
#[no_mangle]
pub unsafe extern "C" fn fprop_fraction_percpu(
    p: *mut fprop_global,
    pl: *mut fprop_local_percpu,
    numerator: *mut c_ulong,
    denominator: *mut c_ulong,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let (num, den) = fraction(p, pl);

        *denominator = den;
        *numerator = num;
    }
}

/// # Safety
/// `p` and `pl` are initialized.
unsafe fn fraction(p: *mut fprop_global, pl: *mut fprop_local_percpu) -> (u64, u64) {
    let (mut num, mut den);

    loop {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            let seq = lupos_fprop_read_begin(p);

            reflect_period(p, pl);
            num = counter_read_positive(&raw const (*pl).events);
            den = counter_read_positive(&raw const (*p).events);
            if !lupos_fprop_read_retry(p, seq) {
                break;
            }
        }
    }

    // Make fraction <= 1 and denominator > 0 even in presence of percpu
    // counter errors
    if den <= num {
        den = if num != 0 { num } else { 1 };
    }
    (num as u64, den as u64)
}

/// Like __fprop_add_percpu() except that event is counted only if the given
/// type has fraction smaller than `max_frac`/FPROP_FRAC_BASE
///
/// # Safety
/// `p` and `pl` are initialized.
#[no_mangle]
pub unsafe extern "C" fn __fprop_add_percpu_max(
    p: *mut fprop_global,
    pl: *mut fprop_local_percpu,
    max_frac: c_int,
    mut nr: c_long,
) {
    // As in C, a negative fraction is a very large one.
    let max_frac = max_frac as i64 as u64;

    if max_frac < FRAC_BASE {
        // SAFETY: Guaranteed by the caller.
        let (numerator, denominator) = unsafe { fraction(p, pl) };
        let left = FRAC_BASE - max_frac;
        // Adding 'nr' to fraction exceeds max_frac/FPROP_FRAC_BASE?
        let tmp = denominator
            .wrapping_mul(max_frac)
            .wrapping_sub(numerator << FRAC_SHIFT);

        if (tmp as i64) < 0 {
            // Maximum fraction already exceeded?
            return;
        } else if tmp < (nr as u64).wrapping_mul(left) {
            // Add just enough for the fraction to saturate
            nr = ((tmp + left - 1) / left) as c_long;
        }
    }

    // SAFETY: Guaranteed by the caller.
    unsafe { __fprop_add_percpu(p, pl, nr) }
}
