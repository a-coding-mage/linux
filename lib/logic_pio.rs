// SPDX-License-Identifier: GPL-2.0+
/*
 * Copyright (C) 2017 HiSilicon Limited, All Rights Reserved.
 * Author: Gabriele Paoloni <gabriele.paoloni@huawei.com>
 * Author: Zhichang Yuan <yuanzhichang@hisilicon.com>
 * Author: John Garry <john.garry@huawei.com>
 */

use core::ffi::{c_int, c_ulong, c_void};
use core::ptr::null_mut;

const EFAULT: c_int = 14;
const EEXIST: c_int = 17;
const EINVAL: c_int = 22;
const E2BIG: c_int = 7;

/// `LOGIC_PIO_INDIRECT`: Indirect IO flag.
const INDIRECT: c_ulong = 0;
/// `LOGIC_PIO_CPU_MMIO`: Memory-mapped IO flag.
const CPU_MMIO: c_ulong = 1;

/// `IO_SPACE_LIMIT`. Without indirect IO it is also `MMIO_UPPER_LIMIT`.
const IO_SPACE_LIMIT: u64 = 0xffff;
const SZ_64K: u64 = 0x10000;

/// `struct list_head`.
#[repr(C)]
pub struct List {
    next: *mut List,
    prev: *mut List,
}

/// `struct logic_pio_hwaddr`.
#[repr(C)]
pub struct Range {
    list: List,
    fwnode: *const c_void,
    hw_start: u64,
    io_start: u64,
    /// range size populated
    size: u64,
    flags: c_ulong,
    hostdata: *mut c_void,
    ops: *const c_void,
}

extern "C" {
    fn synchronize_rcu();

    // The unique hardware address list, its locks and changes, and the messages,
    // in logic_pio_helpers.c.
    static lupos_logic_pio_ranges: List;
    fn lupos_logic_pio_lock();
    fn lupos_logic_pio_unlock();
    fn lupos_logic_pio_read_lock();
    fn lupos_logic_pio_read_unlock();
    fn lupos_logic_pio_add(range: *mut Range);
    fn lupos_logic_pio_del(range: *mut Range);
    fn lupos_logic_pio_warn_size();
    fn lupos_logic_pio_err_pio(pio: c_ulong);
    fn lupos_logic_pio_err_range();
    fn lupos_logic_pio_err_size(size: *const u64, range_size: *const u64);
    fn lupos_logic_pio_err_addr(addr: *const u64);
}

/// Find the first range for which `found` is true.
///
/// # Safety
/// The caller holds the mutex or the RCU read lock.
#[inline]
unsafe fn find(mut found: impl FnMut(&Range) -> bool) -> *mut Range {
    let head = &raw const lupos_logic_pio_ranges;
    // SAFETY: Guaranteed by the caller. The list node is the first field of a range.
    unsafe {
        let mut pos = (&raw const (*head).next).read_volatile();

        while pos.cast_const() != head {
            let range = pos.cast::<Range>();
            if found(&*range) {
                return range;
            }
            pos = (&raw const (*pos).next).read_volatile();
        }
    }
    null_mut()
}

/// `find()` for readers.
fn find_rcu(found: impl FnMut(&Range) -> bool) -> *mut Range {
    // SAFETY: The read lock is held for the search.
    unsafe {
        lupos_logic_pio_read_lock();
        let range = find(found);
        lupos_logic_pio_read_unlock();
        range
    }
}

/// `in_range()`.
fn in_range(val: u64, start: u64, len: u64) -> bool {
    val.wrapping_sub(start) < len
}

/// Register logical PIO range for a host.
///
/// Returns 0 on success, the error code in case of failure.
/// If the range already exists, -EEXIST will be returned, which should be
/// considered a success.
///
/// Register a new IO range node in the IO range list.
///
/// # Safety
/// `new_range` is null or valid until it is unregistered.
#[no_mangle]
pub unsafe extern "C" fn logic_pio_register_range(new_range: *mut Range) -> c_int {
    if new_range.is_null() {
        return -EINVAL;
    }
    // SAFETY: Guaranteed by the caller.
    let new = unsafe { &mut *new_range };
    if new.fwnode.is_null() || new.size == 0 || (new.flags == INDIRECT && new.ops.is_null()) {
        return -EINVAL;
    }

    // SAFETY: Guaranteed by the caller; the mutex protects the list.
    unsafe {
        lupos_logic_pio_lock();
        let mut ret = place(new);
        if ret == 0 {
            lupos_logic_pio_add(new);
        } else if ret > 0 {
            ret = -ret;
        }
        lupos_logic_pio_unlock();
        ret
    }
}

