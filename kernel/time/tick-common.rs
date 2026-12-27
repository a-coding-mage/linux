// SPDX-License-Identifier: GPL-2.0
/*
 * This file contains the base functions to manage periodic tick
 * related events.
 *
 * Copyright(C) 2005-2006, Linutronix GmbH, Thomas Gleixner <tglx@kernel.org>
 * Copyright(C) 2005-2007, Red Hat, Inc., Ingo Molnar
 * Copyright(C) 2006-2007, Timesys Corp., Thomas Gleixner
 */
use core::ffi::{c_int, c_uint};
use core::ptr::{addr_of, addr_of_mut, null_mut};

use crate::layout::{clock_event_device, cpumask, module, tick_device};
#[cfg(CONFIG_HOTPLUG_CPU)]
use crate::warn::warn_on_once;

#[cfg(CONFIG_NO_HZ_FULL)]
const NO_CPU: c_int = -1;
const TICK_DO_TIMER_BOOT: c_int = -2;
const TICK_NSEC: i64 = {
    // As in C: NSEC_PER_SEC divided by HZ, rounded.
    let hz = kernel::bindings::CONFIG_HZ as i64;
    (1_000_000_000 + hz / 2) / hz
};

const FEAT_PERIODIC: c_uint = 0x000001;
const FEAT_ONESHOT: c_uint = 0x000002;
const FEAT_C3STOP: c_uint = 0x000008;
const FEAT_DUMMY: c_uint = 0x000010;

const STATE_PERIODIC: c_uint = 2;
const STATE_ONESHOT: c_uint = 3;

const TICKDEV_MODE_PERIODIC: c_uint = 0;

const CPU_PROFILING: c_int = 1;

type Handler = Option<unsafe extern "C" fn(*mut clock_event_device)>;

#[allow(improper_ctypes)]
extern "C" {
    fn ktime_get() -> i64;
    fn do_timer(ticks: usize);
    fn update_wall_time();
    fn update_process_times(user: c_int);
    fn profile_tick(kind: c_int);
    fn timekeeping_valid_for_hres() -> c_int;
    fn irq_can_set_affinity(irq: c_uint) -> c_int;
    fn irq_set_affinity(irq: c_uint, mask: *const cpumask) -> c_int;
    fn hrtimers_resume_local();
    fn tick_oneshot_notify();
    #[cfg(CONFIG_GENERIC_CLOCKEVENTS_BROADCAST)]
    fn tick_broadcast_init();
    #[cfg(CONFIG_NO_HZ_FULL)]
    fn tick_nohz_init();
    #[cfg(CONFIG_HOTPLUG_CPU)]
    fn tick_offline_cpu(cpu: c_uint);

    // In clockevents.c and tick-oneshot.c.
    fn clockevents_switch_state(dev: *mut clock_event_device, state: c_uint);
    fn clockevents_program_event(dev: *mut clock_event_device, expires: i64, force: bool) -> c_int;
    fn clockevents_exchange_device(old: *mut clock_event_device, new: *mut clock_event_device);
    fn clockevents_shutdown(dev: *mut clock_event_device);
    fn clockevents_tick_resume(dev: *mut clock_event_device) -> c_int;
    fn clockevents_handle_noop(dev: *mut clock_event_device);
    fn tick_oneshot_mode_active() -> c_int;
    fn tick_resume_oneshot();
    fn tick_setup_oneshot(newdev: *mut clock_event_device, handler: Handler, next_event: i64);

    // In tick-common_helpers.c.
    fn lupos_tick_this_device() -> *mut tick_device;
    fn lupos_tick_device(cpu: c_int) -> *mut tick_device;
    fn lupos_tick_smp_processor_id() -> c_int;
    fn lupos_tick_jiffies_lock();
    fn lupos_tick_jiffies_unlock();
    fn lupos_tick_read_begin() -> c_uint;
    fn lupos_tick_read_retry(seq: c_uint) -> bool;
    fn lupos_tick_user_mode() -> c_int;
    fn lupos_tick_cpumask_of(cpu: c_int) -> *const cpumask;
    fn lupos_tick_cpumask_equal(a: *const cpumask, b: *const cpumask) -> bool;
    fn lupos_tick_cpumask_test(cpu: c_int, mask: *const cpumask) -> bool;
    fn lupos_tick_try_module_get(module: *mut module) -> bool;
    fn lupos_tick_oneshot_available() -> bool;
    fn lupos_tick_oneshot_active() -> bool;
    fn lupos_tick_oneshot_control(state: c_uint) -> c_int;
    fn lupos_tick_set_handler(dev: *mut clock_event_device, broadcast: c_int);
    fn lupos_tick_uses_broadcast(dev: *mut clock_event_device, cpu: c_int) -> bool;
    fn lupos_tick_is_broadcast(dev: *mut clock_event_device) -> bool;
    fn lupos_tick_install_broadcast(dev: *mut clock_event_device, cpu: c_int);
    fn lupos_tick_suspend_broadcast();
    fn lupos_tick_resume_broadcast();
    fn lupos_tick_resume_check_broadcast() -> bool;
    #[cfg(CONFIG_NO_HZ_FULL)]
    fn lupos_tick_nohz_full_cpu(cpu: c_int) -> bool;
    #[cfg(CONFIG_HOTPLUG_CPU)]
    fn lupos_tick_first_online() -> c_int;
    #[cfg(CONFIG_HOTPLUG_CPU)]
    fn lupos_tick_sched_timer_dying(cpu: c_uint);
}

