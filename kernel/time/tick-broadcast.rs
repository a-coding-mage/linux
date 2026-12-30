// SPDX-License-Identifier: GPL-2.0
/*
 * This file contains functions which emulate a local clock-event
 * device via a broadcast event source.
 *
 * Copyright(C) 2005-2006, Linutronix GmbH, Thomas Gleixner <tglx@kernel.org>
 * Copyright(C) 2005-2007, Red Hat, Inc., Ingo Molnar
 * Copyright(C) 2006-2007, Timesys Corp., Thomas Gleixner
 */
use core::ffi::{c_int, c_uint};
use core::ptr::{addr_of, addr_of_mut, null_mut};

use crate::layout::{clock_event_device, cpumask, module, tick_device};
use crate::warn::warn_on_once;

const EBUSY: c_int = 16;
const ENODEV: c_int = 19;
const EINVAL: c_int = 22;
const KTIME_MAX: i64 = i64::MAX;
const TICK_NSEC: i64 = {
    // As in C: NSEC_PER_SEC divided by HZ, rounded.
    let hz = kernel::bindings::CONFIG_HZ as i64;
    (1_000_000_000 + hz / 2) / hz
};

const FEAT_ONESHOT: c_uint = 0x000002;
const FEAT_C3STOP: c_uint = 0x000008;
const FEAT_DUMMY: c_uint = 0x000010;
const FEAT_DYNIRQ: c_uint = 0x000020;
const FEAT_PERCPU: c_uint = 0x000040;
const FEAT_HRTIMER: c_uint = 0x000080;

const STATE_SHUTDOWN: c_uint = 1;
const STATE_ONESHOT: c_uint = 3;
const STATE_ONESHOT_STOPPED: c_uint = 4;

const MODE_PERIODIC: c_uint = 0;
const MODE_ONESHOT: c_uint = 1;

/// `enum tick_broadcast_mode`
const BROADCAST_OFF: c_uint = 0;
const BROADCAST_ON: c_uint = 1;
const BROADCAST_FORCE: c_uint = 2;

/// `enum tick_broadcast_state`
const BROADCAST_EXIT: c_uint = 0;
const BROADCAST_ENTER: c_uint = 1;

type Device = *mut clock_event_device;

#[allow(improper_ctypes)]
extern "C" {
    static mut tick_next_period: i64;

    fn ktime_get() -> i64;
    fn module_put(module: *mut module);
    fn irq_set_affinity(irq: c_uint, mask: *const cpumask) -> c_int;
    fn tick_clock_notify();

    // In clockevents.c, tick-common.c and tick-oneshot.c.
    fn clockevents_handle_noop(dev: Device);
    fn clockevents_shutdown(dev: Device);
    fn clockevents_switch_state(dev: Device, state: c_uint);
    fn clockevents_program_event(dev: Device, expires: i64, force: bool) -> c_int;
    fn clockevents_tick_resume(dev: Device) -> c_int;
    fn clockevents_exchange_device(old: Device, new: Device);
    fn __clockevents_exchange_device(old: Device, new: Device);
    fn __clockevents_update_freq(dev: Device, freq: u32) -> c_int;
    fn tick_handle_periodic(dev: Device);
    fn tick_setup_periodic(dev: Device, broadcast: c_int);
    fn tick_program_event(expires: i64, force: c_int) -> c_int;
    fn tick_get_device(cpu: c_int) -> *mut tick_device;

    // In tick-broadcast_helpers.c.
    #[cfg(CONFIG_HOTPLUG_CPU)]
    fn tick_check_broadcast_expired() -> c_int;
    fn lupos_bc_lock();
    fn lupos_bc_unlock();
    fn lupos_bc_lock_irqsave() -> usize;
    fn lupos_bc_unlock_irqrestore(flags: usize);
    fn lupos_bc_jiffies_lock();
    fn lupos_bc_jiffies_unlock();
    fn lupos_bc_mask(mask: c_uint) -> *mut cpumask;
    fn lupos_bc_online_mask() -> *const cpumask;
    fn lupos_bc_cpumask_of(cpu: c_int) -> *const cpumask;
    fn lupos_bc_this_device() -> *mut tick_device;
    fn lupos_bc_smp_processor_id() -> c_int;
    fn lupos_bc_wakeup_device(cpu: c_int) -> *mut Device;
    fn lupos_bc_try_module_get(module: *mut module) -> bool;
    fn lupos_bc_setup_func(dev: Device);
    fn lupos_bc_set(cpu: c_int, mask: *mut cpumask);
    fn lupos_bc_clear(cpu: c_int, mask: *mut cpumask);
    fn lupos_bc_test(cpu: c_int, mask: *const cpumask) -> bool;
    fn lupos_bc_test_and_set(cpu: c_int, mask: *mut cpumask) -> bool;
    fn lupos_bc_test_and_clear(cpu: c_int, mask: *mut cpumask) -> bool;
    fn lupos_bc_empty(mask: *const cpumask) -> bool;
    fn lupos_bc_next(cpu: c_int, mask: *const cpumask) -> c_int;
    fn lupos_bc_zero(mask: *mut cpumask);
    fn lupos_bc_copy(to: *mut cpumask, from: *const cpumask);
    fn lupos_bc_and(to: *mut cpumask, a: *const cpumask, b: *const cpumask);
    fn lupos_bc_or(to: *mut cpumask, a: *const cpumask, b: *const cpumask);
    fn lupos_bc_subset(a: *const cpumask, b: *const cpumask) -> bool;
    fn lupos_bc_equal(a: *const cpumask, b: *const cpumask) -> bool;
}

