// SPDX-License-Identifier: GPL-2.0
/*
 * This file contains functions which manage clock event devices.
 *
 * Copyright(C) 2005-2006, Linutronix GmbH, Thomas Gleixner <tglx@kernel.org>
 * Copyright(C) 2005-2007, Red Hat, Inc., Ingo Molnar
 * Copyright(C) 2006-2007, Timesys Corp., Thomas Gleixner
 */
use core::ffi::{c_int, c_uint, c_void};
use core::mem::offset_of;
use core::ptr::{addr_of, addr_of_mut, null_mut};

use kernel::ffi::c_char;

use crate::layout::{clock_event_device, cpumask, list_head, module, tick_device};
use crate::warn::{warn_on, warn_on_once};

const EAGAIN: c_int = 11;
const EBUSY: c_int = 16;
const ENODEV: c_int = 19;
const EINVAL: c_int = 22;
const ENOSYS: c_int = 38;
const ETIME: c_int = 62;

const KTIME_MAX: i64 = i64::MAX;

const FEAT_PERIODIC: c_uint = 0x000001;
const FEAT_ONESHOT: c_uint = 0x000002;
#[cfg(CONFIG_GENERIC_CLOCKEVENTS_COUPLED)]
const FEAT_CLOCKSOURCE_COUPLED: c_uint = 0x000004;
const FEAT_DUMMY: c_uint = 0x000010;
const FEAT_HRTIMER: c_uint = 0x000080;

const STATE_DETACHED: c_uint = 0;
const STATE_SHUTDOWN: c_uint = 1;
const STATE_PERIODIC: c_uint = 2;
const STATE_ONESHOT: c_uint = 3;
const STATE_ONESHOT_STOPPED: c_uint = 4;

#[allow(improper_ctypes)]
extern "C" {
    fn ktime_get() -> i64;
    fn module_put(module: *mut module);
    fn clocks_calc_mult_shift(mult: *mut u32, shift: *mut u32, from: u32, to: u32, maxsec: u32);
    fn smp_call_function_single(
        cpu: c_int,
        func: unsafe extern "C" fn(*mut c_void),
        info: *mut c_void,
        wait: c_int,
    ) -> c_int;

    // In tick-common.c.
    fn tick_check_new_device(dev: *mut clock_event_device);
    fn tick_check_replacement(
        curdev: *mut clock_event_device,
        newdev: *mut clock_event_device,
    ) -> bool;
    fn tick_install_replacement(newdev: *mut clock_event_device);
    fn tick_get_device(cpu: c_int) -> *mut tick_device;
    #[cfg(CONFIG_HOTPLUG_CPU)]
    fn tick_shutdown();

    // In clockevents_helpers.c.
    fn lupos_ce_lock();
    fn lupos_ce_unlock();
    fn lupos_ce_lock_irqsave() -> usize;
    fn lupos_ce_unlock_irqrestore(flags: usize);
    fn lupos_ce_mutex_lock();
    fn lupos_ce_mutex_unlock();
    fn lupos_ce_irq_save() -> usize;
    fn lupos_ce_irq_restore(flags: usize);
    fn lupos_ce_smp_processor_id() -> c_int;
    fn lupos_ce_try_module_get(module: *mut module) -> bool;
    fn lupos_ce_list_add(new: *mut list_head, head: *mut list_head);
    fn lupos_ce_list_move(entry: *mut list_head, head: *mut list_head);
    fn lupos_ce_list_del_init(entry: *mut list_head);
    #[cfg(CONFIG_HOTPLUG_CPU)]
    fn lupos_ce_list_del(entry: *mut list_head);
    #[cfg(CONFIG_HOTPLUG_CPU)]
    fn lupos_ce_only_on_cpu(mask: *const cpumask, cpu: c_uint) -> bool;
    #[cfg(CONFIG_HOTPLUG_CPU)]
    fn lupos_ce_is_broadcast(dev: *mut clock_event_device) -> bool;
    #[cfg(CONFIG_HOTPLUG_CPU)]
    fn lupos_ce_broadcast_offline(cpu: c_uint);
    fn lupos_ce_broadcast_update_freq(dev: *mut clock_event_device, freq: u32) -> c_int;
    fn lupos_ce_fix_cpumask(dev: *mut clock_event_device);
    fn lupos_ce_warn_state(state: c_uint);
    #[cfg(CONFIG_GENERIC_CLOCKEVENTS_COUPLED)]
    fn lupos_ce_set_next_coupled(dev: *mut clock_event_device, expires: i64) -> bool;
    #[cfg(CONFIG_GENERIC_CLOCKEVENTS_MIN_ADJUST)]
    fn lupos_ce_print_giving_up();
    #[cfg(CONFIG_GENERIC_CLOCKEVENTS_MIN_ADJUST)]
    fn lupos_ce_print_increased(name: *const c_char, min_delta_ns: u64);
}

