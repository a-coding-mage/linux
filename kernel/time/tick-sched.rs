// SPDX-License-Identifier: GPL-2.0
/*
 *  Copyright(C) 2005-2006, Linutronix GmbH, Thomas Gleixner <tglx@kernel.org>
 *  Copyright(C) 2005-2007, Red Hat, Inc., Ingo Molnar
 *  Copyright(C) 2006-2007  Timesys Corp., Thomas Gleixner
 *
 *  NOHZ implementation for low and high resolution timers
 *
 *  Started by: Thomas Gleixner and Ingo Molnar
 */
use core::ffi::{c_int, c_uint};
use core::ptr::{addr_of, addr_of_mut};
use core::sync::atomic::{AtomicI32, AtomicI64, AtomicUsize, Ordering};

#[cfg(CONFIG_NO_HZ_FULL)]
use crate::layout::{atomic_t, signal_struct, task_struct};
use crate::layout::{clock_event_device, hrtimer, hrtimer_restart, pt_regs, tick_sched};
use crate::warn::warn_on_once;

const KTIME_MAX: i64 = i64::MAX;
const TICK_NSEC: i64 = {
    // As in C: NSEC_PER_SEC divided by HZ, rounded.
    let hz = kernel::bindings::CONFIG_HZ as i64;
    (1_000_000_000 + hz / 2) / hz
};

/// No CPU has the duty to update jiffies.
const TICK_DO_TIMER_NONE: c_int = -1;

/// The CPU is in the tick idle mode.
const INIDLE: usize = 1 << 0;
/// The idle tick has been stopped.
const STOPPED: usize = 1 << 1;
/// The CPU is actively in the tick idle mode; reset while interrupts are handled.
const IDLE_ACTIVE: usize = 1 << 2;
/// The CPU was the last one updating jiffies before going idle.
const DO_TIMER_LAST: usize = 1 << 3;
/// NO_HZ is enabled.
const NOHZ: usize = 1 << 4;
/// High resolution tick mode.
const HIGHRES: usize = 1 << 5;

const CLOCK_MONOTONIC: c_int = 1;
const MODE_ABS_HARD: c_uint = 0x08;
const MODE_ABS_PINNED_HARD: c_uint = 0x0a;
const NORESTART: hrtimer_restart = hrtimer_restart::HRTIMER_NORESTART;
const RESTART: hrtimer_restart = hrtimer_restart::HRTIMER_RESTART;

/// `SOFTIRQ_HOTPLUG_SAFE_MASK`
const SOFTIRQ_HOTPLUG_SAFE_MASK: c_uint = 0x322;
const TIMER_SOFTIRQ_MASK: c_uint = 1 << 1;

const MAX_STALLED_JIFFIES: c_uint = 5;

type Device = *mut clock_event_device;
type Sched = *mut tick_sched;

#[allow(improper_ctypes)]
extern "C" {
    static mut tick_next_period: i64;
    static mut tick_do_timer_cpu: c_int;
    static mut jiffies_64: u64;
    static tick_nohz_enabled: bool;

    fn ktime_get() -> i64;
    fn update_wall_time();
    fn timekeeping_max_deferment() -> u64;
    fn timekeeping_valid_for_hres() -> c_int;
    fn calc_global_load();
    fn calc_load_nohz_start();
    fn calc_load_nohz_stop();
    fn quiet_vmstat();
    fn nohz_balance_enter_idle(cpu: c_int);
    fn kcpustat_dyntick_start(now: u64);
    fn kcpustat_dyntick_stop(now: u64, tick_start: u64);
    fn kcpustat_irq_enter(now: u64);
    fn kcpustat_irq_exit(now: u64);

    fn hrtimer_setup(
        timer: *mut hrtimer,
        function: unsafe extern "C" fn(*mut hrtimer) -> hrtimer_restart,
        clock: c_int,
        mode: c_uint,
    );
    fn hrtimer_start_range_ns(timer: *mut hrtimer, time: i64, range: u64, mode: c_uint);
    fn hrtimer_cancel(timer: *mut hrtimer) -> c_int;
    fn hrtimer_forward(timer: *mut hrtimer, now: i64, interval: i64) -> u64;
    fn hrtimer_cb_get_time(timer: *const hrtimer) -> i64;
    fn hrtimer_next_event_without(exclude: *const hrtimer) -> i64;

    // In timer.c.
    fn timers_update_nohz();
    fn timer_clear_idle();
    fn get_next_timer_interrupt(basej: usize, basem: u64) -> u64;
    fn timer_base_try_to_set_idle(basej: usize, basem: u64, idle: *mut bool) -> u64;

    // In tick-oneshot.c and tick-broadcast.c.
    fn tick_program_event(expires: i64, force: c_int) -> c_int;
    fn tick_switch_to_oneshot(handler: unsafe extern "C" fn(Device)) -> c_int;
    fn tick_is_oneshot_available() -> c_int;
    #[cfg(CONFIG_GENERIC_CLOCKEVENTS_BROADCAST)]
    fn tick_check_oneshot_broadcast_this_cpu();

    // In tick-sched_helpers.c.
    fn tick_get_tick_sched(cpu: c_int) -> Sched;
    static lupos_ts_skew_tick: c_int;
    fn lupos_ts_this() -> Sched;
    fn lupos_ts_this_event_device() -> Device;
    fn lupos_ts_smp_processor_id() -> c_int;
    fn lupos_ts_next_possible(cpu: c_int) -> c_int;
    fn lupos_ts_num_possible() -> c_uint;
    fn lupos_ts_cpu_online(cpu: c_int) -> bool;
    fn lupos_ts_cpu_active(cpu: c_int) -> bool;
    fn lupos_ts_jiffies_lock();
    fn lupos_ts_jiffies_unlock();
    fn lupos_ts_jiffies_write_begin();
    fn lupos_ts_jiffies_write_end();
    fn lupos_ts_jiffies_read_begin() -> c_uint;
    fn lupos_ts_jiffies_read_retry(seq: c_uint) -> bool;
    fn lupos_ts_irq_disable();
    fn lupos_ts_irq_enable();
    fn lupos_ts_irq_save() -> usize;
    fn lupos_ts_irq_restore(flags: usize);
    fn lupos_ts_irq_regs() -> *mut pt_regs;
    fn lupos_ts_account(regs: *mut pt_regs);
    fn lupos_ts_touch_watchdog();
    fn lupos_ts_clock_sleep();
    fn lupos_ts_clock_wakeup();
    fn lupos_ts_need_resched() -> bool;
    fn lupos_ts_needs_cpu() -> bool;
    fn lupos_ts_softirq_pending() -> c_uint;
    fn lupos_ts_timers_pending() -> c_uint;
    fn lupos_ts_bh_blocked() -> bool;
    fn lupos_ts_print_softirq(pending: c_uint);
    fn lupos_ts_warn_event(base: u64, next_tick: i64, next_event: i64, timer: *const hrtimer);
    fn lupos_ts_trace_stop(success: c_int, dependency: c_int);
    #[cfg(CONFIG_PROVE_LOCKING)]
    fn lupos_ts_assert_irqs(enabled: bool);
}

/// The time when the last jiffy update happened. Write access must hold `jiffies_lock` and
/// `jiffies_seq`. `tick_nohz_next_event()` needs to get a consistent view of jiffies and
/// this.
static mut LAST_JIFFIES_UPDATE: i64 = 0;

fn this_cpu() -> c_int {
    // SAFETY: Only called where the task cannot migrate.
    unsafe { lupos_ts_smp_processor_id() }
}

fn this_sched() -> Sched {
    // SAFETY: Only called where the task cannot migrate, or where C does not mind.
    unsafe { lupos_ts_this() }
}

/// The current time.
fn time() -> i64 {
    // SAFETY: The tick runs only after timekeeping is up.
    unsafe { ktime_get() }
}

fn jiffies() -> usize {
    // SAFETY: Reads the aligned word that `jiffies` names on 64-bit.
    unsafe { addr_of!(jiffies_64).read_volatile() as usize }
}