/// The CPU masks, which are allocated in the helper file. Their order is checked there.
#[derive(Clone, Copy)]
#[repr(u32)]
enum Mask {
    /// CPUs that get the periodic tick from the broadcast device.
    Periodic,
    /// CPUs that asked for broadcast.
    On,
    /// Scratch space, protected by the lock.
    Tmp,
    /// CPUs that wait for a one-shot event.
    Oneshot,
    /// CPUs that are about to get an event.
    Pending,
    /// CPUs that must get the next broadcast.
    Force,
}

impl Mask {
    fn ptr(self) -> *mut cpumask {
        // SAFETY: The masks live as long as the kernel.
        unsafe { lupos_bc_mask(self as c_uint) }
    }

    fn set(self, cpu: c_int) {
        // SAFETY: A valid mask; the callers pass valid CPUs, here and below.
        unsafe { lupos_bc_set(cpu, self.ptr()) }
    }

    fn clear(self, cpu: c_int) {
        // SAFETY: As for set().
        unsafe { lupos_bc_clear(cpu, self.ptr()) }
    }

    fn test(self, cpu: c_int) -> bool {
        // SAFETY: As for set().
        unsafe { lupos_bc_test(cpu, self.ptr()) }
    }

    fn test_and_set(self, cpu: c_int) -> bool {
        // SAFETY: As for set().
        unsafe { lupos_bc_test_and_set(cpu, self.ptr()) }
    }

    fn test_and_clear(self, cpu: c_int) -> bool {
        // SAFETY: As for set().
        unsafe { lupos_bc_test_and_clear(cpu, self.ptr()) }
    }

    fn is_empty(self) -> bool {
        // SAFETY: A valid mask.
        unsafe { lupos_bc_empty(self.ptr()) }
    }

    /// The CPUs in the mask, looked up one after the other like `for_each_cpu()`.
    fn cpus(self) -> impl Iterator<Item = c_int> {
        let mut cpu = -1;

        core::iter::from_fn(move || {
            // SAFETY: A valid mask; the leaf returns -1 at the end.
            cpu = unsafe { lupos_bc_next(cpu, self.ptr()) };
            (cpu >= 0).then_some(cpu)
        })
    }
}

/// The broadcast device. Protected by `tick_broadcast_lock` in the helper file.
static mut BROADCAST_DEVICE: tick_device = tick_device {
    evtdev: null_mut(),
    mode: MODE_PERIODIC,
};
/// Set once broadcast is forced, which cannot be undone.
static mut BROADCAST_FORCED: bool = false;

fn broadcast_dev() -> Device {
    // SAFETY: Reads one aligned word, like READ_ONCE().
    unsafe { addr_of!(BROADCAST_DEVICE.evtdev).read_volatile() }
}

fn mode() -> c_uint {
    // SAFETY: Reads one aligned word, like READ_ONCE().
    unsafe { addr_of!(BROADCAST_DEVICE.mode).read_volatile() }
}

fn this_cpu() -> c_int {
    // SAFETY: Only called where the task cannot migrate.
    unsafe { lupos_bc_smp_processor_id() }
}

unsafe fn state(dev: Device) -> c_uint {
    // SAFETY: The caller passes a valid device.
    unsafe { (*dev).state_use_accessors as c_uint }
}

unsafe fn has(dev: Device, feature: c_uint) -> bool {
    // SAFETY: The caller passes a valid device.
    unsafe { (*dev).features & feature != 0 }
}

/// The broadcast device. Debugging: see timer_list.c.
#[no_mangle]
pub extern "C" fn tick_get_broadcast_device() -> *mut tick_device {
    addr_of_mut!(BROADCAST_DEVICE)
}

/// The CPUs that get the periodic tick from the broadcast device.
#[no_mangle]
pub extern "C" fn tick_get_broadcast_mask() -> *mut cpumask {
    Mask::Periodic.ptr()
}

/// The CPUs that wait for a one-shot event. Exposed for debugging: see timer_list.c.
#[no_mangle]
pub extern "C" fn tick_get_broadcast_oneshot_mask() -> *mut cpumask {
    Mask::Oneshot.ptr()
}

/// The device that can wake `cpu` from a deep idle state, or NULL.
///
/// # Safety
///
/// `cpu` must be a possible CPU.
#[no_mangle]
pub unsafe extern "C" fn tick_get_wakeup_device(cpu: c_int) -> *const clock_event_device {
    // SAFETY: As the caller promises.
    unsafe { *lupos_bc_wakeup_device(cpu) }
}

/// Start the device in periodic mode.
unsafe fn start_periodic(bc: Device) {
    if !bc.is_null() {
        // SAFETY: The caller holds the lock.
        unsafe {
            (*bc).next_event_forced = 0;
            tick_setup_periodic(bc, 1);
        }
    }
}

/// Check, if the device can be utilized as broadcast device.
unsafe fn usable(curdev: Device, newdev: Device) -> bool {
    // SAFETY: The caller passes valid devices; `curdev` can be NULL.
    unsafe {
        if has(newdev, FEAT_DUMMY | FEAT_PERCPU | FEAT_C3STOP) {
            return false;
        }

        if mode() == MODE_ONESHOT && !has(newdev, FEAT_ONESHOT) {
            return false;
        }

        curdev.is_null() || (*newdev).rating > (*curdev).rating
    }
}