/// Choose the place of a new range. Returns 0 or a positive error code.
///
/// # Safety
/// The caller holds the mutex.
unsafe fn place(new: &mut Range) -> c_int {
    let start = new.hw_start;
    let end = start.wrapping_add(new.size);
    let mut mmio_end = 0u64;
    let mut iio_sz = IO_SPACE_LIMIT;
    let mut ret = 0;

    // SAFETY: Guaranteed by the caller.
    unsafe {
        find(|range| {
            if range.fwnode == new.fwnode {
                // range already there
                ret = EEXIST;
            } else if range.flags == CPU_MMIO && new.flags == CPU_MMIO {
                // for MMIO ranges we need to check for overlap
                if start >= range.hw_start.wrapping_add(range.size) || end < range.hw_start {
                    mmio_end = range.io_start.wrapping_add(range.size);
                } else {
                    ret = EFAULT;
                }
            } else if range.flags == INDIRECT && new.flags == INDIRECT {
                iio_sz = iio_sz.wrapping_add(range.size);
            }
            ret != 0
        });
    }
    if ret != 0 {
        return ret;
    }

    // range not registered yet, check for available space
    let too_big = |start: u64, size: u64| start.wrapping_add(size).wrapping_sub(1) > IO_SPACE_LIMIT;
    match new.flags {
        CPU_MMIO => {
            if too_big(mmio_end, new.size) {
                // if it's too big check if 64K space can be reserved
                if too_big(mmio_end, SZ_64K) {
                    return E2BIG;
                }
                new.size = SZ_64K;
                // SAFETY: No conditions.
                unsafe { lupos_logic_pio_warn_size() };
            }
            new.io_start = mmio_end;
        }
        INDIRECT => {
            if too_big(iio_sz, new.size) {
                return E2BIG;
            }
            new.io_start = iio_sz;
        }
        // invalid flag
        _ => return EINVAL,
    }
    0
}

/// Unregister a previously-registered IO range node.
///
/// # Safety
/// `range` has been registered.
#[no_mangle]
pub unsafe extern "C" fn logic_pio_unregister_range(range: *mut Range) {
    // SAFETY: Guaranteed by the caller; the mutex protects the list.
    unsafe {
        lupos_logic_pio_lock();
        lupos_logic_pio_del(range);
        lupos_logic_pio_unlock();
        synchronize_rcu();
    }
}

/// Find logical PIO range for given FW node.
///
/// Returns pointer to node on success, NULL otherwise.
#[no_mangle]
pub extern "C" fn find_io_range_by_fwnode(fwnode: *const c_void) -> *mut Range {
    find_rcu(|range| range.fwnode == fwnode)
}

/// Translate logical PIO to HW address.
///
/// Returns HW address if valid, ~0 otherwise.
///
/// Translate the input logical PIO to the corresponding hardware address.
/// The input PIO should be unique in the whole logical PIO space.
#[no_mangle]
pub extern "C" fn logic_pio_to_hwaddr(pio: c_ulong) -> u64 {
    let range = find_rcu(|range| in_range(pio, range.io_start, range.size));

    // SAFETY: As in C, the caller makes sure that the range is not unregistered.
    unsafe {
        if range.is_null() {
            lupos_logic_pio_err_pio(pio);
            return !0;
        }
        let range = &*range;
        range
            .hw_start
            .wrapping_add(pio)
            .wrapping_sub(range.io_start)
    }
}

/// Translate HW address to logical PIO. `addr` is relative to the host.
///
/// Returns Logical PIO value if successful, ~0UL otherwise
#[no_mangle]
pub extern "C" fn logic_pio_trans_hwaddr(fwnode: *const c_void, addr: u64, size: u64) -> c_ulong {
    let range = find_io_range_by_fwnode(fwnode);

    // SAFETY: As in C, the caller makes sure that the range is not unregistered.
    unsafe {
        if range.is_null() || (*range).flags == CPU_MMIO {
            lupos_logic_pio_err_range();
            return !0;
        }
        let range = &*range;
        if range.size < size {
            lupos_logic_pio_err_size(&size, &range.size);
            return !0;
        }
        addr.wrapping_sub(range.hw_start)
            .wrapping_add(range.io_start)
    }
}

/// Translate a CPU address to logical PIO.
///
/// Returns Logical PIO value if successful, ~0UL otherwise
#[no_mangle]
pub extern "C" fn logic_pio_trans_cpuaddr(addr: u64) -> c_ulong {
    let mut cpuaddr = !0;
    let range = find_rcu(|range| {
        let found = range.flags == CPU_MMIO && in_range(addr, range.hw_start, range.size);

        if found {
            cpuaddr = addr
                .wrapping_sub(range.hw_start)
                .wrapping_add(range.io_start);
        }
        found
    });

    if range.is_null() {
        // SAFETY: `addr` is valid.
        unsafe { lupos_logic_pio_err_addr(&addr) };
    }
    cpuaddr
}