/// Tick next event: keeps track of the tick time.
///
/// It's updated by the CPU which handles the tick and protected by jiffies_lock. There is no
/// requirement to write hold the jiffies seqcount for it.
#[no_mangle]
pub static mut tick_next_period: i64 = 0;

/// A timer core internal variable which holds the CPU NR which is responsible for calling
/// do_timer(), i.e. the timekeeping stuff.
///
/// This variable has two functions:
///
/// 1) Prevent a thundering herd issue of a gazillion of CPUs trying to grab the timekeeping lock
///    all at once. Only the CPU which is assigned to do the update is handling it.
///
/// 2) Hand off the duty in the NOHZ idle case by setting the value to TICK_DO_TIMER_NONE, i.e. a
///    non existing CPU. So the next cpu which looks at it will take over and keep the time keeping
///    alive. The handover procedure also covers cpu hotplug.
#[no_mangle]
#[link_section = ".data..read_mostly"]
pub static mut tick_do_timer_cpu: c_int = TICK_DO_TIMER_BOOT;

/// The boot CPU that temporarily owns `tick_do_timer_cpu`, or -1.
///
/// It should be taken over by an eligible secondary when one comes online.
#[cfg(CONFIG_NO_HZ_FULL)]
#[link_section = ".data..read_mostly"]
static mut TICK_DO_TIMER_BOOT_CPU: c_int = NO_CPU;

fn timer_cpu() -> c_int {
    // SAFETY: Reads one aligned word, like READ_ONCE().
    unsafe { addr_of!(tick_do_timer_cpu).read_volatile() }
}

fn set_timer_cpu(cpu: c_int) {
    // SAFETY: Writes one aligned word, like WRITE_ONCE().
    unsafe { addr_of_mut!(tick_do_timer_cpu).write_volatile(cpu) }
}

/// The tick device of a CPU. Debugging: see timer_list.c.
///
/// # Safety
///
/// `cpu` must be a possible CPU.
#[no_mangle]
pub unsafe extern "C" fn tick_get_device(cpu: c_int) -> *mut tick_device {
    // SAFETY: As the caller promises.
    unsafe { lupos_tick_device(cpu) }
}

/// Check for a oneshot capable event device.
///
/// # Safety
///
/// Must be called with preemption disabled.
#[no_mangle]
pub unsafe extern "C" fn tick_is_oneshot_available() -> c_int {
    // SAFETY: As the caller promises.
    unsafe {
        let dev = (*lupos_tick_this_device()).evtdev;

        if dev.is_null() || (*dev).features & FEAT_ONESHOT == 0 {
            return 0;
        }
        if (*dev).features & FEAT_C3STOP == 0 {
            return 1;
        }
        c_int::from(lupos_tick_oneshot_available())
    }
}