/// `READ_ONCE(tick_do_timer_cpu)`
fn do_timer_cpu() -> c_int {
    // SAFETY: Reads one aligned word.
    unsafe { addr_of!(tick_do_timer_cpu).read_volatile() }
}

/// `WRITE_ONCE(tick_do_timer_cpu, cpu)`
fn set_do_timer_cpu(cpu: c_int) {
    // SAFETY: Writes one aligned word.
    unsafe { addr_of_mut!(tick_do_timer_cpu).write_volatile(cpu) }
}

/// `tick_next_period`, which is read without its lock.
fn next_period() -> &'static AtomicI64 {
    // SAFETY: An aligned word that lives as long as the kernel.
    unsafe { AtomicI64::from_ptr(addr_of_mut!(tick_next_period)) }
}

fn trace_stop(success: c_int, dependency: c_int) {
    // SAFETY: Plain values.
    unsafe { lupos_ts_trace_stop(success, dependency) }
}

/// `lockdep_assert_irqs_disabled()`
#[inline(always)]
fn assert_irqs_disabled() {
    #[cfg(CONFIG_PROVE_LOCKING)]
    // SAFETY: Only checks the state.
    unsafe {
        lupos_ts_assert_irqs(false)
    }
}

/// Update jiffies. Must be called with interrupts disabled!
fn tick_do_update_jiffies64(now: i64) {
    // A quick check without holding the jiffies lock and without looking at the sequence
    // count. The acquire pairs with the update done later in this function.
    if now < next_period().load(Ordering::Acquire) {
        return;
    }

    // SAFETY: The lock and the sequence count protect the values, as in C.
    unsafe {
        // Quick check failed, i.e. update is required.
        lupos_ts_jiffies_lock();
        // Re-evaluate with the lock held. Another CPU might have done the update already.
        let next = next_period().load(Ordering::Relaxed);

        if now < next {
            lupos_ts_jiffies_unlock();
            return;
        }

        lupos_ts_jiffies_write_begin();

        let mut ticks: i64 = 1;
        let delta = now.wrapping_sub(next);

        if delta >= TICK_NSEC {
            // Slow path for long idle sleep times.
            ticks += delta / TICK_NSEC;
        }
        let last = LAST_JIFFIES_UPDATE.wrapping_add(TICK_NSEC.wrapping_mul(ticks));

        addr_of_mut!(LAST_JIFFIES_UPDATE).write_volatile(last);

        // Advance jiffies to complete the 'jiffies_seq' protected job.
        let all = addr_of_mut!(jiffies_64);

        all.write_volatile(all.read_volatile().wrapping_add(ticks as u64));

        // Keep tick_next_period up to date. This pairs with the acquire in the lockless
        // quick check above, and ensures that the update to 'jiffies_64' is not reordered
        // vs. this store, neither by the compiler nor by the CPU.
        next_period().store(last.wrapping_add(TICK_NSEC), Ordering::Release);

        // Release the sequence count. calc_global_load() below is not protected by it, but
        // 'jiffies_lock' needs to be held to prevent concurrent invocations.
        lupos_ts_jiffies_write_end();

        calc_global_load();

        lupos_ts_jiffies_unlock();
        update_wall_time();
    }
}

/// Initialize and return the time of the jiffies update.
fn tick_init_jiffy_update() -> i64 {
    // SAFETY: The lock and the sequence count protect the values, as in C.
    unsafe {
        lupos_ts_jiffies_lock();
        lupos_ts_jiffies_write_begin();

        // Have we started the jiffies update yet?
        if LAST_JIFFIES_UPDATE == 0 {
            let mut next = next_period().load(Ordering::Relaxed);
            // Ensure that the tick is aligned to a multiple of TICK_NSEC.
            let rem = (next as u64 % TICK_NSEC as u64) as i64;

            if rem != 0 {
                next = next.wrapping_add(TICK_NSEC - rem);
                next_period().store(next, Ordering::Relaxed);
            }
            addr_of_mut!(LAST_JIFFIES_UPDATE).write_volatile(next);
        }
        let period = LAST_JIFFIES_UPDATE;

        lupos_ts_jiffies_write_end();
        lupos_ts_jiffies_unlock();
        period
    }
}

/// `tick_sched_flag_test()`
unsafe fn has(ts: Sched, flag: usize) -> bool {
    // SAFETY: The caller passes the tick state of a CPU. Volatile because interrupts and
    // tick_nohz_tick_stopped_cpu() run at the same time.
    unsafe { addr_of!((*ts).flags).read_volatile() & flag != 0 }
}

/// `tick_sched_flag_set()`
unsafe fn set(ts: Sched, flag: usize) {
    assert_irqs_disabled();
    // SAFETY: As for has(); interrupts are off.
    unsafe { (*ts).flags |= flag }
}

/// `tick_sched_flag_clear()`
unsafe fn clear(ts: Sched, flag: usize) {
    assert_irqs_disabled();
    // SAFETY: As for has(); interrupts are off.
    unsafe { (*ts).flags &= !flag }
}

/// `hrtimer_get_expires()` of the tick timer.
unsafe fn timer_expires(ts: Sched) -> i64 {
    // SAFETY: The caller passes the tick state of a CPU.
    unsafe { (*ts).sched_timer.node.expires }
}

/// `hrtimer_set_expires()` of the tick timer.
unsafe fn set_timer_expires(ts: Sched, time: i64) {
    // SAFETY: The caller passes the tick state of this CPU.
    unsafe {
        (*ts).sched_timer.node.expires = time;
        (*ts).sched_timer._softexpires = time;
    }
}

/// Let the tick timer or, without high resolution timers, the device fire at `expires`.
unsafe fn start_timer(ts: Sched, expires: i64) {
    // SAFETY: The caller passes the tick state of this CPU, with interrupts off.
    unsafe {
        if has(ts, HIGHRES) {
            hrtimer_start_range_ns(
                addr_of_mut!((*ts).sched_timer),
                expires,
                0,
                MODE_ABS_PINNED_HARD,
            );
        } else {
            set_timer_expires(ts, expires);
            tick_program_event(expires, 1);
        }
    }
}

/// Allow only one non-timekeeper CPU at a time update jiffies from the timer tick.
///
/// Returns true if the update was run.
unsafe fn tick_limited_update_jiffies64(ts: Sched, now: i64) -> bool {
    static IN_PROGRESS: AtomicI32 = AtomicI32::new(0);

    if IN_PROGRESS.load(Ordering::Relaxed) != 0
        || IN_PROGRESS
            .compare_exchange(0, 1, Ordering::SeqCst, Ordering::Relaxed)
            .is_err()
    {
        return false;
    }

    // SAFETY: The caller passes the tick state of this CPU.
    if unsafe { (*ts).last_tick_jiffies } == jiffies() {
        tick_do_update_jiffies64(now);
    }
    IN_PROGRESS.store(0, Ordering::Relaxed);
    true
}

unsafe fn tick_sched_do_timer(ts: Sched, now: i64) {
    let cpu = this_cpu();
    // Check if the do_timer duty was dropped. We don't care about concurrency: This happens
    // only when the CPU in charge went into a long sleep. If two CPUs happen to assign
    // themselves to this duty, then the jiffies update is still serialized by
    // 'jiffies_lock'.
    //
    // If nohz_full is enabled, this should not happen because the 'tick_do_timer_cpu' CPU
    // never relinquishes.
    let mut tick_cpu = do_timer_cpu();

    if tick_cpu == TICK_DO_TIMER_NONE {
        #[cfg(CONFIG_NO_HZ_FULL)]
        warn_on_once!(full::running());
        set_do_timer_cpu(cpu);
        tick_cpu = cpu;
    }

    // Check if jiffies need an update.
    if tick_cpu == cpu {
        tick_do_update_jiffies64(now);
    }

    // SAFETY: The caller passes the tick state of this CPU, with interrupts off.
    unsafe {
        // If the jiffies update stalled for too long (timekeeper in stop_machine() or
        // VMEXIT'ed for several msecs), force an update.
        if (*ts).last_tick_jiffies != jiffies() {
            (*ts).stalled_jiffies = 0;
            (*ts).last_tick_jiffies = jiffies();
        } else {
            (*ts).stalled_jiffies = (*ts).stalled_jiffies.wrapping_add(1);
            if (*ts).stalled_jiffies >= MAX_STALLED_JIFFIES
                && tick_limited_update_jiffies64(ts, now)
            {
                (*ts).stalled_jiffies = 0;
                (*ts).last_tick_jiffies = jiffies();
            }
        }

        if has(ts, INIDLE) {
            (*ts).got_idle_tick = 1;
        }
    }
}