/// The registered clock event devices. Protected by `clockevents_lock` in the helper file.
static mut CLOCKEVENT_DEVICES: list_head = list_head {
    next: addr_of_mut!(CLOCKEVENT_DEVICES),
    prev: addr_of_mut!(CLOCKEVENT_DEVICES),
};
/// Devices that were replaced and may be used elsewhere. Same lock.
static mut CLOCKEVENTS_RELEASED: list_head = list_head {
    next: addr_of_mut!(CLOCKEVENTS_RELEASED),
    prev: addr_of_mut!(CLOCKEVENTS_RELEASED),
};

#[repr(C)]
struct CeUnbind {
    ce: *mut clock_event_device,
    res: c_int,
}

/// `list_entry()` for `clock_event_device.list`.
unsafe fn device_of(entry: *mut list_head) -> *mut clock_event_device {
    // SAFETY: The caller passes the `list` field of a device.
    unsafe {
        entry
            .cast::<u8>()
            .sub(offset_of!(clock_event_device, list))
            .cast()
    }
}

unsafe fn state(dev: *mut clock_event_device) -> c_uint {
    // SAFETY: The caller passes a valid device.
    unsafe { (*dev).state_use_accessors as c_uint }
}

unsafe fn set_state(dev: *mut clock_event_device, state: c_uint) {
    // SAFETY: The caller passes a valid device.
    unsafe { (*dev).state_use_accessors = state as _ };
}

unsafe fn delta2ns(latch: usize, evt: *mut clock_event_device, ismax: bool) -> u64 {
    // SAFETY: The caller passes a valid device.
    unsafe {
        let shift = (*evt).shift;
        let mut clc = (latch as u64).wrapping_shl(shift);

        if warn_on!((*evt).mult == 0) {
            (*evt).mult = 1;
        }
        let mult = u64::from((*evt).mult);
        let rnd = mult - 1;

        // Upper bound sanity check. If the backwards conversion is not equal latch, the above
        // shift overflowed.
        if clc.wrapping_shr(shift) != latch as u64 {
            clc = !0;
        }

        // Scaled math oddities:
        //
        // For mult <= (1 << shift) we can safely add mult - 1 to prevent integer rounding loss. So
        // the backwards conversion from nsec to device ticks will be correct.
        //
        // For mult > (1 << shift), i.e. device frequency is > 1GHz we need to be careful. Adding
        // mult - 1 will result in a value which when converted back to device ticks can be larger
        // than latch by up to (mult - 1) >> shift. For the min_delta calculation we still want to
        // apply this in order to stay above the minimum device ticks limit. For the upper limit we
        // would end up with a latch value larger than the upper limit of the device, so we omit
        // the add to stay below the device upper boundary.
        //
        // Also omit the add if it would overflow the u64 boundary.
        if !0 - clc > rnd && (!ismax || mult <= 1u64.wrapping_shl(shift)) {
            clc += rnd;
        }

        // Deltas less than 1usec are pointless noise.
        (clc / mult).max(1000)
    }
}

/// Convert a latch value (device ticks) to nanoseconds, bound checked.
///
/// # Safety
///
/// `evt` must be a valid clock event device.
#[no_mangle]
pub unsafe extern "C" fn clockevent_delta2ns(latch: usize, evt: *mut clock_event_device) -> u64 {
    // SAFETY: As the caller promises.
    unsafe { delta2ns(latch, evt, false) }
}