#[no_mangle] // Keeps the name in /proc/timer_list.
unsafe extern "C" fn tick_oneshot_wakeup_handler(wd: Device) {
    // SAFETY: Called for a valid device in its interrupt.
    unsafe {
        (*wd).next_event_forced = 0;
        // If we woke up early and the tick was reprogrammed in the meantime then this may be
        // spurious but harmless.
        tick_receive_broadcast();
    }
}

/// Use `newdev` to wake `cpu`, if it is good for that. NULL removes the device.
unsafe fn set_wakeup_device(newdev: Device, cpu: c_int) -> bool {
    // SAFETY: The caller holds the lock.
    unsafe {
        let slot = lupos_bc_wakeup_device(cpu);
        let curdev = *slot;

        if !newdev.is_null() {
            if has(newdev, FEAT_DUMMY | FEAT_C3STOP)
                || !has(newdev, FEAT_PERCPU)
                || !has(newdev, FEAT_ONESHOT)
                || !lupos_bc_equal((*newdev).cpumask, lupos_bc_cpumask_of(cpu))
                || (!curdev.is_null() && (*newdev).rating <= (*curdev).rating)
                || !lupos_bc_try_module_get((*newdev).owner)
            {
                return false;
            }

            (*newdev).event_handler = Some(tick_oneshot_wakeup_handler);
        }
        clockevents_exchange_device(curdev, newdev);
        *slot = newdev;
    }
    true
}

/// Conditionally install or replace the broadcast device.
///
/// # Safety
///
/// Must be called with `clockevents_lock` held and interrupts disabled.
#[no_mangle]
pub unsafe extern "C" fn tick_install_broadcast_device(dev: *mut clock_event_device, cpu: c_int) {
    // SAFETY: As the caller promises.
    unsafe {
        let flags = lupos_bc_lock_irqsave();
        let cur = broadcast_dev();

        if set_wakeup_device(dev, cpu)
            || !usable(cur, dev)
            || !lupos_bc_try_module_get((*dev).owner)
        {
            lupos_bc_unlock_irqrestore(flags);
            return;
        }

        __clockevents_exchange_device(cur, dev);
        if !cur.is_null() {
            (*cur).event_handler = Some(clockevents_handle_noop);
        }
        addr_of_mut!(BROADCAST_DEVICE.evtdev).write_volatile(dev);
        if !Mask::Periodic.is_empty() {
            start_periodic(dev);
        }
        lupos_bc_unlock_irqrestore(flags);

        // Module release must be outside of the lock.
        if !cur.is_null() {
            module_put((*cur).owner);
        }

        if !has(dev, FEAT_ONESHOT) {
            return;
        }

        // If the system already runs in oneshot mode, switch the newly registered broadcast device
        // to oneshot mode explicitly.
        if mode() == MODE_ONESHOT {
            tick_broadcast_switch_to_oneshot();
            return;
        }

        // Inform all cpus about this. We might be in a situation where we did not switch to oneshot
        // mode because the per cpu devices are affected by CLOCK_EVT_FEAT_C3STOP and the lack of a
        // oneshot capable broadcast device. Without that notification the systems stays stuck in
        // periodic mode forever.
        tick_clock_notify();
    }
}

/// Check, if the device is the broadcast device.
#[no_mangle]
pub extern "C" fn tick_is_broadcast_device(dev: *mut clock_event_device) -> c_int {
    c_int::from(!dev.is_null() && broadcast_dev() == dev)
}

/// Update the frequency of the broadcast device. Returns `-ENODEV` for another device.
///
/// # Safety
///
/// `dev` must be a valid device. Must be called with interrupts disabled.
#[no_mangle]
pub unsafe extern "C" fn tick_broadcast_update_freq(
    dev: *mut clock_event_device,
    freq: u32,
) -> c_int {
    if tick_is_broadcast_device(dev) == 0 {
        return -ENODEV;
    }
    // SAFETY: As the caller promises.
    unsafe {
        lupos_bc_lock();
        let ret = __clockevents_update_freq(dev, freq);
        lupos_bc_unlock();
        ret
    }
}

/// Check, if the device is dysfunctional and a placeholder, which needs to be handled by the
/// broadcast device.
///
/// # Safety
///
/// `dev` must be the new tick device of `cpu`, which is the current one.
#[no_mangle]
pub unsafe extern "C" fn tick_device_uses_broadcast(
    dev: *mut clock_event_device,
    cpu: c_int,
) -> c_int {
    // SAFETY: As the caller promises; the lock is held around the changes.
    unsafe {
        let bc = broadcast_dev();
        let flags = lupos_bc_lock_irqsave();
        let ret = uses_broadcast(bc, dev, cpu);

        lupos_bc_unlock_irqrestore(flags);
        c_int::from(ret)
    }
}