/// Periodic tick.
unsafe fn tick_periodic(cpu: c_int) {
    // SAFETY: Called from the tick interrupt; `tick_next_period` is protected by the lock.
    unsafe {
        if timer_cpu() == cpu {
            lupos_tick_jiffies_lock();

            // Keep track of the next tick event.
            tick_next_period = tick_next_period.wrapping_add(TICK_NSEC);

            do_timer(1);
            lupos_tick_jiffies_unlock();
            update_wall_time();
        }

        update_process_times(lupos_tick_user_mode());
        profile_tick(CPU_PROFILING);
    }
}

/// Event handler for periodic ticks.
///
/// # Safety
///
/// `dev` must be the tick device of this CPU. Must be called with interrupts disabled.
#[no_mangle]
pub unsafe extern "C" fn tick_handle_periodic(dev: *mut clock_event_device) {
    // SAFETY: As the caller promises.
    unsafe {
        let cpu = lupos_tick_smp_processor_id();
        let mut next = (*dev).next_event;

        (*dev).next_event_forced = 0;
        tick_periodic(cpu);

        // The cpu might have transitioned to HIGHRES or NOHZ mode via update_process_times() ->
        // run_local_timers() -> hrtimer_run_queues().
        let this: unsafe extern "C" fn(*mut clock_event_device) = tick_handle_periodic;
        if (*dev).event_handler.map_or(0, |handler| handler as usize) != this as usize {
            return;
        }

        if (*dev).state_use_accessors as c_uint != STATE_ONESHOT {
            return;
        }
        loop {
            // Setup the next period for devices, which do not have periodic mode.
            next = next.wrapping_add(TICK_NSEC);

            if clockevents_program_event(dev, next, false) == 0 {
                return;
            }
            // Have to be careful here. If we're in oneshot mode, before we call tick_periodic() in
            // a loop, we need to be sure we're using a real hardware clocksource. Otherwise we
            // could get trapped in an infinite loop, as the tick_periodic() increments jiffies,
            // which then will increment time, possibly causing the loop to trigger again and
            // again.
            if timekeeping_valid_for_hres() != 0 {
                tick_periodic(cpu);
            }
        }
    }
}

/// Set up the device for a periodic tick.
///
/// # Safety
///
/// `dev` must be a valid device. Must be called with interrupts disabled.
#[no_mangle]
pub unsafe extern "C" fn tick_setup_periodic(dev: *mut clock_event_device, broadcast: c_int) {
    // SAFETY: As the caller promises.
    unsafe {
        lupos_tick_set_handler(dev, broadcast);

        // Broadcast setup?
        if (*dev).features & FEAT_DUMMY != 0 {
            return;
        }

        if (*dev).features & FEAT_PERIODIC != 0 && !lupos_tick_oneshot_active() {
            clockevents_switch_state(dev, STATE_PERIODIC);
            return;
        }

        let mut next;
        loop {
            let seq = lupos_tick_read_begin();
            next = addr_of!(tick_next_period).read_volatile();
            if !lupos_tick_read_retry(seq) {
                break;
            }
        }

        clockevents_switch_state(dev, STATE_ONESHOT);

        while clockevents_program_event(dev, next, false) != 0 {
            next = next.wrapping_add(TICK_NSEC);
        }
    }
}

