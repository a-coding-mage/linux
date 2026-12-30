// SPDX-License-Identifier: GPL-2.0
/*
 * Emulate a local clock event device via a pseudo clock device.
 */
use core::ffi::{c_int, c_uint};
use core::ptr::{addr_of, addr_of_mut};

use crate::layout::{clock_event_device, cpumask, hrtimer, hrtimer_restart};

const FEAT_ONESHOT: c_uint = 0x000002;
const FEAT_HRTIMER: c_uint = 0x000080;
const CLOCK_MONOTONIC: c_int = 1;
const MODE_ABS_HARD: c_uint = 0x08;
const MODE_ABS_PINNED_HARD: c_uint = 0x0a;

type Device = *mut clock_event_device;

#[allow(improper_ctypes)]
extern "C" {
    static __cpu_possible_mask: cpumask;

    fn hrtimer_setup(
        timer: *mut hrtimer,
        function: unsafe extern "C" fn(*mut hrtimer) -> hrtimer_restart,
        clock: c_int,
        mode: c_uint,
    );
    fn hrtimer_start_range_ns(timer: *mut hrtimer, time: i64, range: u64, mode: c_uint);
    fn hrtimer_try_to_cancel(timer: *mut hrtimer) -> c_int;
    fn clockevents_register_device(dev: Device);

    // In tick-broadcast_helpers.c.
    fn lupos_bc_timer_cpu(timer: *const hrtimer) -> c_int;
}

/// The timer behind the device. Protected by `tick_broadcast_lock`.
// SAFETY: All zeroes is what C starts with; tick_setup_hrtimer_broadcast() sets it up.
static mut TIMER: hrtimer = unsafe { core::mem::zeroed() };

static mut DEVICE: clock_event_device = clock_event_device {
    name: c"bc_hrtimer".as_ptr().cast_mut().cast(),
    set_state_shutdown: Some(bc_shutdown),
    set_next_ktime: Some(bc_set_next),
    features: FEAT_ONESHOT | FEAT_HRTIMER,
    rating: 0,
    bound_on: -1,
    min_delta_ns: 1,
    max_delta_ns: i64::MAX as u64,
    min_delta_ticks: 1,
    max_delta_ticks: usize::MAX,
    mult: 1,
    shift: 0,
    cpumask: addr_of!(__cpu_possible_mask),
    // SAFETY: The rest is numbers, lists that registration sets up, and absent callbacks.
    ..unsafe { core::mem::zeroed() }
};

#[no_mangle] // Keeps the name in /proc/timer_list.
unsafe extern "C" fn bc_shutdown(_dev: Device) -> c_int {
    // Note, we cannot cancel the timer here as we might run into the following live lock
    // scenario:
    //
    // cpu 0                cpu1
    // lock(broadcast_lock);
    //                      hrtimer_interrupt()
    //                      bc_handler()
    //                         tick_handle_oneshot_broadcast();
    //                          lock(broadcast_lock);
    // hrtimer_cancel()
    //  wait_for_callback()
    //
    // SAFETY: The timer was set up before the device was registered.
    unsafe { hrtimer_try_to_cancel(addr_of_mut!(TIMER)) };
    0
}

/// This is called from the guts of the broadcast code when the cpu which is about to enter idle
/// has the earliest broadcast timer event.
#[no_mangle] // Keeps the name in /proc/timer_list.
unsafe extern "C" fn bc_set_next(expires: i64, dev: Device) -> c_int {
    // SAFETY: The timer was set up before the device was registered, and tick_broadcast_lock is
    // held.
    unsafe {
        // This is called either from enter/exit idle code or from the broadcast handler. In all
        // cases tick_broadcast_lock is held.
        //
        // hrtimer_cancel() cannot be called here neither from the broadcast handler nor from the
        // enter/exit idle code. The idle code can run into the problem described in
        // bc_shutdown() and the broadcast handler cannot wait for itself to complete for obvious
        // reasons.
        //
        // Each caller tries to arm the hrtimer on its own CPU, but if the hrtimer callback
        // function is currently running, then the start cannot move it and the timer stays on
        // the CPU on which it is assigned at the moment.
        hrtimer_start_range_ns(addr_of_mut!(TIMER), expires, 0, MODE_ABS_PINNED_HARD);

        // The core tick broadcast mode expects bound_on to be set correctly to prevent a CPU
        // which has the broadcast hrtimer armed from going deep idle.
        //
        // As tick_broadcast_lock is held, nothing can change the cpu base which was just
        // established above. So the below access is safe even without holding the hrtimer base
        // lock.
        (*dev).bound_on = lupos_bc_timer_cpu(addr_of!(TIMER));
    }
    0
}

#[no_mangle] // Keeps the name in /proc/timer_list.
unsafe extern "C" fn bc_handler(_timer: *mut hrtimer) -> hrtimer_restart {
    // SAFETY: The device got its handler before its timer was first started.
    unsafe {
        let dev = addr_of_mut!(DEVICE);

        (*dev).event_handler.unwrap_unchecked()(dev);
    }
    hrtimer_restart::HRTIMER_NORESTART
}

/// Register a broadcast device that uses a high resolution timer.
#[no_mangle]
pub extern "C" fn tick_setup_hrtimer_broadcast() {
    // SAFETY: Both live as long as the kernel.
    unsafe {
        hrtimer_setup(
            addr_of_mut!(TIMER),
            bc_handler,
            CLOCK_MONOTONIC,
            MODE_ABS_HARD,
        );
        clockevents_register_device(addr_of_mut!(DEVICE));
    }
}