unsafe fn uses_broadcast(bc: Device, dev: Device, cpu: c_int) -> bool {
    // SAFETY: The caller holds the lock.
    unsafe {
        // Devices might be registered with both periodic and oneshot mode disabled. This signals,
        // that the device needs to be operated from the broadcast device and is a placeholder for
        // the cpu local device.
        if has(dev, FEAT_DUMMY) {
            (*dev).event_handler = Some(tick_handle_periodic);
            lupos_bc_setup_func(dev);
            Mask::Periodic.set(cpu);
            if mode() == MODE_PERIODIC {
                start_periodic(bc);
            } else {
                setup_oneshot(bc, false);
            }
            return true;
        }

        // Clear the broadcast bit for this cpu if the device is not power state affected.
        if !has(dev, FEAT_C3STOP) {
            Mask::Periodic.clear(cpu);
        } else {
            lupos_bc_setup_func(dev);
        }

        // Clear the broadcast bit if the CPU is not in periodic broadcast on state.
        if !Mask::On.test(cpu) {
            Mask::Periodic.clear(cpu);
        }

        if mode() == MODE_ONESHOT {
            // If the system is in oneshot mode we can unconditionally clear the oneshot mask bit,
            // because the CPU is running and therefore not in an idle state which causes the power
            // state affected device to stop. Let the caller initialize the device.
            clear_oneshot(cpu);
            return false;
        }

        // If the system is in periodic mode, check whether the broadcast device can be switched off
        // now.
        if Mask::Periodic.is_empty() && !bc.is_null() {
            clockevents_shutdown(bc);
        }
        // If we kept the cpu in the broadcast mask, tell the caller to leave the per cpu device in
        // shutdown state. The periodic interrupt is delivered by the broadcast device, if the
        // broadcast device exists and is not hrtimer based.
        !bc.is_null() && !has(bc, FEAT_HRTIMER) && Mask::Periodic.test(cpu)
    }
}

/// Run the handler of the tick device of this CPU.
unsafe fn run_local() {
    // SAFETY: The caller runs in an interrupt of a CPU with a tick device that has a handler.
    unsafe {
        let dev = (*lupos_bc_this_device()).evtdev;

        (*dev).event_handler.unwrap_unchecked()(dev);
    }
}

/// Handle a broadcast on the CPU that gets it.
///
/// # Safety
///
/// Must be called in an interrupt.
#[no_mangle]
pub unsafe extern "C" fn tick_receive_broadcast() -> c_int {
    // SAFETY: As the caller promises.
    unsafe {
        let evt = (*lupos_bc_this_device()).evtdev;

        if evt.is_null() {
            return -ENODEV;
        }

        match (*evt).event_handler {
            Some(handler) => handler(evt),
            None => return -EINVAL,
        }
    }
    0
}

/// Broadcast the event to the cpus, which are set in the temporary mask (mangled).
///
/// Returns whether the caller must run the local handler.
unsafe fn do_broadcast() -> bool {
    let mask = Mask::Tmp;
    let cpu = this_cpu();
    let mut local = false;

    // SAFETY: The caller holds the lock, and there is a broadcast device.
    unsafe {
        // Check, if the current cpu is in the mask.
        if mask.test(cpu) {
            mask.clear(cpu);
            // We only run the local handler, if the broadcast device is not hrtimer based.
            // Otherwise we run into a hrtimer recursion.
            //
            // local timer_interrupt()
            //   local_handler()
            //     expire_hrtimers()
            //       bc_handler()
            //         local_handler()
            //           expire_hrtimers()
            local = !has(broadcast_dev(), FEAT_HRTIMER);
        }

        let first = lupos_bc_next(-1, mask.ptr());
        if first >= 0 {
            // It might be necessary to actually check whether the devices have different broadcast
            // functions. For now, just use the one of the first device. This works as long as we
            // have this misfeature only on x86 (lapic).
            let dev = (*tick_get_device(first)).evtdev;

            (*dev).broadcast.unwrap_unchecked()(mask.ptr());
        }
    }
    local
}

/// Event handler for periodic broadcast ticks.
#[no_mangle] // Keeps the name in /proc/timer_list.
unsafe extern "C" fn tick_handle_periodic_broadcast(dev: Device) {
    // SAFETY: Called in the interrupt of the broadcast device.
    unsafe {
        lupos_bc_lock();
        let bc = broadcast_dev();
        (*bc).next_event_forced = 0;

        // Handle spurious interrupts gracefully.
        if state(bc) == STATE_SHUTDOWN {
            lupos_bc_unlock();
            return;
        }

        lupos_bc_and(
            Mask::Tmp.ptr(),
            lupos_bc_online_mask(),
            Mask::Periodic.ptr(),
        );
        let local = do_broadcast();

        if state(dev) == STATE_ONESHOT {
            clockevents_program_event(dev, (*dev).next_event.wrapping_add(TICK_NSEC), true);
        }
        lupos_bc_unlock();

        // We run the handler of the local cpu after dropping tick_broadcast_lock because the
        // handler might deadlock when trying to switch to oneshot mode.
        if local {
            run_local();
        }
    }
}

/// Enable, disable or force broadcast mode.
///
/// Called when the system enters a state where affected tick devices might stop. Note:
/// TICK_BROADCAST_FORCE cannot be undone.
///
/// # Safety
///
/// Must be called on the CPU that the mode is for.
#[no_mangle]
pub unsafe extern "C" fn tick_broadcast_control(mode: c_uint) {
    // SAFETY: As the caller promises. The lock protects also the local clockevent device.
    unsafe {
        let flags = lupos_bc_lock_irqsave();
        let dev = (*lupos_bc_this_device()).evtdev;

        // Is the device affected by the powerstate, and functional?
        if !dev.is_null() && has(dev, FEAT_C3STOP) && !has(dev, FEAT_DUMMY) {
            control(mode, dev);
        }
        lupos_bc_unlock_irqrestore(flags);
    }
}

