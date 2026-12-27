// SPDX-License-Identifier: GPL-2.0-only
/*
 * cpu_rmap.c: CPU affinity reverse-map support
 * Copyright 2011 Solarflare Communications Inc.
 */

use core::ffi::{c_int, c_uint, c_void};
use core::mem::offset_of;
use core::ptr::null_mut;

use crate::layout::irq_affinity_notify;
use crate::percpu::{cpus_in, nr_cpus, online_cpus, possible_cpus};

type Gfp = c_uint;

const ENOMEM: c_int = 12;
const ENOSPC: c_int = 28;

/// `CPU_RMAP_DIST_INF`.
const DIST_INF: u16 = 0xffff;

/// The object that is the nearest to a CPU.
#[repr(C)]
struct Near {
    index: u16,
    dist: u16,
}

/// `struct cpu_rmap`: CPU affinity reverse-map. The nearest object for each CPU
/// and then the pointers to the objects follow it.
#[repr(C)]
pub struct Rmap {
    /// `struct kref`, only for the native leaves.
    refcount: c_int,
    size: u16,
    obj: *mut *mut c_void,
}

extern "C" {
    fn kfree(p: *const c_void);
    fn irq_set_affinity_notifier(irq: c_uint, notify: *mut c_void) -> c_int;

    // The allocator, the reference count, the CPU topology and a message, in
    // cpu_rmap_helpers.c.
    fn lupos_cpu_rmap_zalloc(size: usize, gfp: Gfp) -> *mut c_void;
    fn lupos_cpu_rmap_zalloc_kernel(size: usize) -> *mut c_void;
    fn lupos_cpu_rmap_ref_init(rmap: *mut Rmap);
    fn lupos_cpu_rmap_ref_get(rmap: *mut Rmap);
    fn lupos_cpu_rmap_ref_put(rmap: *mut Rmap) -> bool;
    fn lupos_cpu_rmap_neighbours(cpu: c_uint, dist: c_uint) -> *const usize;
    fn lupos_cpu_rmap_warn(rc: c_int);
}

/// The nearest object of `cpu`.
///
/// # Safety
/// `rmap` is valid, `cpu` is less than the number of CPUs, and nobody else changes
/// the entry while the reference is in use.
#[inline]
unsafe fn near<'a>(rmap: *mut Rmap, cpu: c_uint) -> &'a mut Near {
    // SAFETY: Guaranteed by the caller.
    unsafe { &mut *rmap.add(1).cast::<Near>().add(cpu as usize) }
}

/// Allocate CPU affinity reverse-map for `size` objects.
#[no_mangle]
pub extern "C" fn alloc_cpu_rmap(size: c_uint, flags: Gfp) -> *mut Rmap {
    // This is a silly number of objects, and we use u16 indices.
    if size > 0xffff {
        return null_mut();
    }

    // Offset of object pointer array from base structure
    let obj_offset = (size_of::<Rmap>() + nr_cpus() as usize * size_of::<Near>())
        .next_multiple_of(size_of::<*mut c_void>());

    // SAFETY: The allocation has room for an entry for each CPU and the objects, and
    // nobody else uses it.
    unsafe {
        let rmap =
            lupos_cpu_rmap_zalloc(obj_offset + size as usize * size_of::<*mut c_void>(), flags)
                .cast::<Rmap>();
        if rmap.is_null() {
            return null_mut();
        }

        lupos_cpu_rmap_ref_init(rmap);
        (*rmap).obj = rmap.byte_add(obj_offset).cast();

        // Initially assign CPUs to objects on a rota, since we have
        // no idea where the objects are.  Use infinite distance, so
        // any object with known distance is preferable.  Include the
        // CPUs that are not present/online, since we definitely want
        // any newly-hotplugged CPUs to have some object assigned.
        for cpu in possible_cpus() {
            *near(rmap, cpu) = Near {
                index: (cpu % size) as u16,
                dist: DIST_INF,
            };
        }

        (*rmap).size = size as u16;
        rmap
    }
}