unsafe fn tick_sched_handle(ts: Sched, regs: *mut pt_regs) {
    // SAFETY: The caller passes the tick state of this CPU and valid registers, with
    // interrupts off.
    unsafe {
        // When we are idle and the tick is stopped, we have to touch the watchdog as we might
        // not schedule for a really long time. This happens on completely idle SMP systems
        // while waiting on the login prompt. We also increment the "start of idle" jiffy
        // stamp so the idle accounting adjustment we do when we go busy again does not
        // account too many ticks.
        if has(ts, STOPPED) {
            lupos_ts_touch_watchdog();
            // In case the current tick fired too early past its expected expiration, make
            // sure we don't bypass the next clock reprogramming to the same deadline.
            (*ts).next_tick = 0;
        }

        lupos_ts_account(regs);
    }
}

/// The tick. We rearm the timer until we get disabled by the idle code.
///
/// # Safety
///
/// `timer` must be the tick timer of this CPU; called with interrupts disabled.
#[no_mangle] // Keeps the name in /proc/timer_list.
unsafe extern "C" fn tick_nohz_handler(timer: *mut hrtimer) -> hrtimer_restart {
    // SAFETY: As the caller promises: the timer is in the tick state.
    unsafe {
        let ts: Sched = timer
            .byte_sub(core::mem::offset_of!(tick_sched, sched_timer))
            .cast();
        let regs = lupos_ts_irq_regs();
        let now = time();

        tick_sched_do_timer(ts, now);

        // Do not call when we are not in IRQ context and have no valid 'regs' pointer.
        if !regs.is_null() {
            tick_sched_handle(ts, regs);
        } else {
            (*ts).next_tick = 0;
        }

        // In dynticks mode, tick reprogram is deferred:
        // - to the idle task if in dynticks-idle
        // - to IRQ exit if in full-dynticks.
        if has(ts, STOPPED) {
            return NORESTART;
        }

        hrtimer_forward(timer, now, TICK_NSEC);
    }
    RESTART
}

/// CPUs that run user space without a tick.
#[cfg(CONFIG_NO_HZ_FULL)]
mod full {
    use super::*;
    use crate::warn::warn_on;

    const EBUSY: c_int = 16;
    /// The number of bits in `enum tick_dep_bits`.
    const NR_DEPENDENCIES: u32 = 6;

    #[allow(improper_ctypes)]
    extern "C" {
        static mut tick_nohz_full_running: bool;

        fn sched_task_on_rq(task: *mut task_struct) -> bool;

        // In tick-sched_helpers.c.
        fn lupos_ts_full_enabled() -> bool;
        fn lupos_ts_full_cpu(cpu: c_int) -> bool;
        fn lupos_ts_next_full_online(cpu: c_int) -> c_int;
        fn lupos_ts_kick_this();
        fn lupos_ts_kick(cpu: c_int);
        fn lupos_ts_in_hardirq() -> bool;
        fn lupos_ts_in_nmi() -> bool;
        fn lupos_ts_preempt_disable();
        fn lupos_ts_preempt_enable();
        fn lupos_ts_current() -> *mut task_struct;
        fn lupos_ts_task_cpu(task: *mut task_struct) -> c_int;
        fn lupos_ts_fetch_or(bits: c_int, mask: *mut atomic_t) -> c_int;
        fn lupos_ts_andnot(bits: c_int, mask: *mut atomic_t);
        fn lupos_ts_trace_enabled() -> bool;
        #[cfg(CONFIG_LOCKDEP)]
        fn lupos_ts_assert_siglock(task: *mut task_struct);
        fn lupos_ts_irq_work_works() -> bool;
        fn lupos_ts_no_irq_work();
        fn lupos_ts_clear_cpu(cpu: c_int) -> bool;
        fn lupos_ts_start_full() -> c_int;
    }

    static mut TICK_DEP_MASK: atomic_t = atomic_t { counter: 0 };

    pub(super) fn running() -> bool {
        // SAFETY: Reads one byte.
        unsafe { addr_of!(tick_nohz_full_running).read_volatile() }
    }

    fn set_running(on: bool) {
        // SAFETY: Writes one byte.
        unsafe { addr_of_mut!(tick_nohz_full_running).write_volatile(on) }
    }

    pub(super) fn enabled() -> bool {
        // SAFETY: Only tests flags.
        unsafe { lupos_ts_full_enabled() }
    }

    pub(super) fn is_full(cpu: c_int) -> bool {
        // SAFETY: The callers pass valid CPUs.
        unsafe { lupos_ts_full_cpu(cpu) }
    }

    unsafe fn read(mask: *const atomic_t) -> c_int {
        // SAFETY: The caller passes a valid mask.
        unsafe { addr_of!((*mask).counter).read_volatile() }
    }

    unsafe fn check_tick_dependency(mask: *const atomic_t) -> bool {
        // SAFETY: The caller passes a valid mask.
        unsafe {
            let val = read(mask);

            if !lupos_ts_trace_enabled() {
                return val != 0;
            }

            // Report the first one, in the order of `enum tick_dep_bits`.
            for bit in 0..NR_DEPENDENCIES {
                if val & (1 << bit) != 0 {
                    trace_stop(0, 1 << bit);
                    return true;
                }
            }
        }
        false
    }

    unsafe fn can_stop_full_tick(cpu: c_int, ts: Sched) -> bool {
        assert_irqs_disabled();

        // SAFETY: The current task and its signals stay.
        unsafe {
            if !lupos_ts_cpu_online(cpu) {
                return false;
            }
            let current = lupos_ts_current();

            !check_tick_dependency(addr_of!(TICK_DEP_MASK))
                && !check_tick_dependency(addr_of!((*ts).tick_dep_mask))
                && !check_tick_dependency(addr_of!((*current).tick_dep_mask))
                && !check_tick_dependency(addr_of!((*(*current).signal).tick_dep_mask))
        }
    }

    unsafe fn tick_nohz_full_stop_tick(ts: Sched, cpu: c_int) {
        // SAFETY: As the caller promises.
        unsafe {
            if tick_nohz_next_event(ts, cpu) != 0 {
                tick_nohz_stop_tick(ts, cpu);
            } else {
                tick_nohz_retain_tick(ts);
            }
        }
    }

    pub(super) unsafe fn __tick_nohz_full_update_tick(ts: Sched, now: i64) {
        let cpu = this_cpu();

        // SAFETY: The caller passes the tick state of this CPU, with interrupts off.
        unsafe {
            if can_stop_full_tick(cpu, ts) {
                tick_nohz_full_stop_tick(ts, cpu);
            } else if has(ts, STOPPED) {
                tick_nohz_restart_sched_tick(ts, now);
            }
        }
    }

    pub(super) unsafe fn tick_nohz_full_update_tick(ts: Sched) {
        // SAFETY: The caller passes the tick state of this CPU, with interrupts off.
        unsafe {
            if is_full(this_cpu()) && has(ts, NOHZ) {
                __tick_nohz_full_update_tick(ts, time());
            }
        }
    }

    /// The interrupt work of `tick_nohz_full_kick()`: interrupt exit does the rest.
    #[no_mangle]
    pub extern "C" fn lupos_ts_kick_func() {
        let ts = this_sched();

        if warn_on_once!(!is_full(this_cpu())) {
            return;
        }

        // SAFETY: The tick state of this CPU; interrupt work runs with interrupts off.
        unsafe {
            // Task-context flushes may not be followed by an IRQ exit.
            if !lupos_ts_in_hardirq() {
                if warn_on_once!(has(ts, INIDLE)) {
                    return;
                }
                tick_nohz_full_update_tick(ts);
            }
        }
    }