unsafe fn control(new: c_uint, dev: Device) {
    let cpu = this_cpu();
    let bc = broadcast_dev();
    let stopped = Mask::Periodic.is_empty();

    // SAFETY: The caller holds the lock.
    unsafe {
        match new {
            BROADCAST_FORCE | BROADCAST_ON => {
                if new == BROADCAST_FORCE {
                    BROADCAST_FORCED = true;
                }
                Mask::On.set(cpu);
                // Only shutdown the cpu local device, if:
                //
                // - the broadcast device exists
                // - the broadcast device is not a hrtimer based one
                // - the broadcast device is in periodic mode to avoid a hiccup during switch to
                //   oneshot mode
                if !Mask::Periodic.test_and_set(cpu)
                    && !bc.is_null()
                    && !has(bc, FEAT_HRTIMER)
                    && mode() == MODE_PERIODIC
                {
                    clockevents_shutdown(dev);
                }
            }
            BROADCAST_OFF if !BROADCAST_FORCED => {
                Mask::On.clear(cpu);
                if Mask::Periodic.test_and_clear(cpu) && mode() == MODE_PERIODIC {
                    tick_setup_periodic(dev, 0);
                }
            }
            _ => {}
        }

        if bc.is_null() {
            return;
        }
        if Mask::Periodic.is_empty() {
            if !stopped {
                clockevents_shutdown(bc);
            }
        } else if stopped {
            if mode() == MODE_PERIODIC {
                start_periodic(bc);
            } else {
                setup_oneshot(bc, false);
            }
        }
    }
}

/// Set the periodic handler depending on broadcast on/off.
///
/// # Safety
///
/// `dev` must be a valid device.
#[no_mangle]
pub unsafe extern "C" fn tick_set_periodic_handler(dev: *mut clock_event_device, broadcast: c_int) {
    // SAFETY: As the caller promises.
    unsafe {
        (*dev).event_handler = Some(if broadcast == 0 {
            tick_handle_periodic
        } else {
            tick_handle_periodic_broadcast
        });
    }
}

/// Remove a CPU from broadcasting.
///
/// # Safety
///
/// Must be called by the dying CPU with interrupts disabled.
#[cfg(CONFIG_HOTPLUG_CPU)]
#[no_mangle]
pub unsafe extern "C" fn tick_broadcast_offline(cpu: c_uint) {
    let cpu = cpu as c_int;

    // SAFETY: As the caller promises.
    unsafe {
        lupos_bc_lock();
        Mask::Periodic.clear(cpu);
        Mask::On.clear(cpu);

        if !(*lupos_bc_wakeup_device(cpu)).is_null() {
            set_wakeup_device(null_mut(), cpu);
        }
        // Clear the broadcast masks for the dead cpu, but do not stop the broadcast device!
        clear_oneshot(cpu);
        Mask::Force.clear(cpu);

        let bc = broadcast_dev();
        if mode() == MODE_PERIODIC && !bc.is_null() && Mask::Periodic.is_empty() {
            clockevents_shutdown(bc);
        }
        lupos_bc_unlock();
    }
}

/// Suspend the broadcast device.
///
/// # Safety
///
/// Must be called with one CPU online.
#[no_mangle]
pub unsafe extern "C" fn tick_suspend_broadcast() {
    // SAFETY: As the caller promises.
    unsafe {
        let flags = lupos_bc_lock_irqsave();
        let bc = broadcast_dev();

        if !bc.is_null() {
            clockevents_shutdown(bc);
        }
        lupos_bc_unlock_irqrestore(flags);
    }
}

/// Whether the resuming CPU gets its periodic tick from the broadcast device.
///
/// This is called from tick_resume_local() on a resuming CPU. That's called from the core resume
/// function, tick_unfreeze() and the magic XEN resume hackery. In none of these cases the broadcast
/// device mode can change and the bit of the resuming CPU in the broadcast mask is safe as well.
#[no_mangle]
pub extern "C" fn tick_resume_check_broadcast() -> bool {
    mode() != MODE_ONESHOT && Mask::Periodic.test(this_cpu())
}

/// Resume the broadcast device.
///
/// # Safety
///
/// Must be called with one CPU online.
#[no_mangle]
pub unsafe extern "C" fn tick_resume_broadcast() {
    // SAFETY: As the caller promises.
    unsafe {
        let flags = lupos_bc_lock_irqsave();
        let bc = broadcast_dev();

        if !bc.is_null() {
            clockevents_tick_resume(bc);

            if !Mask::Periodic.is_empty() {
                if mode() == MODE_PERIODIC {
                    start_periodic(bc);
                } else {
                    clockevents_switch_state(bc, STATE_ONESHOT);
                }
            }
        }
        lupos_bc_unlock_irqrestore(flags);
    }
}

/// Program the broadcast device, and send its interrupt to `cpu` if that is possible.
unsafe fn set_event(bc: Device, cpu: c_int, expires: i64) {
    // SAFETY: The caller holds the lock.
    unsafe {
        if state(bc) != STATE_ONESHOT {
            clockevents_switch_state(bc, STATE_ONESHOT);
        }

        clockevents_program_event(bc, expires, true);

        // Set broadcast interrupt affinity.
        let mask = lupos_bc_cpumask_of(cpu);
        if has(bc, FEAT_DYNIRQ) && !lupos_bc_equal((*bc).cpumask, mask) {
            (*bc).cpumask = mask;
            irq_set_affinity((*bc).irq as c_uint, mask);
        }
    }
}