unsafe fn call_switch(dev: *mut clock_event_device, new: c_uint) -> c_int {
    // SAFETY: The caller passes a valid device; its callbacks take the device.
    unsafe {
        let features = (*dev).features;

        if features & FEAT_DUMMY != 0 {
            return 0;
        }

        // On state transitions clear the forced flag unconditionally.
        (*dev).next_event_forced = 0;

        // Transition with new state-specific callbacks.
        let callback = match new {
            // A detached device is getting replaced: shut it down.
            STATE_DETACHED | STATE_SHUTDOWN => (*dev).set_state_shutdown,
            STATE_PERIODIC => {
                // Core internal bug.
                if features & FEAT_PERIODIC == 0 {
                    return -ENOSYS;
                }
                (*dev).set_state_periodic
            }
            STATE_ONESHOT => {
                // Core internal bug.
                if features & FEAT_ONESHOT == 0 {
                    return -ENOSYS;
                }
                (*dev).set_state_oneshot
            }
            STATE_ONESHOT_STOPPED => {
                // Core internal bug.
                if state(dev) != STATE_ONESHOT {
                    lupos_ce_warn_state(state(dev));
                    return -EINVAL;
                }
                return match (*dev).set_state_oneshot_stopped {
                    Some(callback) => callback(dev),
                    None => -ENOSYS,
                };
            }
            _ => return -ENOSYS,
        };
        match callback {
            Some(callback) => callback(dev),
            None => 0,
        }
    }
}

/// Set the operating state of a clock event device.
///
/// # Safety
///
/// `dev` must be a valid device. Must be called with interrupts disabled.
#[no_mangle]
pub unsafe extern "C" fn clockevents_switch_state(dev: *mut clock_event_device, new: c_uint) {
    // SAFETY: As the caller promises.
    unsafe {
        if state(dev) == new || call_switch(dev, new) != 0 {
            return;
        }
        set_state(dev, new);

        // A nsec2cyc multiplicator of 0 is invalid and we'd crash on it, so fix it up and warn.
        if new == STATE_ONESHOT && warn_on!((*dev).mult == 0) {
            (*dev).mult = 1;
        }
    }
}

/// Shut down the device and clear `next_event`.
///
/// # Safety
///
/// As for `clockevents_switch_state()`.
#[no_mangle]
pub unsafe extern "C" fn clockevents_shutdown(dev: *mut clock_event_device) {
    // SAFETY: As the caller promises.
    unsafe {
        clockevents_switch_state(dev, STATE_SHUTDOWN);
        (*dev).next_event = KTIME_MAX;
        (*dev).next_event_forced = 0;
    }
}

/// Resume the tick device before using it again.
///
/// # Safety
///
/// `dev` must be a valid device.
#[no_mangle]
pub unsafe extern "C" fn clockevents_tick_resume(dev: *mut clock_event_device) -> c_int {
    // SAFETY: As the caller promises.
    unsafe {
        match (*dev).tick_resume {
            Some(resume) => resume(dev),
            None => 0,
        }
    }
}

/// Raise the minimum delta of a device. Returns 0, or `-ETIME` when it reached the limit.
#[cfg(CONFIG_GENERIC_CLOCKEVENTS_MIN_ADJUST)]
unsafe fn increase_min_delta(dev: *mut clock_event_device) -> c_int {
    /// Limit min_delta to a jiffy.
    const MIN_DELTA_LIMIT: u64 = 1_000_000_000 / kernel::bindings::CONFIG_HZ as u64;

    // SAFETY: The caller passes a valid device.
    unsafe {
        // Nothing to do if we already reached the limit.
        if (*dev).min_delta_ns >= MIN_DELTA_LIMIT {
            lupos_ce_print_giving_up();
            (*dev).next_event = KTIME_MAX;
            return -ETIME;
        }

        let min = if (*dev).min_delta_ns < 5000 {
            5000
        } else {
            (*dev).min_delta_ns + ((*dev).min_delta_ns >> 1)
        };
        (*dev).min_delta_ns = min.min(MIN_DELTA_LIMIT);

        lupos_ce_print_increased((*dev).name, (*dev).min_delta_ns);
        0
    }
}

/// One try to program the device `delta` ns from now. True when done.
unsafe fn try_delta(dev: *mut clock_event_device, delta: i64) -> bool {
    // SAFETY: The caller passes a valid device.
    unsafe {
        (*dev).next_event = ktime_get().wrapping_add(delta);

        if state(dev) == STATE_SHUTDOWN {
            return true;
        }

        (*dev).retries = (*dev).retries.wrapping_add(1);
        set_next_event(dev, to_cycles(dev, delta)) == 0
    }
}

