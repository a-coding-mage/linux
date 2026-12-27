// SPDX-License-Identifier: GPL-2.0
/*
 * objpool: ring-array based lockless MPMC/FIFO queues
 *
 * Copyright: wuqiang.matt@bytedance.com,mhiramat@kernel.org
 */

use core::ffi::{c_int, c_uint, c_ulong, c_void};
use core::mem::size_of;
use core::ptr::null_mut;

type Gfp = c_uint;
type InitObj = Option<unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_int>;
type Release = Option<unsafe extern "C" fn(*mut Pool, *mut c_void) -> c_int>;

const ENOMEM: c_int = 12;
const EAGAIN: c_int = 11;
const EINVAL: c_int = 22;

/// maximum numbers of total objects
const NR_OBJECT_MAX: c_int = 1 << 24;
/// maximum size of an object
const OBJECT_SIZE_MAX: c_int = 1 << 16;

/// `struct objpool_slot`: percpu ring array of objpool. The entries and then the
/// objects follow it.
#[repr(C)]
pub struct Slot {
    head: u32,
    tail: u32,
    last: u32,
    mask: u32,
}

/// `struct objpool_head`.
#[repr(C)]
pub struct Pool {
    obj_size: c_int,
    nr_objs: c_int,
    nr_possible_cpus: c_int,
    capacity: c_int,
    gfp: Gfp,
    /// `refcount_t`, only for the native leaves.
    refs: c_int,
    flags: c_ulong,
    cpu_slots: *mut *mut Slot,
    release: Release,
    context: *mut c_void,
}

extern "C" {
    fn kfree(p: *const c_void);
    fn kvfree(p: *const c_void);

    // CPU masks, the allocator, the reference count and objpool_pop(), in
    // objpool_helpers.c.
    fn lupos_objpool_cpu_possible(cpu: c_uint) -> bool;
    fn lupos_objpool_nr_cpus() -> c_uint;
    fn lupos_objpool_nr_possible_cpus() -> c_uint;
    fn lupos_objpool_gfp(gfp: Gfp) -> Gfp;
    fn lupos_objpool_alloc_array(size: usize, gfp: Gfp) -> *mut c_void;
    fn lupos_objpool_alloc_slot(size: usize, gfp: Gfp, cpu: c_uint) -> *mut c_void;
    fn lupos_objpool_ref_set(pool: *mut Pool, n: c_int);
    fn lupos_objpool_ref_sub_and_test(pool: *mut Pool, n: c_int) -> bool;
    fn lupos_objpool_pop(pool: *mut Pool) -> *mut c_void;
}

/// Initialize percpu objpool_slot.
///
/// # Safety
/// `slot` is zeroed and has room for the entries and `nodes` objects.
unsafe fn init_slot(
    pool: &mut Pool,
    slot: *mut Slot,
    nodes: usize,
    context: *mut c_void,
    objinit: InitObj,
) -> c_int {
    // SAFETY: Guaranteed by the caller. The entries begin right after the header,
    // and the objects right after the entries.
    unsafe {
        let entries = slot.add(1).cast::<*mut c_void>();
        let mut obj = entries.add(pool.capacity as usize).cast::<u8>();

        // initialize elements of percpu objpool_slot
        (*slot).mask = pool.capacity as u32 - 1;

        for _ in 0..nodes {
            if let Some(objinit) = objinit {
                let rc = objinit(obj.cast(), context);
                if rc != 0 {
                    return rc;
                }
            }
            let tail = (*slot).tail;
            *entries.add((tail & (*slot).mask) as usize) = obj.cast();
            obj = obj.add(pool.obj_size as usize);
            (*slot).tail = tail + 1;
            (*slot).last = tail + 1;
            pool.nr_objs += 1;
        }
    }
    0
}

/// Allocate and initialize percpu slots.
///
/// # Safety
/// `pool.cpu_slots` has a zeroed pointer for each CPU.
unsafe fn init_slots(
    pool: &mut Pool,
    nr_objs: c_int,
    context: *mut c_void,
    objinit: InitObj,
) -> c_int {
    let mut cpu_count = 0;

    // SAFETY: No conditions.
    for cpu in 0..unsafe { lupos_objpool_nr_cpus() } {
        // skip the cpu node which could never be present
        // SAFETY: `cpu` is less than the number of CPUs.
        if !unsafe { lupos_objpool_cpu_possible(cpu) } {
            continue;
        }

        // compute how many objects to be allocated with this slot
        let mut nodes = nr_objs / pool.nr_possible_cpus;
        if cpu_count < nr_objs % pool.nr_possible_cpus {
            nodes += 1;
        }
        cpu_count += 1;
        let nodes = nodes as usize;

        // here we allocate percpu-slot & objs together in a single
        // allocation to make it more compact, taking advantage of
        // warm caches and TLB hits.
        let size = size_of::<Slot>()
            + pool.capacity as usize * size_of::<*mut c_void>()
            + pool.obj_size as usize * nodes;

        // SAFETY: The array has a place for `cpu`, and the slot is zeroed and has
        // the size that init_slot() needs.
        let rc = unsafe {
            let slot = lupos_objpool_alloc_slot(size, pool.gfp, cpu).cast::<Slot>();
            if slot.is_null() {
                return -ENOMEM;
            }
            slot.cast::<u8>().write_bytes(0, size);
            *pool.cpu_slots.add(cpu as usize) = slot;

            // initialize the objpool_slot of cpu node i
            init_slot(pool, slot, nodes, context, objinit)
        };
        if rc != 0 {
            return rc;
        }
    }

    0
}