/// Set up the tick device.
unsafe fn tick_setup_device(
    td: *mut tick_device,
    newdev: *mut clock_event_device,
    cpu: c_int,
    cpumask: *const cpumask,
) {
    let mut handler: Handler = None;
    let mut next_event = 0;

    // SAFETY: The caller holds `clockevents_lock`, and `td` is the tick device of this CPU.
    unsafe {
        let old = (*td).evtdev;

        // First device setup?
        if old.is_null() {
            // If no cpu took the do_timer update, assign it to this cpu.
            if timer_cpu() == TICK_DO_TIMER_BOOT {
                set_timer_cpu(cpu);
                tick_next_period = ktime_get();
                // The boot CPU may be nohz_full, in which case the first housekeeping secondary
                // will take do_timer() from it.
                #[cfg(CONFIG_NO_HZ_FULL)]
                if lupos_tick_nohz_full_cpu(cpu) {
                    TICK_DO_TIMER_BOOT_CPU = cpu;
                }
            } else {
                #[cfg(CONFIG_NO_HZ_FULL)]
                if TICK_DO_TIMER_BOOT_CPU != NO_CPU && !lupos_tick_nohz_full_cpu(cpu) {
                    TICK_DO_TIMER_BOOT_CPU = NO_CPU;
                    // The boot CPU will stay in periodic (NOHZ disabled) mode until
                    // clocksource_done_booting() called after smp_init() selects a high resolution
                    // clocksource and timekeeping_notify() kicks the NOHZ stuff alive.
                    //
                    // So this write can only race with the read in tick_periodic() but this race
                    // is harmless.
                    set_timer_cpu(cpu);
                }
            }

            // Startup in periodic mode first.
            (*td).mode = TICKDEV_MODE_PERIODIC;
        } else {
            handler = (*old).event_handler;
            next_event = (*old).next_event;
            (*old).event_handler = Some(clockevents_handle_noop);
        }

        (*td).evtdev = newdev;

        // When the device is not per cpu, pin the interrupt to the current cpu.
        if !lupos_tick_cpumask_equal((*newdev).cpumask, cpumask) {
            irq_set_affinity((*newdev).irq as c_uint, cpumask);
        }

        // When global broadcasting is active, check if the current device is registered as a
        // placeholder for broadcast mode. This allows us to handle this x86 misfeature in a
        // generic way. This function also returns true when we keep the current active broadcast
        // state for this CPU.
        if lupos_tick_uses_broadcast(newdev, cpu) {
            return;
        }

        if (*td).mode == TICKDEV_MODE_PERIODIC {
            tick_setup_periodic(newdev, 0);
        } else {
            tick_setup_oneshot(newdev, handler, next_event);
        }
    }
}

/// Exchange the tick device of this CPU for `curdev` and set it up.
unsafe fn install(curdev: *mut clock_event_device, newdev: *mut clock_event_device) {
    // SAFETY: The caller holds `clockevents_lock` with interrupts disabled.
    unsafe {
        let td = lupos_tick_this_device();
        let cpu = lupos_tick_smp_processor_id();

        clockevents_exchange_device(curdev, newdev);
        tick_setup_device(td, newdev, cpu, lupos_tick_cpumask_of(cpu));
        if (*newdev).features & FEAT_ONESHOT != 0 {
            tick_oneshot_notify();
        }
    }
}

/// Replace the tick device of this CPU.
///
/// # Safety
///
/// Must be called with `clockevents_lock` held and interrupts disabled.
#[no_mangle]
pub unsafe extern "C" fn tick_install_replacement(newdev: *mut clock_event_device) {
    // SAFETY: As the caller promises.
    unsafe { install((*lupos_tick_this_device()).evtdev, newdev) };
}

unsafe fn check_percpu(
    curdev: *mut clock_event_device,
    newdev: *mut clock_event_device,
    cpu: c_int,
) -> bool {
    // SAFETY: The caller passes valid devices; `curdev` can be NULL.
    unsafe {
        let this = lupos_tick_cpumask_of(cpu);

        if !lupos_tick_cpumask_test(cpu, (*newdev).cpumask) {
            return false;
        }
        if lupos_tick_cpumask_equal((*newdev).cpumask, this) {
            return true;
        }
        // Check if irq affinity can be set.
        if (*newdev).irq >= 0 && irq_can_set_affinity((*newdev).irq as c_uint) == 0 {
            return false;
        }
        // Prefer an existing cpu local device.
        curdev.is_null() || !lupos_tick_cpumask_equal((*curdev).cpumask, this)
    }
}

