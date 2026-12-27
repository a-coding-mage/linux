// SPDX-License-Identifier: GPL-2.0

use core::ffi::{c_char, c_int, c_uint, c_void};

use crate::percpu::possible_cpus;

type Gfp = c_uint;

const ENOMEM: c_int = 12;

extern "C" {
    fn kvfree(p: *const c_void);

    // The type of the locks, in bucket_locks_helpers.c.
    fn lupos_bucket_locks_alloc(n: usize, gfp: Gfp) -> *mut c_void;
    fn lupos_bucket_locks_init(
        locks: *mut c_void,
        i: c_uint,
        name: *const c_char,
        key: *mut c_void,
    );
}

/// Allocate an array of spinlocks to be accessed by a hash. Two arguments indicate
/// the number of elements to allocate in the array. `max_size` gives the maximum
/// number of elements to allocate. `cpu_mult` gives the number of locks per CPU to
/// allocate. The size is rounded up to a power of 2 to be suitable as a hash table.
///
/// # Safety
/// `locks` and `locks_mask` are valid for writes, `name` is a string that is never
/// freed, and `key` is a lock class.
#[no_mangle]
pub unsafe extern "C" fn __alloc_bucket_spinlocks(
    locks: *mut *mut c_void,
    locks_mask: *mut c_uint,
    max_size: usize,
    cpu_mult: c_uint,
    gfp: Gfp,
    name: *const c_char,
    key: *mut c_void,
) -> c_int {
    let nr_pcpus = if cfg!(CONFIG_PROVE_LOCKING) {
        2
    } else {
        possible_cpus().count() as c_uint
    };
    // C compares `unsigned int`s, too.
    let max_size = max_size as c_uint;
    let size = if cpu_mult != 0 {
        nr_pcpus.min(64).wrapping_mul(cpu_mult).min(max_size)
    } else {
        max_size
    };

    // SAFETY: Guaranteed by the caller. The array has `size` locks.
    unsafe {
        let tlocks = lupos_bucket_locks_alloc(size as usize, gfp);
        if tlocks.is_null() {
            return -ENOMEM;
        }
        for i in 0..size {
            lupos_bucket_locks_init(tlocks, i, name, key);
        }

        *locks = tlocks;
        *locks_mask = size.wrapping_sub(1);
    }
    0
}

/// # Safety
/// `locks` comes from __alloc_bucket_spinlocks(), and nobody uses it.
#[no_mangle]
pub unsafe extern "C" fn free_bucket_spinlocks(locks: *mut c_void) {
    // SAFETY: Guaranteed by the caller.
    unsafe { kvfree(locks) }
}
