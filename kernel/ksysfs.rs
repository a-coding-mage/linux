// SPDX-License-Identifier: GPL-2.0-only
/*
 * kernel/ksysfs.c - sysfs attributes in /sys/kernel, which
 * 		     are not related to any other subsystem
 *
 * Copyright (C) 2004 Kay Sievers <kay.sievers@vrfy.org>
 */
use core::ffi::{c_char, c_int};
use core::ptr::null_mut;
use core::sync::atomic::{AtomicI32, AtomicPtr, Ordering::Relaxed};

use crate::layout::{atomic64_t, attribute_group, bin_attribute, kobj_attribute, kobject};

const ENOENT: isize = 2;
const ENOMEM: c_int = 12;
const EEXIST: isize = 17;
const EINVAL: isize = 22;

#[allow(improper_ctypes)]
extern "C" {
    static uevent_seqnum: atomic64_t;
    static file_caps_enabled: c_int;
    /// The attributes, in ksysfs_helpers.c.
    static lupos_ksysfs_group: attribute_group;

    fn sysfs_emit(buf: *mut c_char, fmt: *const c_char, ...) -> c_int;
    fn kstrtoint(s: *const c_char, base: u32, res: *mut c_int) -> c_int;
    fn kobject_create_and_add(name: *const c_char, parent: *mut kobject) -> *mut kobject;
    fn kobject_put(kobj: *mut kobject);
    fn sysfs_create_group(kobj: *mut kobject, group: *const attribute_group) -> c_int;
    fn sysfs_remove_group(kobj: *mut kobject, group: *const attribute_group);
    fn sysfs_create_bin_file(kobj: *mut kobject, attr: *const bin_attribute) -> c_int;

    // In ksysfs_helpers.c.
    fn lupos_ksysfs_notes() -> *const bin_attribute;
    fn lupos_ksysfs_print_failed(error: c_int);
}

#[cfg(CONFIG_PROFILING)]
extern "C" {
    static prof_on: AtomicI32;

    fn profile_setup(string: *mut c_char) -> c_int;
    fn profile_init() -> c_int;
    fn create_proc_profile() -> c_int;
    fn lupos_ksysfs_profiling_lock();
    fn lupos_ksysfs_profiling_unlock();
}

#[cfg(CONFIG_VMCORE_INFO)]
extern "C" {
    fn paddr_vmcoreinfo_note() -> u64;
    fn lupos_ksysfs_note_size() -> u32;
}

/// /sys/kernel
#[no_mangle]
pub static kernel_kobj: AtomicPtr<kobject> = AtomicPtr::new(null_mut());