    /// Kick this CPU if it's full dynticks in order to force it to re-evaluate its dependency
    /// on the tick and restart it if necessary. This kick, unlike `tick_nohz_full_kick_cpu()`
    /// and `tick_nohz_full_kick_all()`, is NMI safe.
    fn tick_nohz_full_kick() {
        if is_full(this_cpu()) {
            // SAFETY: Queues this CPU's interrupt work.
            unsafe { lupos_ts_kick_this() }
        }
    }

    /// Kick the CPU if it's full dynticks in order to force it to re-evaluate its dependency
    /// on the tick and restart it if necessary.
    #[no_mangle]
    pub extern "C" fn tick_nohz_full_kick_cpu(cpu: c_int) {
        if is_full(cpu) {
            // SAFETY: A valid CPU.
            unsafe { lupos_ts_kick(cpu) }
        }
    }

    unsafe fn tick_nohz_kick_task(task: *mut task_struct) {
        // SAFETY: The caller passes a valid task.
        unsafe {
            // If the task is not running, run_posix_cpu_timers() has nothing to elapse, and an
            // IPI can then be optimized out.
            //
            // activate_task()                      STORE p->tick_dep_mask
            //   STORE p->on_rq
            // __schedule() (switch to task 'p')    smp_mb() (atomic_fetch_or())
            //   LOCK rq->lock                      LOAD p->on_rq
            //   smp_mb__after_spin_lock()
            //   tick_nohz_task_switch()
            //     LOAD p->tick_dep_mask
            //
            // XXX given a task picks up the dependency on schedule(), should we only care
            // about tasks that are currently on the CPU instead of all that are on the
            // runqueue?
            //
            // That is, does this want to be: task_on_cpu() / task_curr()?
            if !sched_task_on_rq(task) {
                return;
            }

            // If the task concurrently migrates to another CPU, we guarantee it sees the new
            // tick dependency upon schedule.
            //
            // set_task_cpu(p, cpu);
            //   STORE p->cpu = @cpu
            // __schedule() (switch to task 'p')
            //   LOCK rq->lock
            //   smp_mb__after_spin_lock()          STORE p->tick_dep_mask
            //   tick_nohz_task_switch()            smp_mb() (atomic_fetch_or())
            //      LOAD p->tick_dep_mask           LOAD p->cpu
            let cpu = lupos_ts_task_cpu(task);

            lupos_ts_preempt_disable();
            if lupos_ts_cpu_online(cpu) {
                tick_nohz_full_kick_cpu(cpu);
            }
            lupos_ts_preempt_enable();
        }
    }

    /// Kick all full dynticks CPUs in order to force these to re-evaluate their dependency on
    /// the tick and restart it if necessary.
    fn tick_nohz_full_kick_all() {
        if !running() {
            return;
        }

        // SAFETY: The leaf returns valid CPUs, and -1 at the end.
        unsafe {
            lupos_ts_preempt_disable();
            let mut cpu = lupos_ts_next_full_online(-1);

            while cpu >= 0 {
                tick_nohz_full_kick_cpu(cpu);
                cpu = lupos_ts_next_full_online(cpu);
            }
            lupos_ts_preempt_enable();
        }
    }

    /// Set a global tick dependency. Used by perf events that rely on freq and unstable
    /// clocks.
    #[no_mangle]
    pub extern "C" fn tick_nohz_dep_set(bit: c_uint) {
        // SAFETY: The mask lives as long as the kernel.
        if unsafe { lupos_ts_fetch_or(1 << bit, addr_of_mut!(TICK_DEP_MASK)) } == 0 {
            tick_nohz_full_kick_all();
        }
    }

    /// Clear a global tick dependency.
    #[no_mangle]
    pub extern "C" fn tick_nohz_dep_clear(bit: c_uint) {
        // SAFETY: The mask lives as long as the kernel.
        unsafe { lupos_ts_andnot(1 << bit, addr_of_mut!(TICK_DEP_MASK)) }
    }

    /// Set per-CPU tick dependency. Used by scheduler and perf events in order to manage
    /// event-throttling.
    ///
    /// # Safety
    ///
    /// `cpu` must be a possible CPU.
    #[no_mangle]
    pub unsafe extern "C" fn tick_nohz_dep_set_cpu(cpu: c_int, bit: c_uint) {
        // SAFETY: As the caller promises.
        unsafe {
            let ts = tick_get_tick_sched(cpu);

            if lupos_ts_fetch_or(1 << bit, addr_of_mut!((*ts).tick_dep_mask)) == 0 {
                lupos_ts_preempt_disable();
                // Perf needs local kick that is NMI safe.
                if cpu == this_cpu() {
                    tick_nohz_full_kick();
                } else if !warn_on_once!(lupos_ts_in_nmi()) {
                    // Remote IRQ work not NMI-safe.
                    tick_nohz_full_kick_cpu(cpu);
                }
                lupos_ts_preempt_enable();
            }
        }
    }

    /// Clear a per-CPU tick dependency.
    ///
    /// # Safety
    ///
    /// `cpu` must be a possible CPU.
    #[no_mangle]
    pub unsafe extern "C" fn tick_nohz_dep_clear_cpu(cpu: c_int, bit: c_uint) {
        // SAFETY: As the caller promises.
        unsafe {
            let ts = tick_get_tick_sched(cpu);

            lupos_ts_andnot(1 << bit, addr_of_mut!((*ts).tick_dep_mask));
        }
    }

    /// Set a per-task tick dependency. RCU needs this. Also posix CPU timers in order to
    /// elapse per task timers.
    ///
    /// # Safety
    ///
    /// `task` must be valid.
    #[no_mangle]
    pub unsafe extern "C" fn tick_nohz_dep_set_task(task: *mut task_struct, bit: c_uint) {
        // SAFETY: As the caller promises.
        unsafe {
            if lupos_ts_fetch_or(1 << bit, addr_of_mut!((*task).tick_dep_mask)) == 0 {
                tick_nohz_kick_task(task);
            }
        }
    }

    /// Clear a per-task tick dependency.
    ///
    /// # Safety
    ///
    /// `task` must be valid.
    #[no_mangle]
    pub unsafe extern "C" fn tick_nohz_dep_clear_task(task: *mut task_struct, bit: c_uint) {
        // SAFETY: As the caller promises.
        unsafe { lupos_ts_andnot(1 << bit, addr_of_mut!((*task).tick_dep_mask)) }
    }

    /// Set a per-taskgroup tick dependency. Posix CPU timers need this in order to elapse per
    /// process timers.
    ///
    /// # Safety
    ///
    /// `task` must be valid, and its `siglock` must be held.
    #[no_mangle]
    pub unsafe extern "C" fn tick_nohz_dep_set_signal(task: *mut task_struct, bit: c_uint) {
        // SAFETY: As the caller promises; the lock keeps the list of threads.
        unsafe {
            let sig = (*task).signal;

            if lupos_ts_fetch_or(1 << bit, addr_of_mut!((*sig).tick_dep_mask)) != 0 {
                return;
            }
            #[cfg(CONFIG_LOCKDEP)]
            lupos_ts_assert_siglock(task);

            let head = addr_of_mut!((*sig).thread_head);
            let mut entry = addr_of!((*head).next).read_volatile();

            while entry != head {
                tick_nohz_kick_task(
                    entry
                        .byte_sub(core::mem::offset_of!(task_struct, thread_node))
                        .cast(),
                );
                entry = addr_of!((*entry).next).read_volatile();
            }
        }
    }

    /// Clear a per-taskgroup tick dependency.
    ///
    /// # Safety
    ///
    /// `sig` must be valid.
    #[no_mangle]
    pub unsafe extern "C" fn tick_nohz_dep_clear_signal(sig: *mut signal_struct, bit: c_uint) {
        // SAFETY: As the caller promises.
        unsafe { lupos_ts_andnot(1 << bit, addr_of_mut!((*sig).tick_dep_mask)) }
    }