unsafe fn check_preferred(
    curdev: *mut clock_event_device,
    newdev: *mut clock_event_device,
) -> bool {
    // SAFETY: The caller passes valid devices; `curdev` can be NULL.
    unsafe {
        // Prefer oneshot capable device.
        if (*newdev).features & FEAT_ONESHOT == 0
            && ((!curdev.is_null() && (*curdev).features & FEAT_ONESHOT != 0)
                || tick_oneshot_mode_active() != 0)
        {
            return false;
        }

        // Use the higher rated one, but prefer a CPU local device with a lower rating than a
        // non-CPU local device.
        curdev.is_null()
            || (*newdev).rating > (*curdev).rating
            || !lupos_tick_cpumask_equal((*curdev).cpumask, (*newdev).cpumask)
    }
}

/// Check whether the new device is a better fit than `curdev`, which can be NULL.
///
/// # Safety
///
/// Must be called with `clockevents_lock` held and interrupts disabled.
#[no_mangle]
pub unsafe extern "C" fn tick_check_replacement(
    curdev: *mut clock_event_device,
    newdev: *mut clock_event_device,
) -> bool {
    // SAFETY: As the caller promises.
    unsafe {
        check_percpu(curdev, newdev, lupos_tick_smp_processor_id())
            && check_preferred(curdev, newdev)
    }
}

/// Check, if the new registered device should be used.
///
/// # Safety
///
/// Must be called with `clockevents_lock` held and interrupts disabled.
#[no_mangle]
pub unsafe extern "C" fn tick_check_new_device(newdev: *mut clock_event_device) {
    // SAFETY: As the caller promises.
    unsafe {
        let mut curdev = (*lupos_tick_this_device()).evtdev;

        if !tick_check_replacement(curdev, newdev) {
            // Can the new device be used as a broadcast device?
            lupos_tick_install_broadcast(newdev, lupos_tick_smp_processor_id());
            return;
        }

        if !lupos_tick_try_module_get((*newdev).owner) {
            return;
        }

        // Replace the eventually existing device by the new device. If the current device is the
        // broadcast device, do not give it back to the clockevents layer!
        if lupos_tick_is_broadcast(curdev) {
            clockevents_shutdown(curdev);
            curdev = null_mut();
        }
        install(curdev, newdev);
    }
}

/// Enter or exit broadcast oneshot mode: the system enters or leaves a state, where affected
/// devices might stop.
///
/// Returns 0 on success, `-EBUSY` if the cpu is used to broadcast wakeups.
///
/// # Safety
///
/// Must be called with interrupts disabled, so clockevents_lock is not required here because the
/// local clock event device cannot go away under us.
#[no_mangle]
pub unsafe extern "C" fn tick_broadcast_oneshot_control(state: c_uint) -> c_int {
    // SAFETY: As the caller promises.
    unsafe {
        if (*(*lupos_tick_this_device()).evtdev).features & FEAT_C3STOP == 0 {
            return 0;
        }

        lupos_tick_oneshot_control(state)
    }
}

/// Check that a CPU that goes away has given up the timekeeping.
#[cfg(CONFIG_HOTPLUG_CPU)]
#[no_mangle]
pub extern "C" fn tick_assert_timekeeping_handover() {
    // SAFETY: Called by the dying CPU, which can not migrate.
    let cpu = unsafe { lupos_tick_smp_processor_id() };

    warn_on_once!(timer_cpu() == cpu);
}