/// Set the device to the minimum delay. Returns 0, or `-ETIME` when the retry loop failed.
#[cfg(CONFIG_GENERIC_CLOCKEVENTS_MIN_ADJUST)]
unsafe fn program_min_delta(dev: *mut clock_event_device) -> c_int {
    let mut i = 0;

    loop {
        // SAFETY: The caller passes a valid device.
        unsafe {
            if try_delta(dev, (*dev).min_delta_ns as i64) {
                return 0;
            }
            i += 1;
            if i > 2 {
                // We tried 3 times to program the device with the given min_delta_ns. Try to
                // increase the minimum delta, if that fails as well get out of here.
                if increase_min_delta(dev) != 0 {
                    return -ETIME;
                }
                i = 0;
            }
        }
    }
}

/// Set the device to the minimum delay. Returns 0, or `-ETIME` when the retry loop failed.
#[cfg(not(CONFIG_GENERIC_CLOCKEVENTS_MIN_ADJUST))]
unsafe fn program_min_delta(dev: *mut clock_event_device) -> c_int {
    let mut delta: i64 = 0;

    for _ in 0..10 {
        // SAFETY: The caller passes a valid device.
        unsafe {
            delta = delta.wrapping_add((*dev).min_delta_ns as i64);
            if try_delta(dev, delta) {
                return 0;
            }
        }
    }
    -ETIME
}

unsafe fn to_cycles(dev: *mut clock_event_device, delta: i64) -> usize {
    // SAFETY: The caller passes a valid device.
    unsafe {
        (delta as u64)
            .wrapping_mul(u64::from((*dev).mult))
            .wrapping_shr((*dev).shift) as usize
    }
}

unsafe fn set_next_event(dev: *mut clock_event_device, cycles: usize) -> c_int {
    // SAFETY: A device that is programmed by delta has this callback.
    unsafe { (*dev).set_next_event.unwrap_unchecked()(cycles, dev) }
}

/// Reprogram the clock event device for the absolute (monotonic) time `expires`.
///
/// With `force` the minimum delay is programmed if `expires` can not be set. Returns 0, or
/// `-ETIME` when the event is in the past.
///
/// # Safety
///
/// `dev` must be a valid device. Must be called with interrupts disabled.
#[no_mangle]
pub unsafe extern "C" fn clockevents_program_event(
    dev: *mut clock_event_device,
    expires: i64,
    force: bool,
) -> c_int {
    // SAFETY: As the caller promises.
    unsafe {
        if warn_on_once!(expires < 0) {
            return -ETIME;
        }

        (*dev).next_event = expires;

        if state(dev) == STATE_SHUTDOWN {
            return 0;
        }

        // We must be in ONESHOT state here.
        if state(dev) != STATE_ONESHOT {
            lupos_ce_warn_state(state(dev));
        }

        // ktime_t based reprogramming for the broadcast hrtimer device.
        if (*dev).features & FEAT_HRTIMER != 0 {
            return (*dev).set_next_ktime.unwrap_unchecked()(expires, dev);
        }

        #[cfg(CONFIG_GENERIC_CLOCKEVENTS_COUPLED)]
        if (*dev).features & FEAT_CLOCKSOURCE_COUPLED != 0
            && lupos_ce_set_next_coupled(dev, expires)
        {
            return 0;
        }

        let delta = expires.wrapping_sub(ktime_get());

        // Required for tick_periodic() during early boot.
        if delta <= 0 && !force {
            return -ETIME;
        }

        if delta > (*dev).min_delta_ns as i64 {
            let delta = delta.min((*dev).max_delta_ns as i64);

            if set_next_event(dev, to_cycles(dev, delta)) == 0 {
                (*dev).next_event_forced = 0;
                return 0;
            }
        }

        if (*dev).next_event_forced != 0 {
            return 0;
        }

        if set_next_event(dev, (*dev).min_delta_ticks) != 0
            && (!force || program_min_delta(dev) != 0)
        {
            return -ETIME;
        }
        (*dev).next_event_forced = 1;
        0
    }
}