    /// Re-evaluate the need for the tick as we switch the current task. It might need the tick
    /// due to per task/process properties: perf events, posix CPU timers, ...
    #[no_mangle]
    pub extern "C" fn __tick_nohz_task_switch() {
        if !is_full(this_cpu()) {
            return;
        }

        // SAFETY: The tick state of this CPU, and the current task.
        unsafe {
            if has(this_sched(), STOPPED) {
                let current = lupos_ts_current();

                if read(addr_of!((*current).tick_dep_mask)) != 0
                    || read(addr_of!((*(*current).signal).tick_dep_mask)) != 0
                {
                    tick_nohz_full_kick();
                }
            }
        }
    }

    /// Whether `cpu` may go offline.
    #[no_mangle]
    pub extern "C" fn tick_nohz_cpu_hotpluggable(cpu: c_uint) -> bool {
        // The 'tick_do_timer_cpu' CPU handles housekeeping duty (unbound timers, workqueues,
        // timekeeping, ...) on behalf of full dynticks CPUs. It must remain online when nohz
        // full is enabled.
        !(running() && do_timer_cpu() as c_uint == cpu)
    }

    /// The hotplug callback.
    #[no_mangle]
    pub extern "C" fn lupos_ts_cpu_down(cpu: c_uint) -> c_int {
        if tick_nohz_cpu_hotpluggable(cpu) {
            0
        } else {
            -EBUSY
        }
    }

    /// Set up the CPUs of `nohz_full=`.
    #[no_mangle]
    #[link_section = ".init.text"]
    pub extern "C" fn tick_nohz_init() {
        if !running() {
            return;
        }

        // SAFETY: Called once, at boot.
        unsafe {
            // Full dynticks uses IRQ work to drive the tick rescheduling on safe locking
            // contexts. But then we need IRQ work to raise its own interrupts to avoid
            // circular dependency on the tick.
            if !lupos_ts_irq_work_works() {
                lupos_ts_no_irq_work();
                set_running(false);
                return;
            }

            if cfg!(CONFIG_PM_SLEEP_SMP) && !cfg!(CONFIG_PM_SLEEP_SMP_NONZERO_CPU) {
                // This CPU keeps the time, so it needs its tick.
                if lupos_ts_clear_cpu(this_cpu()) {
                    set_running(false);
                    return;
                }
            }

            warn_on!(lupos_ts_start_full() < 0);
        }
    }
}

#[cfg(CONFIG_NO_HZ_FULL)]
pub use full::*;

/// Kernels without `CONFIG_NO_HZ_FULL` always keep the tick of a busy CPU.
#[cfg(not(CONFIG_NO_HZ_FULL))]
mod full {
    use super::*;

    pub(super) fn enabled() -> bool {
        false
    }

    pub(super) fn is_full(_cpu: c_int) -> bool {
        false
    }

    pub(super) unsafe fn __tick_nohz_full_update_tick(_ts: Sched, _now: i64) {}

    pub(super) unsafe fn tick_nohz_full_update_tick(_ts: Sched) {}
}

/*
 * NOHZ - aka dynamic tick functionality
 */

/// Bit 0 is set once a CPU switched to NOHZ mode.
static TICK_NOHZ_ACTIVE: AtomicUsize = AtomicUsize::new(0);

/// Whether NOHZ mode is in use.
#[no_mangle]
pub extern "C" fn tick_nohz_is_active() -> bool {
    TICK_NOHZ_ACTIVE.load(Ordering::Relaxed) != 0
}

/// Whether the tick of this CPU is stopped.
#[no_mangle]
pub extern "C" fn tick_nohz_tick_stopped() -> bool {
    // SAFETY: The tick state of this CPU.
    unsafe { has(this_sched(), STOPPED) }
}

/// Whether the tick of `cpu` is stopped.
///
/// # Safety
///
/// `cpu` must be a possible CPU.
#[no_mangle]
pub unsafe extern "C" fn tick_nohz_tick_stopped_cpu(cpu: c_int) -> bool {
    // SAFETY: As the caller promises.
    unsafe { has(tick_get_tick_sched(cpu), STOPPED) }
}

/// Update jiffies when idle was interrupted. Called from interrupt entry when the CPU was
/// idle.
///
/// In case the sched_tick was stopped on this CPU, we have to check if jiffies must be
/// updated. Otherwise an interrupt handler could use a stale jiffy value. We do this
/// unconditionally on any CPU, as we don't know whether the CPU, which has the update task
/// assigned, is in a long sleep.
unsafe fn tick_nohz_update_jiffies(ts: Sched, now: i64) {
    // SAFETY: The caller passes the tick state of this CPU.
    unsafe {
        (*ts).idle_waketime = now;

        let flags = lupos_ts_irq_save();

        tick_do_update_jiffies64(now);
        lupos_ts_irq_restore(flags);

        lupos_ts_touch_watchdog();
    }
}

/// Simplified variant of `hrtimer_forward_now()`.
fn tick_forward_now(expires: i64, now: i64) -> i64 {
    let delta = now.wrapping_sub(expires);

    if delta < TICK_NSEC {
        return expires.wrapping_add(TICK_NSEC);
    }

    let expires = expires.wrapping_add(TICK_NSEC.wrapping_mul(delta / TICK_NSEC));

    if expires > now {
        return expires;
    }
    expires.wrapping_add(TICK_NSEC)
}

unsafe fn tick_nohz_forward_last_tick(ts: Sched, now: i64) {
    // SAFETY: The caller passes the tick state of this CPU.
    unsafe {
        if now >= (*ts).last_tick {
            (*ts).last_tick = tick_forward_now((*ts).last_tick, now);
        }
    }
}

unsafe fn tick_nohz_restart(ts: Sched, now: i64) {
    // SAFETY: The caller passes the tick state of this CPU, with interrupts off.
    unsafe {
        tick_nohz_forward_last_tick(ts, now);
        start_timer(ts, (*ts).last_tick);

        // Reset to make sure the next tick stop doesn't get fooled by past cached clock
        // deadline.
        (*ts).next_tick = 0;
    }
}

/// Read jiffies and the time when jiffies were updated last.
///
/// # Safety
///
/// `basej` must be valid for writes.
#[no_mangle]
pub unsafe extern "C" fn get_jiffies_update(basej: *mut usize) -> u64 {
    loop {
        // SAFETY: The sequence count protects the values; `basej` as the caller promises.
        unsafe {
            let seq = lupos_ts_jiffies_read_begin();
            let base = addr_of!(LAST_JIFFIES_UPDATE).read_volatile();
            let now = jiffies();

            if !lupos_ts_jiffies_read_retry(seq) {
                *basej = now;
                return base as u64;
            }
        }
    }
}

/// Return the clock monotonic based next event: 0 when it is a maximum of `TICK_NSEC` in the
/// future and the tick is not stopped yet.
unsafe fn tick_nohz_next_event(ts: Sched, cpu: c_int) -> i64 {
    // SAFETY: The caller passes the tick state of this CPU, with interrupts off.
    unsafe {
        let mut basejiff = 0;
        let basemono = get_jiffies_update(&mut basejiff);

        (*ts).last_jiffies = basejiff;
        (*ts).timer_expires_base = basemono;

        // Keep the periodic tick, when RCU or irq_work requests it. Aside of that, check
        // whether the local timer softirq is pending. If so, its a bad idea to call
        // get_next_timer_interrupt(), because there is an already expired timer, so it will
        // request immediate expiry, which rearms the hardware timer with a minimal delta,
        // which brings us back to this place immediately. Lather, rinse and repeat...
        let mut next_tick;

        if lupos_ts_needs_cpu() || lupos_ts_timers_pending() & TIMER_SOFTIRQ_MASK != 0 {
            next_tick = basemono.wrapping_add(TICK_NSEC as u64);
        } else {
            // Get the next pending timer. If high resolution timers are enabled this only
            // takes the timer wheel timers into account. If high resolution timers are
            // disabled this also looks at the next expiring hrtimer.
            next_tick = get_next_timer_interrupt(basejiff, basemono);
            (*ts).next_timer = next_tick;
        }

        // Make sure next_tick is never before basemono!
        if warn_on_once!(basemono > next_tick) {
            next_tick = basemono;
        }

        // If the tick is due in the next period, keep it ticking or force prod the timer.
        if next_tick - basemono <= TICK_NSEC as u64 {
            // We've not stopped the tick yet, and there's a timer in the next period, so no
            // point in stopping it either, bail.
            if !has(ts, STOPPED) {
                (*ts).timer_expires = 0;
                return 0;
            }
        }

        // If this CPU is the one which had the do_timer() duty last, we limit the sleep time
        // to the timekeeping 'max_deferment' value. Otherwise we can sleep as long as we want.
        let mut delta = timekeeping_max_deferment();
        let tick_cpu = do_timer_cpu();

        if tick_cpu != cpu && (tick_cpu != TICK_DO_TIMER_NONE || !has(ts, DO_TIMER_LAST)) {
            delta = KTIME_MAX as u64;
        }

        // Calculate the next expiry time.
        let expires = if delta < (KTIME_MAX as u64).wrapping_sub(basemono) {
            basemono.wrapping_add(delta)
        } else {
            KTIME_MAX as u64
        };

        (*ts).timer_expires = expires.min(next_tick);
        (*ts).timer_expires as i64
    }
}