/// Define the functions that show an attribute, with `sysfs_emit()`.
macro_rules! show {
    ($($(#[$attr:meta])* $name:ident($format:literal $(, $value:expr)+);)+) => {$(
        $(#[$attr])*
        ///
        /// # Safety
        /// Called by sysfs, with a page for the text.
        #[no_mangle]
        pub unsafe extern "C" fn $name(
            _kobj: *mut kobject,
            _attr: *mut kobj_attribute,
            buf: *mut c_char,
        ) -> isize {
            // SAFETY: Guaranteed by the caller; the values have the types of the format.
            unsafe { sysfs_emit(buf, $format.as_ptr().cast() $(, $value)+) as isize }
        }
    )+};
}

show! {
    /// current uevent sequence number
    lupos_ksysfs_uevent_seqnum_show(
        c"%llu\n",
        (&raw const uevent_seqnum).cast::<i64>().read_volatile()
    );
    /// cpu byteorder
    lupos_ksysfs_cpu_byteorder_show(
        c"%s\n",
        if cfg!(target_endian = "little") { c"little" } else { c"big" }.as_ptr()
    );
    /// address bits
    lupos_ksysfs_address_bits_show(c"%zu\n", usize::BITS as usize);
    /// whether file capabilities are enabled
    lupos_ksysfs_fscaps_show(c"%d\n", file_caps_enabled);
    /// whether the kernel is profiled
    #[cfg(CONFIG_PROFILING)]
    lupos_ksysfs_profiling_show(c"%d\n", prof_on.load(Relaxed));
    /// where the information for crash dumps is
    #[cfg(CONFIG_VMCORE_INFO)]
    lupos_ksysfs_vmcoreinfo_show(
        c"%pa %x\n",
        &paddr_vmcoreinfo_note() as *const u64,
        lupos_ksysfs_note_size()
    );
    /// whether normal grace periods are expedited
    #[cfg(not(CONFIG_TINY_RCU))]
    lupos_ksysfs_rcu_expedited_show(c"%d\n", rcu_expedited.load(Relaxed));
    /// whether expedited grace periods are normal
    #[cfg(not(CONFIG_TINY_RCU))]
    lupos_ksysfs_rcu_normal_show(c"%d\n", rcu_normal.load(Relaxed));
}

/// Enable profiling, once.
///
/// # Safety
/// Called by sysfs, with a text that ends with a NUL.
#[cfg(CONFIG_PROFILING)]
#[no_mangle]
pub unsafe extern "C" fn lupos_ksysfs_profiling_store(
    _kobj: *mut kobject,
    _attr: *mut kobj_attribute,
    buf: *const c_char,
    count: usize,
) -> isize {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        // We need serialization, for profile_setup() initializes prof_on
        // value and profile_init() must not reallocate prof_buffer after
        // once allocated.
        lupos_ksysfs_profiling_lock();
        let ret = if prof_on.load(Relaxed) != 0 {
            -EEXIST
        } else {
            // This eventually calls into get_option() which
            // has a ton of callers and is not const.  It is
            // easiest to cast it away here.
            profile_setup(buf.cast_mut());
            let mut ret = profile_init();
            if ret == 0 {
                ret = create_proc_profile();
            }
            if ret != 0 {
                ret as isize
            } else {
                count as isize
            }
        };
        lupos_ksysfs_profiling_unlock();
        ret
    }
}

/// Whether normal grace periods are expedited.
#[cfg(not(CONFIG_TINY_RCU))]
#[no_mangle]
pub static rcu_expedited: AtomicI32 = AtomicI32::new(0);

/// Whether expedited grace periods are normal.
#[cfg(not(CONFIG_TINY_RCU))]
#[no_mangle]
pub static rcu_normal: AtomicI32 = AtomicI32::new(0);

/// # Safety
/// `buf` ends with a NUL.
#[cfg(not(CONFIG_TINY_RCU))]
unsafe fn store(value: &AtomicI32, buf: *const c_char, count: usize) -> isize {
    // SAFETY: Guaranteed by the caller.
    if unsafe { kstrtoint(buf, 0, value.as_ptr()) } != 0 {
        return -EINVAL;
    }
    count as isize
}

/// Set whether normal grace periods are expedited.
///
/// # Safety
/// Called by sysfs, with a text that ends with a NUL.
#[cfg(not(CONFIG_TINY_RCU))]
#[no_mangle]
pub unsafe extern "C" fn lupos_ksysfs_rcu_expedited_store(
    _kobj: *mut kobject,
    _attr: *mut kobj_attribute,
    buf: *const c_char,
    count: usize,
) -> isize {
    // SAFETY: Guaranteed by the caller.
    unsafe { store(&rcu_expedited, buf, count) }
}

/// Set whether expedited grace periods are normal.
///
/// # Safety
/// Called by sysfs, with a text that ends with a NUL.
#[cfg(not(CONFIG_TINY_RCU))]
#[no_mangle]
pub unsafe extern "C" fn lupos_ksysfs_rcu_normal_store(
    _kobj: *mut kobject,
    _attr: *mut kobj_attribute,
    buf: *const c_char,
    count: usize,
) -> isize {
    // SAFETY: Guaranteed by the caller.
    unsafe { store(&rcu_normal, buf, count) }
}

/// Change the uevent helper program, used during early boot. The buffer is `helper`.
///
/// # Safety
/// `buf` has `count` bytes and `helper` has `size`.
#[no_mangle]
pub unsafe extern "C" fn lupos_ksysfs_set_uevent_helper(
    helper: *mut c_char,
    size: usize,
    buf: *const c_char,
    count: usize,
) -> isize {
    if count.wrapping_add(1) > size {
        return -ENOENT;
    }
    // SAFETY: Guaranteed by the caller; the text and the NUL fit.
    unsafe {
        helper.copy_from_nonoverlapping(buf, count);
        *helper.add(count) = 0;
        if count != 0 && *helper.add(count - 1) == b'\n' as c_char {
            *helper.add(count - 1) = 0;
        }
    }
    count as isize
}

/// # Safety
/// Called once, at boot.
#[link_section = ".init.text"]
unsafe fn create() -> Result<(), c_int> {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let kobj = kobject_create_and_add(c"kernel".as_ptr().cast(), null_mut());
        kernel_kobj.store(kobj, Relaxed);
        if kobj.is_null() {
            return Err(-ENOMEM);
        }

        let mut error = sysfs_create_group(kobj, &raw const lupos_ksysfs_group);
        if error == 0 {
            let notes = lupos_ksysfs_notes();
            if notes.is_null() {
                return Ok(());
            }
            error = sysfs_create_bin_file(kobj, notes);
            if error == 0 {
                return Ok(());
            }
            sysfs_remove_group(kobj, &raw const lupos_ksysfs_group);
        }
        kobject_put(kobj);
        Err(error)
    }
}

/// Create /sys/kernel.
///
/// # Safety
/// Called once, at boot.
#[no_mangle]
#[link_section = ".init.text"]
pub unsafe extern "C" fn ksysfs_init() {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if let Err(error) = create() {
            lupos_ksysfs_print_failed(error);
        }
    }
}