/// Called after a clockevent has been added which might have replaced a current regular or
/// broadcast device. A released normal device might be a suitable replacement for the current
/// broadcast device. Similarly a released broadcast device might be a suitable replacement for a
/// normal device.
unsafe fn notify_released() {
    let released = addr_of_mut!(CLOCKEVENTS_RELEASED);

    // SAFETY: The caller holds `clockevents_lock`.
    unsafe {
        // Keep iterating as long as tick_check_new_device() replaces a device.
        while (*released).next != released {
            let entry = (*released).next;

            lupos_ce_list_move(entry, addr_of_mut!(CLOCKEVENT_DEVICES));
            tick_check_new_device(device_of(entry));
        }
    }
}

/// Try to install a replacement clock event device.
unsafe fn replace(ced: *mut clock_event_device) -> c_int {
    let head = addr_of_mut!(CLOCKEVENT_DEVICES);
    let mut newdev: *mut clock_event_device = null_mut();

    // SAFETY: The caller holds `clockevents_lock`.
    unsafe {
        let mut entry = (*head).next;
        while entry != head {
            let dev = device_of(entry);

            entry = (*entry).next;
            if dev == ced
                || state(dev) != STATE_DETACHED
                || !tick_check_replacement(newdev, dev)
                || !lupos_ce_try_module_get((*dev).owner)
            {
                continue;
            }

            if !newdev.is_null() {
                module_put((*newdev).owner);
            }
            newdev = dev;
        }
        if newdev.is_null() {
            return -EBUSY;
        }
        tick_install_replacement(newdev);
        lupos_ce_list_del_init(addr_of_mut!((*ced).list));
    }
    0
}

/// Called with `clockevents_mutex` and `clockevents_lock` held.
unsafe fn try_unbind(ced: *mut clock_event_device, cpu: c_int) -> c_int {
    // SAFETY: The caller holds the locks.
    unsafe {
        // Fast track. Device is unused.
        if state(ced) == STATE_DETACHED {
            lupos_ce_list_del_init(addr_of_mut!((*ced).list));
            return 0;
        }

        if ced == (*tick_get_device(cpu)).evtdev {
            -EAGAIN
        } else {
            -EBUSY
        }
    }
}

/// SMP function call to unbind a device.
unsafe extern "C" fn unbind_on_cpu(arg: *mut c_void) {
    let cu = arg.cast::<CeUnbind>();

    // SAFETY: unbind() passes its `CeUnbind` and waits; interrupts are disabled here.
    unsafe {
        lupos_ce_lock();
        let mut res = try_unbind((*cu).ce, lupos_ce_smp_processor_id());
        if res == -EAGAIN {
            res = replace((*cu).ce);
        }
        (*cu).res = res;
        lupos_ce_unlock();
    }
}

/// Issues the SMP function call to unbind a per CPU device. Called with `clockevents_mutex` held.
unsafe fn unbind(ced: *mut clock_event_device, cpu: c_int) -> c_int {
    let mut cu = CeUnbind {
        ce: ced,
        res: -ENODEV,
    };
    let cu = addr_of_mut!(cu);

    // SAFETY: The call waits, so `cu` outlives its use.
    unsafe {
        smp_call_function_single(cpu, unbind_on_cpu, cu.cast(), 1);
        core::ptr::read_volatile(addr_of!((*cu).res))
    }
}

/// Unbind a clockevents device.
///
/// # Safety
///
/// `ced` must be a registered device.
#[no_mangle]
pub unsafe extern "C" fn clockevents_unbind_device(
    ced: *mut clock_event_device,
    cpu: c_int,
) -> c_int {
    // SAFETY: As the caller promises; the mutex is held around unbind().
    unsafe {
        lupos_ce_mutex_lock();
        let ret = unbind(ced, cpu);
        lupos_ce_mutex_unlock();
        ret
    }
}

/// Unbind the device called `name` from `cpu`, for the sysfs file.
///
/// # Safety
///
/// `name` must be a C string. Must be called without the locks.
#[cfg(CONFIG_SYSFS)]
#[no_mangle]
pub unsafe extern "C" fn lupos_ce_unbind_name(name: *const c_char, cpu: c_int) -> c_int {
    extern "C" {
        fn strcmp(a: *const c_char, b: *const c_char) -> c_int;
    }
    let head = addr_of_mut!(CLOCKEVENT_DEVICES);
    let mut ce: *mut clock_event_device = null_mut();
    let mut ret = -ENODEV;

    // SAFETY: The list is only used with the lock held.
    unsafe {
        lupos_ce_mutex_lock();
        let flags = lupos_ce_lock_irqsave();
        let mut entry = (*head).next;
        while entry != head {
            let iter = device_of(entry);

            if strcmp((*iter).name, name) == 0 {
                ret = try_unbind(iter, cpu);
                ce = iter;
                break;
            }
            entry = (*entry).next;
        }
        lupos_ce_unlock_irqrestore(flags);

        // We hold clockevents_mutex, so ce can't go away.
        if ret == -EAGAIN {
            ret = unbind(ce, cpu);
        }
        lupos_ce_mutex_unlock();
    }
    ret
}