unsafe fn tick_nohz_stop_tick(ts: Sched, cpu: c_int) {
    // SAFETY: The caller passes the tick state of this CPU, with interrupts off.
    unsafe {
        let basejiff = (*ts).last_jiffies;
        let basemono = (*ts).timer_expires_base;
        let mut timer_idle = has(ts, STOPPED);

        // Make sure we won't be trying to stop it twice in a row.
        (*ts).timer_expires_base = 0;

        // Now the tick should be stopped definitely - so the timer base needs to be marked
        // idle as well to not miss a newly queued timer.
        let mut expires = timer_base_try_to_set_idle(basejiff, basemono, &mut timer_idle);

        if expires > (*ts).timer_expires {
            // This path could only happen when the first timer was removed between calculating
            // the possible sleep length and now (when high resolution mode is not active,
            // timer could also be a hrtimer).
            //
            // We have to stick to the original calculated expiry value to not stop the tick
            // for too long with a shallow C-state (which was programmed by cpuidle because of
            // an early next expiration value).
            expires = (*ts).timer_expires;
        }

        // If the timer base is not idle, retain the not yet stopped tick.
        if !timer_idle {
            return;
        }

        // If this CPU is the one which updates jiffies, then give up the assignment and let it
        // be taken by the CPU which runs the tick timer next, which might be this CPU as well.
        // If we don't drop this here, the jiffies might be stale and do_timer() never gets
        // invoked. Keep track of the fact that it was the one which had the do_timer() duty
        // last.
        let tick_cpu = do_timer_cpu();

        if tick_cpu == cpu {
            set_do_timer_cpu(TICK_DO_TIMER_NONE);
            set(ts, DO_TIMER_LAST);
        } else if tick_cpu != TICK_DO_TIMER_NONE {
            clear(ts, DO_TIMER_LAST);
        }

        let expires = expires as i64;

        // Skip reprogram of event if it's not changed.
        if has(ts, STOPPED) && expires == (*ts).next_tick {
            // Sanity check: make sure clockevent is actually programmed.
            if expires == KTIME_MAX || (*ts).next_tick == timer_expires(ts) {
                return;
            }

            lupos_ts_warn_event(
                basemono,
                (*ts).next_tick,
                (*lupos_ts_this_event_device()).next_event,
                addr_of!((*ts).sched_timer),
            );
        }

        // tick_nohz_stop_tick() can be called several times before
        // tick_nohz_restart_sched_tick() is called. This happens when interrupts arrive which
        // do not cause a reschedule. In the first call we save the current tick time, so we
        // can restart the scheduler tick in tick_nohz_restart_sched_tick().
        if !has(ts, STOPPED) {
            calc_load_nohz_start();
            quiet_vmstat();

            (*ts).last_tick = timer_expires(ts);
            set(ts, STOPPED);
            trace_stop(1, 0);
        }

        (*ts).next_tick = expires;

        // If the expiration time == KTIME_MAX, then we simply stop the tick timer.
        if expires == KTIME_MAX {
            if has(ts, HIGHRES) {
                hrtimer_cancel(addr_of_mut!((*ts).sched_timer));
            } else {
                tick_program_event(KTIME_MAX, 1);
            }
            return;
        }

        start_timer(ts, expires);
    }
}

unsafe fn tick_nohz_retain_tick(ts: Sched) {
    // SAFETY: The caller passes the tick state of this CPU.
    unsafe { (*ts).timer_expires_base = 0 }
}

unsafe fn tick_nohz_restart_sched_tick(ts: Sched, now: i64) {
    // Update jiffies first.
    tick_do_update_jiffies64(now);

    // SAFETY: The caller passes the tick state of this CPU, with interrupts off.
    unsafe {
        // Clear the timer idle flag, so we avoid IPIs on remote queueing and the clock forward
        // checks in the enqueue path.
        timer_clear_idle();

        calc_load_nohz_stop();
        lupos_ts_touch_watchdog();

        // Cancel the scheduled timer and restore the tick.
        clear(ts, STOPPED);
        tick_nohz_restart(ts, now);
    }
}

/// A pending softirq outside an IRQ (or softirq disabled section) context should be waiting
/// for ksoftirqd to handle it. Therefore we shouldn't reach this code due to the
/// `need_resched()` early check in `can_stop_idle_tick()`.
///
/// However if we are between CPUHP_AP_SMPBOOT_THREADS and CPU_TEARDOWN_CPU on the `cpu_down()`
/// process, softirqs can still be raised while ksoftirqd is parked, triggering the code below,
/// since `wakep_softirqd()` is ignored.
fn report_idle_softirq() -> bool {
    static RATELIMIT: AtomicI32 = AtomicI32::new(0);

    // SAFETY: Reads the state of this CPU, and prints.
    unsafe {
        let mut pending = lupos_ts_softirq_pending();

        if pending == 0 {
            return false;
        }

        // Some softirqs claim to be safe against hotplug and ksoftirqd parking.
        if !lupos_ts_cpu_active(this_cpu()) {
            pending &= !SOFTIRQ_HOTPLUG_SAFE_MASK;
            if pending == 0 {
                return false;
            }
        }

        // On RT, softirq handling may be waiting on some lock.
        if lupos_ts_bh_blocked() {
            return false;
        }

        let count = RATELIMIT.load(Ordering::Relaxed);

        if count < 10 {
            lupos_ts_print_softirq(pending);
            RATELIMIT.store(count + 1, Ordering::Relaxed);
        }
    }
    true
}

unsafe fn can_stop_idle_tick(cpu: c_int, ts: Sched) -> bool {
    // SAFETY: The caller passes the tick state of this CPU, with interrupts off.
    unsafe {
        warn_on_once!(!lupos_ts_cpu_online(cpu));

        if !has(ts, NOHZ) || lupos_ts_need_resched() || report_idle_softirq() {
            return false;
        }
    }

    if full::enabled() {
        let tick_cpu = do_timer_cpu();

        // Keep the tick alive to guarantee timekeeping progression if there are full dynticks
        // CPUs around.
        if tick_cpu == cpu {
            return false;
        }

        // Should not happen for nohz-full.
        if warn_on_once!(tick_cpu == TICK_DO_TIMER_NONE) {
            return false;
        }
    }

    true
}