/// Called from irq_enter() when idle was interrupted to reenable the per cpu device.
///
/// # Safety
///
/// Must be called with interrupts disabled.
#[no_mangle]
pub unsafe extern "C" fn tick_check_oneshot_broadcast_this_cpu() {
    if !Mask::Oneshot.test(this_cpu()) {
        return;
    }
    // SAFETY: As the caller promises.
    unsafe {
        let td = lupos_bc_this_device();

        // We might be in the middle of switching over from periodic to oneshot. If the CPU has not
        // yet switched over, leave the device alone.
        if (*td).mode == MODE_ONESHOT {
            clockevents_switch_state((*td).evtdev, STATE_ONESHOT);
        }
    }
}

/// Handle oneshot mode broadcasting.
#[no_mangle] // Keeps the name in /proc/timer_list.
unsafe extern "C" fn tick_handle_oneshot_broadcast(dev: Device) {
    // SAFETY: Called in the interrupt of the broadcast device.
    unsafe {
        let mut next_cpu = 0;
        let mut next_event = KTIME_MAX;
        let tmp = Mask::Tmp.ptr();

        lupos_bc_lock();
        (*dev).next_event = KTIME_MAX;
        (*broadcast_dev()).next_event_forced = 0;
        lupos_bc_zero(tmp);
        let now = ktime_get();
        // Find all expired events.
        for cpu in Mask::Oneshot.cpus() {
            let event = addr_of!((*(*tick_get_device(cpu)).evtdev).next_event).read_volatile();

            if event <= now {
                Mask::Tmp.set(cpu);
                // Mark the remote cpu in the pending mask, so it can avoid reprogramming the cpu
                // local timer in tick_broadcast_oneshot_control().
                Mask::Pending.set(cpu);
            } else if event < next_event {
                next_event = event;
                next_cpu = cpu;
            }
        }

        // Remove the current cpu from the pending mask. The event is delivered immediately in
        // do_broadcast()!
        Mask::Pending.clear(this_cpu());

        // Take care of enforced broadcast requests.
        lupos_bc_or(tmp, tmp, Mask::Force.ptr());
        lupos_bc_zero(Mask::Force.ptr());

        // Sanity check. Catch the case where we try to broadcast to offline cpus.
        let online = lupos_bc_online_mask();
        if warn_on_once!(!lupos_bc_subset(tmp, online)) {
            lupos_bc_and(tmp, tmp, online);
        }

        // Wakeup the cpus which have an expired event.
        let local = do_broadcast();

        // Two reasons for reprogram:
        //
        // - The global event did not expire any CPU local events. This happens in dyntick mode, as
        //   the maximum PIT delta is quite small.
        //
        // - There are pending events on sleeping CPUs which were not in the event mask.
        if next_event != KTIME_MAX {
            set_event(dev, next_cpu, next_event);
        }

        lupos_bc_unlock();

        if local {
            run_local();
        }
    }
}

/// Whether `cpu` must keep running, because it owns the hrtimer that does the broadcast.
unsafe fn needs_cpu(bc: Device, cpu: c_int) -> bool {
    // SAFETY: The caller holds the lock.
    unsafe { has(bc, FEAT_HRTIMER) && (*bc).next_event != KTIME_MAX && (*bc).bound_on == cpu }
}

unsafe fn shutdown_local(bc: Device, dev: Device) {
    // SAFETY: The caller holds the lock.
    unsafe {
        // For hrtimer based broadcasting we cannot shutdown the cpu local device if our own event
        // is the first one to expire or if we own the broadcast timer.
        if has(bc, FEAT_HRTIMER)
            && (needs_cpu(bc, this_cpu()) || (*dev).next_event < (*bc).next_event)
        {
            return;
        }
        clockevents_switch_state(dev, STATE_SHUTDOWN);
    }
}

/// This CPU goes into a state where its device stops.
unsafe fn oneshot_enter(bc: Device, dev: Device, cpu: c_int) -> c_int {
    // SAFETY: The caller holds the lock.
    unsafe {
        // If the current CPU owns the hrtimer broadcast mechanism, it cannot go deep idle and we do
        // not add the CPU to the broadcast mask. We don't have to go through the EXIT path as the
        // local timer is not shutdown.
        if needs_cpu(bc, cpu) {
            return -EBUSY;
        }

        // If the broadcast device is in periodic mode, we return.
        if mode() == MODE_PERIODIC {
            // If it is a hrtimer based broadcast, return busy.
            return if has(bc, FEAT_HRTIMER) { -EBUSY } else { 0 };
        }

        if Mask::Oneshot.test_and_set(cpu) {
            return 0;
        }
        warn_on_once!(Mask::Pending.test(cpu));

        // Conditionally shut down the local timer.
        shutdown_local(bc, dev);

        // We only reprogram the broadcast timer if we did not mark ourself in the force mask and if
        // the cpu local event is earlier than the broadcast event. If the current CPU is in the
        // force mask, then we are going to be woken by the IPI right away; we return busy, so the
        // CPU does not try to go deep idle.
        if Mask::Force.test(cpu) {
            return -EBUSY;
        }
        if (*dev).next_event < (*bc).next_event {
            set_event(bc, cpu, (*dev).next_event);
            // In case of hrtimer broadcasts the programming might have moved the timer to this cpu.
            // If yes, remove us from the broadcast mask and return busy.
            if needs_cpu(bc, cpu) {
                Mask::Oneshot.clear(cpu);
                return -EBUSY;
            }
        }
        0
    }
}