/// Register a clock event device.
///
/// # Safety
///
/// `dev` must be a valid device that stays valid while registered.
#[no_mangle]
pub unsafe extern "C" fn clockevents_register_device(dev: *mut clock_event_device) {
    // SAFETY: As the caller promises.
    unsafe {
        // Initialize state to DETACHED.
        set_state(dev, STATE_DETACHED);
        lupos_ce_fix_cpumask(dev);

        let flags = lupos_ce_lock_irqsave();

        lupos_ce_list_add(addr_of_mut!((*dev).list), addr_of_mut!(CLOCKEVENT_DEVICES));
        tick_check_new_device(dev);
        notify_released();

        lupos_ce_unlock_irqrestore(flags);
    }
}

unsafe fn config(dev: *mut clock_event_device, freq: u32) {
    // SAFETY: The caller passes a valid device.
    unsafe {
        if (*dev).features & FEAT_ONESHOT == 0 {
            return;
        }

        // Calculate the maximum number of seconds we can sleep. Limit to 10 minutes for hardware
        // which can program more than 32bit ticks so we still get reasonable conversion values.
        let max_ticks = (*dev).max_delta_ticks;
        let mut sec = max_ticks as u64 / u64::from(freq);
        if sec == 0 {
            sec = 1;
        } else if sec > 600 && max_ticks > u32::MAX as usize {
            sec = 600;
        }

        // clockevents_calc_mult_shift()
        clocks_calc_mult_shift(
            addr_of_mut!((*dev).mult),
            addr_of_mut!((*dev).shift),
            1_000_000_000,
            freq,
            sec as u32,
        );
        (*dev).min_delta_ns = delta2ns((*dev).min_delta_ticks, dev, false);
        (*dev).max_delta_ns = delta2ns(max_ticks, dev, true);
    }
}

/// Configure and register a clock event device.
///
/// The deltas are the minimum and maximum clock ticks to program in oneshot mode. They can be 0
/// for devices which do not support oneshot mode.
///
/// # Safety
///
/// As for `clockevents_register_device()`.
#[no_mangle]
pub unsafe extern "C" fn clockevents_config_and_register(
    dev: *mut clock_event_device,
    freq: u32,
    min_delta: usize,
    max_delta: usize,
) {
    // SAFETY: As the caller promises.
    unsafe {
        (*dev).min_delta_ticks = min_delta;
        (*dev).max_delta_ticks = max_delta;
        config(dev, freq);
        clockevents_register_device(dev);
    }
}

/// `clockevents_update_freq()` for a device that is not the broadcast device.
///
/// # Safety
///
/// `dev` must be a valid device. Must be called with interrupts disabled.
#[no_mangle]
pub unsafe extern "C" fn __clockevents_update_freq(
    dev: *mut clock_event_device,
    freq: u32,
) -> c_int {
    // SAFETY: As the caller promises.
    unsafe {
        config(dev, freq);

        match state(dev) {
            STATE_ONESHOT => clockevents_program_event(dev, (*dev).next_event, false),
            STATE_PERIODIC => call_switch(dev, STATE_PERIODIC),
            _ => 0,
        }
    }
}

/// Update the frequency and reprogram a clock event device.
///
/// Must be called on the CPU for which the device delivers per CPU timer events. If called for the
/// broadcast device the core takes care of serialization. Returns 0, or `-ETIME` when the event is
/// in the past.
///
/// # Safety
///
/// `dev` must be a valid device.
#[no_mangle]
pub unsafe extern "C" fn clockevents_update_freq(dev: *mut clock_event_device, freq: u32) -> c_int {
    // SAFETY: As the caller promises.
    unsafe {
        let flags = lupos_ce_irq_save();
        let mut ret = lupos_ce_broadcast_update_freq(dev, freq);
        if ret == -ENODEV {
            ret = __clockevents_update_freq(dev, freq);
        }
        lupos_ce_irq_restore(flags);
        ret
    }
}