/// Stop the idle tick from the idle task when the next event is more than a tick into the
/// future.
#[no_mangle]
pub extern "C" fn tick_nohz_idle_stop_tick() {
    let ts = this_sched();
    let cpu = this_cpu();

    // SAFETY: The tick state of this CPU; the idle task has interrupts off.
    unsafe {
        // If tick_nohz_get_sleep_length() ran tick_nohz_next_event(), the tick timer
        // expiration time is known already.
        let expires = if (*ts).timer_expires_base != 0 {
            (*ts).timer_expires as i64
        } else if can_stop_idle_tick(cpu, ts) {
            tick_nohz_next_event(ts, cpu)
        } else {
            return;
        };

        (*ts).idle_calls = (*ts).idle_calls.wrapping_add(1);

        if expires > 0 {
            let was_stopped = has(ts, STOPPED);

            tick_nohz_stop_tick(ts, cpu);

            (*ts).idle_sleeps = (*ts).idle_sleeps.wrapping_add(1);
            (*ts).idle_expires = expires;

            if !was_stopped && has(ts, STOPPED) {
                kcpustat_dyntick_start((*ts).idle_entrytime as u64);
                nohz_balance_enter_idle(cpu);
            }
        } else {
            tick_nohz_retain_tick(ts);
        }
    }
}

/// Keep the idle tick.
#[no_mangle]
pub extern "C" fn tick_nohz_idle_retain_tick() {
    // SAFETY: The tick state of this CPU.
    unsafe { tick_nohz_retain_tick(this_sched()) }
}

unsafe fn tick_nohz_clock_sleep(ts: Sched) {
    // SAFETY: The caller passes the tick state of this CPU, with interrupts off.
    unsafe {
        set(ts, IDLE_ACTIVE);
        lupos_ts_clock_sleep();
    }
}

unsafe fn tick_nohz_clock_wakeup(ts: Sched) {
    // SAFETY: The caller passes the tick state of this CPU, with interrupts off.
    unsafe {
        if has(ts, IDLE_ACTIVE) {
            clear(ts, IDLE_ACTIVE);
            lupos_ts_clock_wakeup();
        }
    }
}

/// Prepare for entering idle on the current CPU. Called when we start the idle loop.
#[no_mangle]
pub extern "C" fn tick_nohz_idle_enter() {
    // SAFETY: The idle task, with interrupts on; it has its CPU for itself.
    unsafe {
        #[cfg(CONFIG_PROVE_LOCKING)]
        lupos_ts_assert_irqs(true);

        lupos_ts_irq_disable();

        let ts = this_sched();

        warn_on_once!((*ts).timer_expires_base != 0);
        set(ts, INIDLE);
        (*ts).idle_entrytime = time();
        tick_nohz_clock_sleep(ts);

        lupos_ts_irq_enable();
    }
}

/// Notify the tick about IRQ exit.
///
/// A timer may have been added/modified/deleted either by the current IRQ, or by another place
/// using this IRQ as a notification. This IRQ may have also updated the RCU callback list.
/// These events may require a re-evaluation of the next tick. Depending on the context:
///
/// 1) If the CPU is idle and no resched is pending, just proceed with idle time accounting. The
///    next tick will be re-evaluated on the next idle loop iteration.
///
/// 2) If the CPU is nohz_full:
///
///    2.1) If there is any tick dependency, restart the tick if stopped.
///
///    2.2) If there is no tick dependency, (re-)evaluate the next tick and stop/update it
///         accordingly.
#[no_mangle]
pub extern "C" fn tick_nohz_irq_exit() {
    let ts = this_sched();

    // SAFETY: The tick state of this CPU; interrupts are off.
    unsafe {
        if has(ts, INIDLE) {
            tick_nohz_clock_sleep(ts);
            (*ts).idle_entrytime = time();
            if has(ts, STOPPED) {
                kcpustat_irq_exit((*ts).idle_entrytime as u64);
            }
        } else {
            full::tick_nohz_full_update_tick(ts);
        }
    }
}

/// Check whether or not the tick handler has run.
#[no_mangle]
pub extern "C" fn tick_nohz_idle_got_tick() -> bool {
    let ts = this_sched();

    // SAFETY: The tick state of this CPU. Volatile because the tick interrupt writes it.
    unsafe {
        let got = addr_of_mut!((*ts).got_idle_tick);

        if got.read_volatile() != 0 {
            got.write_volatile(0);
            return true;
        }
    }
    false
}

/// Return the next expiration time for the hrtimer or the tick, whichever expires first. Note
/// that, if the tick has been stopped, it returns the next hrtimer.
///
/// Called from power state control code with interrupts disabled.
#[no_mangle]
pub extern "C" fn tick_nohz_get_next_hrtimer() -> i64 {
    // SAFETY: The device of this CPU.
    unsafe { (*lupos_ts_this_event_device()).next_event }
}

/// Return the expected length of the current sleep, and through `delta_next` the duration until
/// the next event if the tick cannot be stopped.
///
/// Called from power state control code with interrupts disabled.
///
/// The return value of this function and/or the value returned by it through the `delta_next`
/// pointer can be negative which must be taken into account by its callers.
///
/// # Safety
///
/// `delta_next` must be valid for writes.
#[no_mangle]
pub unsafe extern "C" fn tick_nohz_get_sleep_length(delta_next: *mut i64) -> i64 {
    let ts = this_sched();
    let cpu = this_cpu();

    // SAFETY: The tick state of this CPU, with interrupts off; `delta_next` as the caller
    // promises.
    unsafe {
        // The idle entry time is expected to be a sufficient approximation of the current time
        // at this point.
        let now = (*ts).idle_entrytime;

        warn_on_once!(!has(ts, INIDLE));

        *delta_next = (*lupos_ts_this_event_device()).next_event.wrapping_sub(now);

        if !can_stop_idle_tick(cpu, ts) {
            return *delta_next;
        }

        let next_event = tick_nohz_next_event(ts, cpu);

        if next_event == 0 {
            return *delta_next;
        }

        // If the next highres timer to expire is earlier than 'next_event', the idle governor
        // needs to know that.
        next_event
            .min(hrtimer_next_event_without(addr_of!((*ts).sched_timer)))
            .wrapping_sub(now)
    }
}

/// Return the current idle calls counter value for a particular CPU.
///
/// Called from the schedutil frequency scaling governor in scheduler context.
///
/// # Safety
///
/// `cpu` must be a possible CPU.
#[no_mangle]
pub unsafe extern "C" fn tick_nohz_get_idle_calls_cpu(cpu: c_int) -> usize {
    // SAFETY: As the caller promises. Volatile because that CPU may write it now.
    unsafe { addr_of!((*tick_get_tick_sched(cpu)).idle_calls).read_volatile() }
}

unsafe fn tick_nohz_dyntick_stop(ts: Sched, now: i64) {
    // SAFETY: The caller passes the tick state of this CPU, with interrupts off.
    unsafe {
        tick_nohz_forward_last_tick(ts, now);
        kcpustat_dyntick_stop(now as u64, (*ts).last_tick.wrapping_sub(TICK_NSEC) as u64);
    }
}

/// Restart the tick while the CPU stays idle.
#[no_mangle]
pub extern "C" fn tick_nohz_idle_restart_tick() {
    let ts = this_sched();

    // SAFETY: The tick state of this CPU; the idle task has interrupts off.
    unsafe {
        if has(ts, STOPPED) {
            // Update entrytime here in case the tick restart is due to temporary polling on
            // forced broadcast. The tick may be stopped again later within the same idle trip.
            // The idle_entrytime was updated recently but make sure no tiny amount of idle time
            // is accounted twice.
            let now = time();

            (*ts).idle_entrytime = now;
            tick_nohz_dyntick_stop(ts, now);
            tick_nohz_restart_sched_tick(ts, now);
        }
    }
}

unsafe fn tick_nohz_idle_update_tick(ts: Sched, now: i64) {
    // SAFETY: The caller passes the tick state of this CPU, with interrupts off.
    unsafe {
        if full::is_full(this_cpu()) {
            full::__tick_nohz_full_update_tick(ts, now);
        } else {
            tick_nohz_restart_sched_tick(ts, now);
        }
    }
}