/// This CPU is back from a state where its device stops.
unsafe fn oneshot_exit(dev: Device, cpu: c_int) {
    // SAFETY: The caller holds the lock.
    unsafe {
        if !Mask::Oneshot.test_and_clear(cpu) {
            return;
        }
        clockevents_switch_state(dev, STATE_ONESHOT);
        // The cpu which was handling the broadcast timer marked this cpu in the broadcast pending
        // mask and fired the broadcast IPI. So we are going to handle the expired event anyway via
        // the broadcast IPI handler. No need to reprogram the timer with an already expired event.
        if Mask::Pending.test_and_clear(cpu) {
            return;
        }

        // Bail out if there is no next event.
        if (*dev).next_event == KTIME_MAX {
            return;
        }
        // If the pending bit is not set, then we are either the CPU handling the broadcast
        // interrupt or we got woken by something else.
        //
        // We are no longer in the broadcast mask, so if the cpu local expiry time is already
        // reached, we would reprogram the cpu local timer with an already expired event.
        //
        // This can lead to a ping-pong when we return to idle and therefore rearm the broadcast
        // timer before the cpu local timer was able to fire. This happens because the forced
        // reprogramming makes sure that the event will happen in the future and depending on the
        // min_delta setting this might be far enough out that the ping-pong starts.
        //
        // If the cpu local next_event has expired then we know that the broadcast timer next_event
        // has expired as well and broadcast is about to be handled. So we avoid reprogramming and
        // enforce that the broadcast handler, which did not run yet, will invoke the cpu local
        // handler.
        //
        // We cannot call the handler directly from here, because we might be in a NOHZ phase and we
        // did not go through the irq_enter() nohz fixups.
        if (*dev).next_event <= ktime_get() {
            Mask::Force.set(cpu);
            return;
        }
        // We got woken by something else. Reprogram the cpu local timer device.
        tick_program_event((*dev).next_event, 1);
    }
}

/// Use the wakeup device of this CPU. False if there is none in use.
unsafe fn wakeup_control(new: c_uint, td: *mut tick_device, cpu: c_int) -> bool {
    // SAFETY: The caller has interrupts disabled and passes the data of this CPU.
    unsafe {
        if (*td).mode != MODE_ONESHOT {
            return false;
        }

        let dev = (*td).evtdev;
        let wd = *lupos_bc_wakeup_device(cpu);
        if wd.is_null() {
            return false;
        }

        match new {
            BROADCAST_ENTER => {
                clockevents_switch_state(dev, STATE_ONESHOT_STOPPED);
                clockevents_switch_state(wd, STATE_ONESHOT);
                clockevents_program_event(wd, (*dev).next_event, true);
                true
            }
            // We may have transitioned to oneshot mode while idle.
            BROADCAST_EXIT => state(wd) == STATE_ONESHOT,
            _ => true,
        }
    }
}

/// Enter or exit broadcast oneshot mode on this CPU.
///
/// Returns 0 on success, `-EBUSY` if the CPU must not go into deep idle.
///
/// # Safety
///
/// Must be called with interrupts disabled.
#[no_mangle]
pub unsafe extern "C" fn __tick_broadcast_oneshot_control(state: c_uint) -> c_int {
    // SAFETY: As the caller promises.
    unsafe {
        let td = lupos_bc_this_device();
        let cpu = this_cpu();

        if wakeup_control(state, td, cpu) {
            return 0;
        }

        // If there is no broadcast or wakeup device, tell the caller not to go into deep idle.
        if broadcast_dev().is_null() {
            return -EBUSY;
        }

        let dev = (*td).evtdev;
        lupos_bc_lock();
        let ret = if state == BROADCAST_ENTER {
            oneshot_enter(broadcast_dev(), dev, cpu)
        } else {
            oneshot_exit(dev, cpu);
            0
        };
        lupos_bc_unlock();
        ret
    }
}

/// Reset the one shot broadcast for a cpu. Called with the lock held.
fn clear_oneshot(cpu: c_int) {
    Mask::Oneshot.clear(cpu);
    Mask::Pending.clear(cpu);
}