/// Noop handler when we shut down an event device.
#[no_mangle]
pub extern "C" fn clockevents_handle_noop(_dev: *mut clock_event_device) {}

/// Release `old` and request `new`; both can be NULL. Leaves the module reference of `old`.
///
/// # Safety
///
/// Must be called with `clockevents_lock` held and interrupts disabled.
#[no_mangle]
pub unsafe extern "C" fn __clockevents_exchange_device(
    old: *mut clock_event_device,
    new: *mut clock_event_device,
) {
    // SAFETY: As the caller promises.
    unsafe {
        // Caller releases a clock event device. We queue it into the released list and do a notify
        // add later.
        if !old.is_null() {
            clockevents_switch_state(old, STATE_DETACHED);
            lupos_ce_list_move(
                addr_of_mut!((*old).list),
                addr_of_mut!(CLOCKEVENTS_RELEASED),
            );
        }

        if !new.is_null() {
            warn_on!(state(new) != STATE_DETACHED);
            clockevents_shutdown(new);
        }
    }
}

/// Release and request clock devices; both can be NULL.
///
/// # Safety
///
/// Must be called with `clockevents_lock` held and interrupts disabled.
#[no_mangle]
pub unsafe extern "C" fn clockevents_exchange_device(
    old: *mut clock_event_device,
    new: *mut clock_event_device,
) {
    // SAFETY: As the caller promises.
    unsafe {
        __clockevents_exchange_device(old, new);
        if !old.is_null() {
            module_put((*old).owner);
        }
    }
}

/// Suspend clock devices, last registered device last.
///
/// # Safety
///
/// Must be called with one CPU online and interrupts disabled.
#[no_mangle]
pub unsafe extern "C" fn clockevents_suspend() {
    let head = addr_of_mut!(CLOCKEVENT_DEVICES);

    // SAFETY: Nothing changes the list, as the caller promises.
    unsafe {
        let mut entry = (*head).prev;
        while entry != head {
            let dev = device_of(entry);

            if let Some(suspend) = (*dev).suspend {
                if state(dev) != STATE_DETACHED {
                    suspend(dev);
                }
            }
            entry = (*entry).prev;
        }
    }
}

/// Resume clock devices.
///
/// # Safety
///
/// Must be called with one CPU online and interrupts disabled.
#[no_mangle]
pub unsafe extern "C" fn clockevents_resume() {
    let head = addr_of_mut!(CLOCKEVENT_DEVICES);

    // SAFETY: Nothing changes the list, as the caller promises.
    unsafe {
        let mut entry = (*head).next;
        while entry != head {
            let dev = device_of(entry);

            if let Some(resume) = (*dev).resume {
                if state(dev) != STATE_DETACHED {
                    resume(dev);
                }
            }
            entry = (*entry).next;
        }
    }
}

/// Shut down all clock events related to this CPU and take it out of the broadcast mechanism.
///
/// # Safety
///
/// Must be called by the dying CPU during teardown.
#[cfg(CONFIG_HOTPLUG_CPU)]
#[no_mangle]
pub unsafe extern "C" fn tick_offline_cpu(cpu: c_uint) {
    // SAFETY: The lists are only used with the lock held.
    unsafe {
        lupos_ce_lock();

        lupos_ce_broadcast_offline(cpu);
        tick_shutdown();

        // Unregister the clock event devices which were released above.
        let head = addr_of_mut!(CLOCKEVENTS_RELEASED);
        let mut entry = (*head).next;
        while entry != head {
            let next = (*entry).next;

            lupos_ce_list_del(entry);
            entry = next;
        }

        // Now check whether the CPU has left unused per cpu devices.
        let head = addr_of_mut!(CLOCKEVENT_DEVICES);
        let mut entry = (*head).next;
        while entry != head {
            let next = (*entry).next;
            let dev = device_of(entry);

            if lupos_ce_only_on_cpu((*dev).cpumask, cpu) && !lupos_ce_is_broadcast(dev) {
                warn_on!(state(dev) != STATE_DETACHED);
                lupos_ce_list_del(entry);
            }
            entry = next;
        }

        lupos_ce_unlock();
    }
}