/// Internal helper to get a ref on a cpu_rmap
///
/// # Safety
/// `rmap` is valid.
#[no_mangle]
pub unsafe extern "C" fn cpu_rmap_get(rmap: *mut Rmap) {
    // SAFETY: Guaranteed by the caller.
    unsafe { lupos_cpu_rmap_ref_get(rmap) }
}

/// Release ref on a cpu_rmap. Returns 1 if that was the last one.
///
/// # Safety
/// `rmap` is valid, and the caller has a reference.
#[no_mangle]
pub unsafe extern "C" fn cpu_rmap_put(rmap: *mut Rmap) -> c_int {
    // SAFETY: Guaranteed by the caller. Nobody uses a map without references.
    unsafe {
        if !lupos_cpu_rmap_ref_put(rmap) {
            return 0;
        }
        kfree(rmap.cast());
    }
    1
}

/// Reevaluate nearest object for given CPU, comparing with the given neighbours at
/// the given distance.
///
/// # Safety
/// `rmap` is valid and `mask` is a CPU mask.
unsafe fn copy_neigh(rmap: *mut Rmap, cpu: c_uint, mask: *const usize, dist: u16) -> bool {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        for neigh in cpus_in(mask) {
            if near(rmap, cpu).dist > dist && near(rmap, neigh).dist <= dist {
                let index = near(rmap, neigh).index;
                *near(rmap, cpu) = Near { index, dist };
                return true;
            }
        }
    }
    false
}

/// Add object to a rmap. Return index of object or -ENOSPC if no free entry was
/// found.
///
/// # Safety
/// `rmap` is valid, and nobody else changes it.
#[no_mangle]
pub unsafe extern "C" fn cpu_rmap_add(rmap: *mut Rmap, obj: *mut c_void) -> c_int {
    // SAFETY: Guaranteed by the caller. There are `size` objects.
    unsafe {
        for index in 0..(*rmap).size {
            let slot = (*rmap).obj.add(usize::from(index));

            if (*slot).is_null() {
                *slot = obj;
                return c_int::from(index);
            }
        }
    }
    -ENOSPC
}

/// Update CPU rmap following a change of object affinity. `index` is the index of
/// the object, and `affinity` its new CPU affinity.
///
/// # Safety
/// `rmap` is valid, nobody else changes it, and `affinity` is a CPU mask.
#[no_mangle]
pub unsafe extern "C" fn cpu_rmap_update(
    rmap: *mut Rmap,
    index: u16,
    affinity: *const usize,
) -> c_int {
    let words = nr_cpus().div_ceil(usize::BITS) as usize;

    // SAFETY: Guaranteed by the caller. `update` has a bit for each CPU.
    unsafe {
        let update = lupos_cpu_rmap_zalloc_kernel(words * size_of::<usize>()).cast::<usize>();
        if update.is_null() {
            return -ENOMEM;
        }

        // Invalidate distance for all CPUs for which this used to be
        // the nearest object.  Mark those CPUs for update.
        for cpu in online_cpus() {
            if near(rmap, cpu).index == index {
                near(rmap, cpu).dist = DIST_INF;
                *update.add((cpu / usize::BITS) as usize) |= 1 << (cpu % usize::BITS);
            }
        }

        // Set distance to 0 for all CPUs in the new affinity mask.
        // Mark all CPUs within their NUMA nodes for update.
        for cpu in cpus_in(affinity) {
            *near(rmap, cpu) = Near { index, dist: 0 };
            let node = lupos_cpu_rmap_neighbours(cpu, 3);
            for i in 0..words {
                *update.add(i) |= *node.add(i);
            }
        }

        // Update distances based on topology: the threads of the core, the cores of
        // the package and the CPUs of the node.
        //
        // We could continue into NUMA node distances, but for now
        // we give up.
        for cpu in cpus_in(update) {
            for dist in 1..=3 {
                let mask = lupos_cpu_rmap_neighbours(cpu, dist);
                if copy_neigh(rmap, cpu, mask, dist as u16) {
                    break;
                }
            }
        }

        kfree(update.cast());
    }
    0
}

// Glue between IRQ affinity notifiers and CPU rmaps