/// Set up the broadcast device. `from_periodic` is true if called from periodic mode.
unsafe fn setup_oneshot(bc: Device, from_periodic: bool) {
    let cpu = this_cpu();
    let mut nexttick = 0;

    if bc.is_null() {
        return;
    }

    // SAFETY: The caller holds the lock.
    unsafe {
        let handler: unsafe extern "C" fn(Device) = tick_handle_oneshot_broadcast;

        // When the broadcast device was switched to oneshot by the first CPU handling the NOHZ
        // change, the other CPUs will reach this code via hrtimer_run_queues() ->
        // tick_check_oneshot_change() too. Set up the broadcast device only once!
        if (*bc).event_handler.map_or(0, |handler| handler as usize) == handler as usize {
            // The CPU which switched from periodic to oneshot mode set the broadcast oneshot bit
            // for all other CPUs which are in the general (periodic) broadcast mask to ensure that
            // CPUs which wait for the periodic broadcast are woken up.
            //
            // Clear the bit for the local CPU as the set bit would prevent the first
            // tick_broadcast_enter() after this CPU switched to oneshot state to program the
            // broadcast device.
            //
            // This code can also be reached via tick_broadcast_control(), but this cannot avoid the
            // clear_oneshot() as that would break the periodic to oneshot transition of secondary
            // CPUs. But that's harmless as the below only clears already cleared bits.
            clear_oneshot(cpu);
            return;
        }

        (*bc).event_handler = Some(handler);
        (*bc).next_event_forced = 0;
        (*bc).next_event = KTIME_MAX;

        // When the tick mode is switched from periodic to oneshot it must be ensured that CPUs
        // which are waiting for periodic broadcast get their wake-up at the next tick. This is
        // achieved by ORing the periodic mask into the oneshot mask.
        //
        // For other callers, e.g. broadcast device replacement, the oneshot mask must not be
        // touched as this would set bits for CPUs which are already NOHZ, but not idle. Their next
        // tick_broadcast_enter() would observe the bit set and fail to update the expiry time and
        // the broadcast event device.
        if from_periodic {
            let tmp = Mask::Tmp.ptr();

            lupos_bc_copy(tmp, Mask::Periodic.ptr());
            // Remove the local CPU as it is obviously not idle.
            Mask::Tmp.clear(cpu);
            lupos_bc_or(Mask::Oneshot.ptr(), Mask::Oneshot.ptr(), tmp);

            // Ensure that the oneshot broadcast handler will wake the CPUs which are still waiting
            // for periodic broadcast.
            nexttick = next_period();
            for cpu in Mask::Tmp.cpus() {
                let dev = (*tick_get_device(cpu)).evtdev;

                if !dev.is_null() {
                    (*dev).next_event = nexttick;
                }
            }

            // If the underlying broadcast clock event device is already in oneshot state, then
            // there is nothing to do. The device was already armed for the next tick in
            // tick_handle_periodic_broadcast().
            if state(bc) == STATE_ONESHOT {
                return;
            }
        }

        // When switching from periodic to oneshot mode arm the broadcast device for the next tick.
        //
        // If the broadcast device has been replaced in oneshot mode and the oneshot broadcast mask
        // is not empty, then arm it to expire immediately in order to reevaluate the next expiring
        // timer. `nexttick` is 0 and therefore in the past which will cause the clockevent code to
        // force an event.
        //
        // For both cases the programming can be avoided when the oneshot broadcast mask is empty.
        //
        // set_event() implicitly switches the broadcast device to oneshot state.
        if !Mask::Oneshot.is_empty() {
            set_event(bc, cpu, nexttick);
        }
    }
}

/// The time of the next periodic tick.
///
/// Protected against concurrent updates. It does not matter if the time is already in the past. The
/// broadcast device which is about to be programmed will fire in any case.
fn next_period() -> i64 {
    // SAFETY: `tick_next_period` is protected by jiffies_lock.
    unsafe {
        lupos_bc_jiffies_lock();
        let next = tick_next_period;
        lupos_bc_jiffies_unlock();
        next
    }
}

/// Select oneshot operating mode for the broadcast device.
///
/// # Safety
///
/// Must be called where the task cannot migrate.
#[no_mangle]
pub unsafe extern "C" fn tick_broadcast_switch_to_oneshot() {
    // SAFETY: As the caller promises.
    unsafe {
        let flags = lupos_bc_lock_irqsave();
        let old = mode();

        addr_of_mut!(BROADCAST_DEVICE.mode).write_volatile(MODE_ONESHOT);
        setup_oneshot(broadcast_dev(), old == MODE_PERIODIC);
        lupos_bc_unlock_irqrestore(flags);
    }
}

/// Take over the broadcast from a CPU that went offline.
///
/// # Safety
///
/// Must be called by the CPU that takes `deadcpu` down.
#[cfg(CONFIG_HOTPLUG_CPU)]
#[no_mangle]
pub unsafe extern "C" fn hotplug_cpu__broadcast_tick_pull(deadcpu: c_int) {
    // SAFETY: As the caller promises.
    unsafe {
        let flags = lupos_bc_lock_irqsave();
        let bc = broadcast_dev();

        if !bc.is_null() && needs_cpu(bc, deadcpu) {
            // If the broadcast force bit of the current CPU is set, then the current CPU has not
            // yet reprogrammed the local timer device to avoid a ping-pong race. See
            // oneshot_exit().
            //
            // If the broadcast device is hrtimer based then programming the broadcast event below
            // does not have any effect because the local clockevent device is not running and not
            // programmed because the broadcast event is not earlier than the pending event of the
            // local clock event device. As a consequence all CPUs waiting for a broadcast event are
            // stuck forever.
            //
            // Detect this condition and reprogram the cpu local timer device to avoid the
            // starvation.
            if tick_check_broadcast_expired() != 0 {
                Mask::Force.clear(this_cpu());
                tick_program_event((*(*lupos_bc_this_device()).evtdev).next_event, 1);
            }

            // This moves the broadcast assignment to this CPU.
            (*bc).next_event_forced = 0;
            clockevents_program_event(bc, (*bc).next_event, true);
        }
        lupos_bc_unlock_irqrestore(flags);
    }
}

/// Check, whether the broadcast device is in one shot mode.
#[no_mangle]
pub extern "C" fn tick_broadcast_oneshot_active() -> c_int {
    c_int::from(mode() == MODE_ONESHOT)
}

/// Check whether the broadcast device supports oneshot.
#[no_mangle]
pub extern "C" fn tick_broadcast_oneshot_available() -> bool {
    let bc = broadcast_dev();

    // SAFETY: A broadcast device stays valid.
    !bc.is_null() && unsafe { has(bc, FEAT_ONESHOT) }
}