/// Stop the tick and transfer the timekeeping job away from a dying cpu.
///
/// # Safety
///
/// Must be called by the dying CPU in stop machine.
#[cfg(CONFIG_HOTPLUG_CPU)]
#[no_mangle]
pub unsafe extern "C" fn tick_cpu_dying(dying_cpu: c_uint) -> c_int {
    // SAFETY: As the caller promises.
    unsafe {
        // If the current CPU is the timekeeper, it's the only one that can safely hand over its
        // duty. Also all online CPUs are in stop machine, guaranteed not to be idle, therefore
        // there is no concurrency and it's safe to pick any online successor.
        if timer_cpu() == dying_cpu as c_int {
            set_timer_cpu(lupos_tick_first_online());
        }

        // Make sure the CPU won't try to retake the timekeeping duty.
        lupos_tick_sched_timer_dying(dying_cpu);

        // Remove CPU from timer broadcasting.
        tick_offline_cpu(dying_cpu);
    }
    0
}

/// Shut down an event device on the outgoing CPU.
///
/// # Safety
///
/// Must be called by the dying CPU during teardown, with clockevents_lock held and interrupts
/// disabled.
#[cfg(CONFIG_HOTPLUG_CPU)]
#[no_mangle]
pub unsafe extern "C" fn tick_shutdown() {
    // SAFETY: As the caller promises.
    unsafe {
        let td = lupos_tick_this_device();
        let dev = (*td).evtdev;

        (*td).mode = TICKDEV_MODE_PERIODIC;
        if !dev.is_null() {
            clockevents_exchange_device(dev, null_mut());
            (*dev).event_handler = Some(clockevents_handle_noop);
            (*td).evtdev = null_mut();
        }
    }
}

/// Suspend the local tick device.
///
/// # Safety
///
/// Must be called from the local cpu for freeze with interrupts disabled. No locks required.
/// Nothing can change the per cpu device.
#[no_mangle]
pub unsafe extern "C" fn tick_suspend_local() {
    // SAFETY: As the caller promises.
    unsafe { clockevents_shutdown((*lupos_tick_this_device()).evtdev) };
}

/// Resume the local tick device.
///
/// # Safety
///
/// Must be called from the local CPU for unfreeze or XEN resume magic. No locks required. Nothing
/// can change the per cpu device.
#[no_mangle]
pub unsafe extern "C" fn tick_resume_local() {
    // SAFETY: As the caller promises.
    unsafe {
        let td = lupos_tick_this_device();
        let broadcast = lupos_tick_resume_check_broadcast();

        clockevents_tick_resume((*td).evtdev);
        if !broadcast {
            if (*td).mode == TICKDEV_MODE_PERIODIC {
                tick_setup_periodic((*td).evtdev, 0);
            } else {
                tick_resume_oneshot();
            }
        }

        // Ensure that hrtimers are up to date and the clockevents device is reprogrammed correctly
        // when high resolution timers are enabled.
        hrtimers_resume_local();
    }
}

/// Suspend the tick and the broadcast device.
///
/// # Safety
///
/// Called from syscore_suspend() via timekeeping_suspend with only one CPU online and interrupts
/// disabled or from tick_unfreeze() under tick_freeze_lock. No locks required. Nothing can change
/// the per cpu device.
#[no_mangle]
pub unsafe extern "C" fn tick_suspend() {
    // SAFETY: As the caller promises.
    unsafe {
        tick_suspend_local();
        lupos_tick_suspend_broadcast();
    }
}

/// Resume the tick and the broadcast device.
///
/// # Safety
///
/// Called from syscore_resume() via timekeeping_resume with only one CPU online and interrupts
/// disabled. No locks required. Nothing can change the per cpu device.
#[no_mangle]
pub unsafe extern "C" fn tick_resume() {
    // SAFETY: As the caller promises.
    unsafe {
        lupos_tick_resume_broadcast();
        tick_resume_local();
    }
}

#[cfg(CONFIG_SUSPEND)]
mod freeze {
    use super::{addr_of_mut, c_int, c_uint, tick_resume_local, tick_suspend_local};

    const SYSTEM_RUNNING: c_uint = 3;
    const SYSTEM_SUSPEND: c_uint = 7;

