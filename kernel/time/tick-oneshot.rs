// SPDX-License-Identifier: GPL-2.0
/*
 * This file contains functions which manage high resolution tick
 * related events.
 *
 * Copyright(C) 2005-2006, Linutronix GmbH, Thomas Gleixner <tglx@kernel.org>
 * Copyright(C) 2005-2007, Red Hat, Inc., Ingo Molnar
 * Copyright(C) 2006-2007, Timesys Corp., Thomas Gleixner
 */
use core::ffi::{c_int, c_uint};
use core::ptr::null;

use kernel::ffi::c_char;

use crate::layout::{clock_event_device, tick_device};

const EINVAL: c_int = 22;
const KTIME_MAX: i64 = i64::MAX;

const FEAT_ONESHOT: c_uint = 0x000002;
const FEAT_DUMMY: c_uint = 0x000010;

const STATE_ONESHOT: c_uint = 3;
const STATE_ONESHOT_STOPPED: c_uint = 4;

const TICKDEV_MODE_ONESHOT: c_uint = 1;

type Handler = Option<unsafe extern "C" fn(*mut clock_event_device)>;

#[allow(improper_ctypes)]
extern "C" {
    fn ktime_get() -> i64;
    #[cfg(CONFIG_HIGH_RES_TIMERS)]
    fn hrtimer_interrupt(dev: *mut clock_event_device);

    // In clockevents.c.
    fn clockevents_switch_state(dev: *mut clock_event_device, state: c_uint);
    fn clockevents_program_event(dev: *mut clock_event_device, expires: i64, force: bool) -> c_int;

    // In tick-oneshot_helpers.c.
    fn lupos_oneshot_device() -> *mut tick_device;
    fn lupos_oneshot_mode() -> c_uint;
    fn lupos_oneshot_broadcast_switch();
    fn lupos_oneshot_print_failed(present: bool, functional: bool, name: *const c_char);
}

/// Program the CPU local timer device for the next event, at `expires`.
///
/// `force` programs the minimum delay if the time has passed. Returns 0 or a negative error code.
///
/// # Safety
///
/// Must be called with interrupts disabled on a CPU that has a tick device.
#[no_mangle]
pub unsafe extern "C" fn tick_program_event(expires: i64, force: c_int) -> c_int {
    // SAFETY: As the caller promises.
    unsafe {
        let dev = (*lupos_oneshot_device()).evtdev;

        if expires == KTIME_MAX {
            // We don't need the clock event device any more, stop it.
            clockevents_switch_state(dev, STATE_ONESHOT_STOPPED);
            (*dev).next_event = KTIME_MAX;
            return 0;
        }

        if (*dev).state_use_accessors as c_uint == STATE_ONESHOT_STOPPED {
            // We need the clock event again, configure it in ONESHOT mode before using it.
            clockevents_switch_state(dev, STATE_ONESHOT);
        }

        clockevents_program_event(dev, expires, force != 0)
    }
}

/// Resume oneshot mode.
///
/// # Safety
///
/// As for `tick_program_event()`.
#[no_mangle]
pub unsafe extern "C" fn tick_resume_oneshot() {
    // SAFETY: As the caller promises.
    unsafe {
        let dev = (*lupos_oneshot_device()).evtdev;

        clockevents_switch_state(dev, STATE_ONESHOT);
        clockevents_program_event(dev, ktime_get(), true);
    }
}

/// Set up the event device for oneshot mode (hres or nohz).
///
/// Assigns the given handler as its event callback, and programs the device to trigger at the
/// specified next event time.
///
/// # Safety
///
/// `newdev` must be a valid device. Must be called with interrupts disabled.
#[no_mangle]
pub unsafe extern "C" fn tick_setup_oneshot(
    newdev: *mut clock_event_device,
    handler: Handler,
    next_event: i64,
) {
    // SAFETY: As the caller promises.
    unsafe {
        (*newdev).event_handler = handler;
        clockevents_switch_state(newdev, STATE_ONESHOT);
        clockevents_program_event(newdev, next_event, true);
    }
}

/// Switch to oneshot mode, with `handler` called on every event.
///
/// Returns 0, or `-EINVAL` if the tick device is not present, not functional, or does not support
/// oneshot mode.
///
/// # Safety
///
/// Must be called with interrupts disabled.
#[no_mangle]
pub unsafe extern "C" fn tick_switch_to_oneshot(handler: Handler) -> c_int {
    // SAFETY: The device belongs to this CPU and interrupts are disabled.
    unsafe {
        let td = lupos_oneshot_device();
        let dev = (*td).evtdev;

        if dev.is_null() {
            lupos_oneshot_print_failed(false, false, null());
            return -EINVAL;
        }
        let functional = (*dev).features & FEAT_DUMMY == 0;
        if (*dev).features & FEAT_ONESHOT == 0 || !functional {
            lupos_oneshot_print_failed(true, functional, (*dev).name);
            return -EINVAL;
        }

        (*td).mode = TICKDEV_MODE_ONESHOT;
        (*dev).event_handler = handler;
        clockevents_switch_state(dev, STATE_ONESHOT);
        lupos_oneshot_broadcast_switch();
        0
    }
}

/// Whether the system is in oneshot mode: 1 when either nohz or highres are enabled, otherwise 0.
#[no_mangle]
pub extern "C" fn tick_oneshot_mode_active() -> c_int {
    // SAFETY: The leaf reads the mode of this CPU with interrupts disabled.
    c_int::from(unsafe { lupos_oneshot_mode() } == TICKDEV_MODE_ONESHOT)
}

/// Switch to high resolution mode.
///
/// Returns 0, or `-EINVAL` if the tick device cannot switch.
///
/// # Safety
///
/// Must be called with interrupts disabled.
#[cfg(CONFIG_HIGH_RES_TIMERS)]
#[no_mangle]
pub unsafe extern "C" fn tick_init_highres() -> c_int {
    // SAFETY: As the caller promises.
    unsafe { tick_switch_to_oneshot(Some(hrtimer_interrupt)) }
}