/// Cleanup all percpu slots of the object pool.
///
/// # Safety
/// `cpu_slots` is null or belongs to a pool that is not in use.
unsafe fn fini_slots(cpu_slots: *mut *mut Slot) {
    if cpu_slots.is_null() {
        return;
    }

    // SAFETY: Guaranteed by the caller. The array has a pointer for each CPU, null
    // if there is no slot.
    unsafe {
        for cpu in 0..lupos_objpool_nr_cpus() {
            kvfree((*cpu_slots.add(cpu as usize)).cast());
        }
        kfree(cpu_slots.cast());
    }
}

/// Initialize object pool and pre-allocate objects.
///
/// # Safety
/// `pool` is valid for writes, and the callbacks can be called.
#[no_mangle]
pub unsafe extern "C" fn objpool_init(
    pool: *mut Pool,
    nr_objs: c_int,
    object_size: c_int,
    gfp: Gfp,
    context: *mut c_void,
    objinit: InitObj,
    release: Release,
) -> c_int {
    // check input parameters
    if !(1..=NR_OBJECT_MAX).contains(&nr_objs) || !(1..=OBJECT_SIZE_MAX).contains(&object_size) {
        return -EINVAL;
    }

    // SAFETY: Guaranteed by the caller. A pool of zeroes is valid.
    let pool = unsafe {
        pool.write_bytes(0, 1);
        &mut *pool
    };

    // SAFETY: These have no conditions.
    unsafe {
        pool.nr_possible_cpus = lupos_objpool_nr_possible_cpus() as c_int;
        pool.gfp = lupos_objpool_gfp(gfp);
    }
    // align up to unsigned long size
    pool.obj_size = (object_size + 7) & !7;
    // capacity of percpu objpool_slot
    pool.capacity = (nr_objs as u32).next_power_of_two() as c_int;
    pool.context = context;
    pool.release = release;

    // SAFETY: The array has a pointer for each CPU, and nobody else uses the pool.
    unsafe {
        let slots_size = lupos_objpool_nr_cpus() as usize * size_of::<*mut Slot>();
        pool.cpu_slots = lupos_objpool_alloc_array(slots_size, pool.gfp).cast();
        if pool.cpu_slots.is_null() {
            return -ENOMEM;
        }

        // initialize per-cpu slots
        let rc = init_slots(pool, nr_objs, context, objinit);
        if rc != 0 {
            fini_slots(pool.cpu_slots);
        } else {
            lupos_objpool_ref_set(pool, pool.nr_objs + 1);
        }
        rc
    }
}

/// Release whole objpool forcely.
///
/// # Safety
/// `pool` is initialized and nobody uses it or its objects.
#[no_mangle]
pub unsafe extern "C" fn objpool_free(pool: *mut Pool) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if (*pool).cpu_slots.is_null() {
            return;
        }

        // release percpu slots
        fini_slots((*pool).cpu_slots);

        // call user's cleanup callback if provided
        if let Some(release) = (*pool).release {
            release(pool, (*pool).context);
        }
    }
}

/// Drop the allocated object, rather reclaim it to objpool.
///
/// # Safety
/// `pool` is null or initialized, and `obj` is null or one of its objects.
#[no_mangle]
pub unsafe extern "C" fn objpool_drop(obj: *mut c_void, pool: *mut Pool) -> c_int {
    if obj.is_null() || pool.is_null() {
        return -EINVAL;
    }

    // SAFETY: Guaranteed by the caller. Without references nobody uses the pool.
    unsafe {
        if lupos_objpool_ref_sub_and_test(pool, 1) {
            objpool_free(pool);
            return 0;
        }
    }

    -EAGAIN
}

/// Drop unused objects and defref objpool for releasing.
///
/// # Safety
/// `pool` is initialized and nobody returns objects to it.
#[no_mangle]
pub unsafe extern "C" fn objpool_fini(pool: *mut Pool) {
    let mut count = 1; // extra ref for objpool itself

    // SAFETY: Guaranteed by the caller. Without references nobody uses the pool.
    unsafe {
        // drop all remained objects from objpool
        while lupos_objpool_pop(pool) != null_mut() {
            count += 1;
        }

        if lupos_objpool_ref_sub_and_test(pool, count) {
            objpool_free(pool);
        }
    }
}