#[repr(C)]
struct IrqGlue {
    notify: irq_affinity_notify,
    rmap: *mut Rmap,
    index: u16,
}

/// Free a CPU affinity reverse-map used for IRQs. Must be called in process context,
/// before freeing the IRQs.
///
/// # Safety
/// `rmap` is null, or a valid map whose objects come from irq_cpu_rmap_add().
#[no_mangle]
pub unsafe extern "C" fn free_irq_cpu_rmap(rmap: *mut Rmap) {
    if rmap.is_null() {
        return;
    }

    // SAFETY: Guaranteed by the caller.
    unsafe {
        for index in 0..(*rmap).size {
            let glue = (*(*rmap).obj.add(usize::from(index))).cast::<IrqGlue>();
            if !glue.is_null() {
                irq_set_affinity_notifier((*glue).notify.irq, null_mut());
            }
        }

        cpu_rmap_put(rmap);
    }
}

/// Callback for IRQ subsystem when IRQ affinity updated.
///
/// # Safety
/// `notify` is in an `IrqGlue` and `mask` is a CPU mask.
unsafe extern "C" fn irq_notify(notify: *mut c_void, mask: *const usize) {
    let glue = notify.cast::<IrqGlue>();

    // SAFETY: Guaranteed by the caller. `notify` is the first field.
    unsafe {
        let rc = cpu_rmap_update((*glue).rmap, (*glue).index, mask);
        if rc != 0 {
            lupos_cpu_rmap_warn(rc);
        }
    }
}

/// Reclaiming callback for IRQ subsystem.
///
/// # Safety
/// `kref` is in an `IrqGlue` that nobody uses.
unsafe extern "C" fn irq_release(kref: *mut c_void) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let offset = offset_of!(IrqGlue, notify) + offset_of!(irq_affinity_notify, kref);
        let glue = kref.byte_sub(offset).cast::<IrqGlue>();

        *(*(*glue).rmap).obj.add(usize::from((*glue).index)) = null_mut();
        cpu_rmap_put((*glue).rmap);
        kfree(glue.cast());
    }
}

/// Remove an IRQ from a CPU affinity reverse-map.
///
/// # Safety
/// The IRQ was added to a map.
#[no_mangle]
pub unsafe extern "C" fn irq_cpu_rmap_remove(_rmap: *mut Rmap, irq: c_int) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe { irq_set_affinity_notifier(irq as c_uint, null_mut()) }
}

/// Add an IRQ to a CPU affinity reverse-map.
///
/// This adds an IRQ affinity notifier that will update the reverse-map
/// automatically.
///
/// Must be called in process context, after the IRQ is allocated but before it is
/// bound with request_irq().
///
/// # Safety
/// `rmap` is valid.
#[no_mangle]
pub unsafe extern "C" fn irq_cpu_rmap_add(rmap: *mut Rmap, irq: c_int) -> c_int {
    // SAFETY: Guaranteed by the caller. The new glue is only used here until the
    // notifier is set, and the callbacks have the types that C expects.
    unsafe {
        let glue = lupos_cpu_rmap_zalloc_kernel(size_of::<IrqGlue>()).cast::<IrqGlue>();
        if glue.is_null() {
            return -ENOMEM;
        }
        (&raw mut (*glue).notify.notify)
            .cast::<unsafe extern "C" fn(*mut c_void, *const usize)>()
            .write(irq_notify);
        (&raw mut (*glue).notify.release)
            .cast::<unsafe extern "C" fn(*mut c_void)>()
            .write(irq_release);
        (*glue).rmap = rmap;
        cpu_rmap_get(rmap);

        let mut rc = cpu_rmap_add(rmap, glue.cast());
        if rc >= 0 {
            (*glue).index = rc as u16;
            rc = irq_set_affinity_notifier(irq as c_uint, glue.cast());
            if rc == 0 {
                return 0;
            }
            *(*rmap).obj.add(usize::from((*glue).index)) = null_mut();
        }

        cpu_rmap_put(rmap);
        kfree(glue.cast());
        rc
    }
}