/// Update the tick upon idle task exit.
///
/// When the idle task exits, update the tick depending on the following situations:
///
/// 1) If the CPU is not in nohz_full mode (most cases), then restart the tick.
///
/// 2) If the CPU is in nohz_full mode (corner case):
///
///   2.1) If the tick can be kept stopped (no tick dependencies) then re-evaluate the next tick
///        and try to keep it stopped as long as possible.
///
///   2.2) If the tick has dependencies, restart the tick.
#[no_mangle]
pub extern "C" fn tick_nohz_idle_exit() {
    let ts = this_sched();

    // SAFETY: The tick state of this CPU; the idle task has its CPU for itself.
    unsafe {
        lupos_ts_irq_disable();

        warn_on_once!(!has(ts, INIDLE));
        warn_on_once!((*ts).timer_expires_base != 0);

        clear(ts, INIDLE);
        tick_nohz_clock_wakeup(ts);

        if has(ts, STOPPED) {
            let now = time();

            tick_nohz_dyntick_stop(ts, now);
            tick_nohz_idle_update_tick(ts, now);
        }

        lupos_ts_irq_enable();
    }
}

/// In low-resolution mode, the tick handler must be implemented directly at the clockevent
/// level. hrtimer can't be used instead, because its infrastructure actually relies on the tick
/// itself as a backend in low-resolution mode (see `hrtimer_run_queues()`).
///
/// # Safety
///
/// `dev` must be the device of this CPU; called with interrupts disabled.
#[no_mangle] // Keeps the name in /proc/timer_list.
unsafe extern "C" fn tick_nohz_lowres_handler(dev: Device) {
    let ts = this_sched();

    // SAFETY: As the caller promises.
    unsafe {
        (*dev).next_event = KTIME_MAX;
        (*dev).next_event_forced = 0;

        if tick_nohz_handler(addr_of_mut!((*ts).sched_timer)) == RESTART {
            tick_program_event(timer_expires(ts), 1);
        }
    }
}

unsafe fn tick_nohz_activate(ts: Sched) {
    // SAFETY: The caller passes the tick state of this CPU, with interrupts off.
    unsafe {
        if !tick_nohz_enabled {
            return;
        }
        set(ts, NOHZ);
        // One update is enough.
        if TICK_NOHZ_ACTIVE.fetch_or(1, Ordering::SeqCst) & 1 == 0 {
            timers_update_nohz();
        }
    }
}

/// Switch to NOHZ mode.
fn tick_nohz_switch_to_nohz() {
    // SAFETY: Called with interrupts disabled.
    unsafe {
        if !tick_nohz_enabled {
            return;
        }

        if tick_switch_to_oneshot(tick_nohz_lowres_handler) != 0 {
            return;
        }
    }

    // Recycle the hrtimer in the tick state, so we can share the highres code.
    tick_setup_sched_timer(false);
}

fn tick_nohz_irq_enter() {
    let ts = this_sched();

    // SAFETY: The tick state of this CPU; interrupts are off.
    unsafe {
        tick_nohz_clock_wakeup(ts);

        if !has(ts, STOPPED) {
            return;
        }

        let now = time();

        kcpustat_irq_enter(now as u64);

        // If all CPUs are idle we may need to update a stale jiffies value. Note nohz_full is a
        // special case: a timekeeper is guaranteed to stay alive but it might be busy looping
        // with interrupts disabled in some rare case (typically stop machine). So we must make
        // sure we have a last resort.
        tick_nohz_update_jiffies(ts, now);
    }
}

/// Called from `irq_enter()` to notify about the possible interruption of idle().
#[no_mangle]
pub extern "C" fn tick_irq_enter() {
    #[cfg(CONFIG_GENERIC_CLOCKEVENTS_BROADCAST)]
    // SAFETY: Interrupts are off.
    unsafe {
        tick_check_oneshot_broadcast_this_cpu();
    }
    tick_nohz_irq_enter();
}

/// Set up the tick emulation timer: an hrtimer if `highres`, or else the device itself.
#[no_mangle]
pub extern "C" fn tick_setup_sched_timer(highres: bool) {
    let ts = this_sched();

    // SAFETY: The tick state of this CPU; interrupts are off.
    unsafe {
        let timer = addr_of_mut!((*ts).sched_timer);

        // Emulate tick processing via per-CPU hrtimers.
        hrtimer_setup(timer, tick_nohz_handler, CLOCK_MONOTONIC, MODE_ABS_HARD);

        if highres {
            set(ts, HIGHRES);
        }

        // Get the next period (per-CPU).
        let mut expires = tick_init_jiffy_update();

        // Offset the tick to avert 'jiffies_lock' contention.
        if lupos_ts_skew_tick != 0 {
            let offset = (TICK_NSEC as u64 >> 1) / u64::from(lupos_ts_num_possible());

            expires = expires.wrapping_add(offset.wrapping_mul(this_cpu() as u64) as i64);
        }
        set_timer_expires(ts, expires);

        hrtimer_forward(timer, hrtimer_cb_get_time(timer), TICK_NSEC);
        if highres {
            // hrtimer_start_expires()
            let soft = (*timer)._softexpires;
            let delta = timer_expires(ts).wrapping_sub(soft);

            hrtimer_start_range_ns(timer, soft, delta as u64, MODE_ABS_PINNED_HARD);
        } else {
            tick_program_event(timer_expires(ts), 1);
        }
        tick_nohz_activate(ts);
    }
}

/// Shut down the tick and make sure the CPU won't try to retake the timekeeping duty before
/// disabling IRQs in idle for the last time.
///
/// # Safety
///
/// `cpu` must be the dying CPU.
#[no_mangle]
pub unsafe extern "C" fn tick_sched_timer_dying(cpu: c_int) {
    // SAFETY: As the caller promises: nothing else uses the state now.
    unsafe {
        let ts = tick_get_tick_sched(cpu);

        // This must happen before hrtimers are migrated!
        if has(ts, HIGHRES) {
            hrtimer_cancel(addr_of_mut!((*ts).sched_timer));
        }

        let idle_calls = (*ts).idle_calls;
        let idle_sleeps = (*ts).idle_sleeps;

        ts.write_bytes(0, 1);
        (*ts).idle_calls = idle_calls;
        (*ts).idle_sleeps = idle_sleeps;
    }
}

/// Bit 0 says that a clock source or clock event device changed.
unsafe fn check_clocks(ts: Sched) -> &'static AtomicUsize {
    // SAFETY: The caller passes the tick state of a CPU, which lives as long as the kernel.
    unsafe { AtomicUsize::from_ptr(addr_of_mut!((*ts).check_clocks)) }
}

/// Async notification about clocksource changes.
#[no_mangle]
pub extern "C" fn tick_clock_notify() {
    // SAFETY: The leaf returns possible CPUs, and -1 at the end.
    unsafe {
        let mut cpu = lupos_ts_next_possible(-1);

        while cpu >= 0 {
            check_clocks(tick_get_tick_sched(cpu)).fetch_or(1, Ordering::Relaxed);
            cpu = lupos_ts_next_possible(cpu);
        }
    }
}

/// Async notification about clock event changes.
#[no_mangle]
pub extern "C" fn tick_oneshot_notify() {
    // SAFETY: The tick state of this CPU.
    unsafe {
        check_clocks(this_sched()).fetch_or(1, Ordering::Relaxed);
    }
}

/// Check if a change happened, which makes oneshot possible.
///
/// Called cyclically from the hrtimer softirq (driven by the timer softirq). `allow_nohz`
/// signals that we can switch into low-res NOHZ mode, because high resolution timers are
/// disabled (either compile or runtime). Called with interrupts disabled.
#[no_mangle]
pub extern "C" fn tick_check_oneshot_change(allow_nohz: c_int) -> c_int {
    let ts = this_sched();

    // SAFETY: The tick state of this CPU; interrupts are off.
    unsafe {
        let clocks = check_clocks(ts);

        // This runs in every tick, so look before the atomic operation.
        if clocks.load(Ordering::Relaxed) & 1 == 0
            || clocks.fetch_and(!1, Ordering::SeqCst) & 1 == 0
        {
            return 0;
        }

        if has(ts, NOHZ) || timekeeping_valid_for_hres() == 0 || tick_is_oneshot_available() == 0 {
            return 0;
        }
    }

    if allow_nohz == 0 {
        return 1;
    }

    tick_nohz_switch_to_nohz();
    0
}