    extern "C" {
        static mut system_state: c_uint;

        fn timekeeping_suspend() -> c_int;
        fn timekeeping_resume();

        // In tick-common_helpers.c.
        fn lupos_tick_sched_clock_suspend();
        fn lupos_tick_sched_clock_resume();
        fn lupos_tick_freeze_lock();
        fn lupos_tick_freeze_unlock();
        fn lupos_tick_freeze_map_acquire();
        fn lupos_tick_freeze_map_release();
        fn lupos_tick_num_online() -> c_uint;
        fn lupos_tick_trace_freeze(start: bool);
        fn lupos_tick_touch_watchdog();
    }

    /// Protected by `tick_freeze_lock` in the helper file.
    static mut TICK_FREEZE_DEPTH: c_uint = 0;

    /// Suspend the local tick and (possibly) timekeeping.
    ///
    /// Check if this is the last online CPU executing the function and if so, suspend timekeeping.
    /// Otherwise suspend the local tick.
    ///
    /// # Safety
    ///
    /// Call with interrupts disabled. Must be balanced with `tick_unfreeze()`. Interrupts must not
    /// be enabled before the subsequent `tick_unfreeze()`.
    #[no_mangle]
    pub unsafe extern "C" fn tick_freeze() {
        // SAFETY: As the caller promises; the depth is only used under the lock.
        unsafe {
            lupos_tick_freeze_lock();

            TICK_FREEZE_DEPTH += 1;
            if TICK_FREEZE_DEPTH == lupos_tick_num_online() {
                lupos_tick_trace_freeze(true);
                // All other CPUs have their interrupts disabled and are suspended to idle. Other
                // tasks have been frozen so there is no scheduling happening. This means that
                // there is no concurrency in the system at this point. Therefore it is okay to
                // acquire a sleeping lock on PREEMPT_RT, such as a spinlock, because the lock
                // cannot be held by other CPUs or threads and acquiring it cannot block.
                //
                // Inform lockdep about the situation.
                lupos_tick_freeze_map_acquire();
                addr_of_mut!(system_state).write_volatile(SYSTEM_SUSPEND);
                lupos_tick_sched_clock_suspend();
                timekeeping_suspend();
                lupos_tick_freeze_map_release();
            } else {
                tick_suspend_local();
            }

            lupos_tick_freeze_unlock();
        }
    }

    /// Resume the local tick and (possibly) timekeeping.
    ///
    /// Check if this is the first CPU executing the function and if so, resume timekeeping.
    /// Otherwise resume the local tick.
    ///
    /// # Safety
    ///
    /// Call with interrupts disabled. Must be balanced with `tick_freeze()`. Interrupts must not be
    /// enabled after the preceding `tick_freeze()`.
    #[no_mangle]
    pub unsafe extern "C" fn tick_unfreeze() {
        // SAFETY: As the caller promises; the depth is only used under the lock.
        unsafe {
            lupos_tick_freeze_lock();

            if TICK_FREEZE_DEPTH == lupos_tick_num_online() {
                // Similar to tick_freeze(). On resumption the first CPU may acquire uncontended
                // sleeping locks while other CPUs block on tick_freeze_lock.
                lupos_tick_freeze_map_acquire();
                timekeeping_resume();
                lupos_tick_sched_clock_resume();
                lupos_tick_freeze_map_release();

                addr_of_mut!(system_state).write_volatile(SYSTEM_RUNNING);
                lupos_tick_trace_freeze(false);
            } else {
                lupos_tick_touch_watchdog();
                tick_resume_local();
            }

            TICK_FREEZE_DEPTH -= 1;

            lupos_tick_freeze_unlock();
        }
    }
}
#[cfg(CONFIG_SUSPEND)]
pub use freeze::{tick_freeze, tick_unfreeze};

/// Initialize the tick control.
///
/// # Safety
///
/// Must be called once at boot.
#[no_mangle]
#[link_section = ".init.text"]
pub unsafe extern "C" fn tick_init() {
    // SAFETY: As the caller promises.
    unsafe {
        #[cfg(CONFIG_GENERIC_CLOCKEVENTS_BROADCAST)]
        tick_broadcast_init();
        #[cfg(CONFIG_NO_HZ_FULL)]
        tick_nohz_init();
    }
}
