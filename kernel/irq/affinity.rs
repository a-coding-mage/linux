// SPDX-License-Identifier: GPL-2.0
/*
 * Copyright (C) 2016 Thomas Gleixner.
 * Copyright (C) 2016-2017 Christoph Hellwig.
 */

use core::ffi::{c_uint, c_void};
use core::ptr::{null, null_mut};

use crate::layout::{cpumask, irq_affinity, irq_affinity_desc};

const MAX_SETS: usize = 4;

extern "C" {
    fn group_cpus_evenly(numgrps: c_uint, nummasks: *mut c_uint) -> *mut cpumask;
    fn kfree(p: *const c_void);

    // The allocator, masks and the warning, in affinity_helpers.c.
    fn lupos_affinity_alloc(nvecs: c_uint) -> *mut irq_affinity_desc;
    fn lupos_affinity_set(desc: *mut irq_affinity_desc, mask: *const cpumask);
    fn lupos_affinity_set_managed(desc: *mut irq_affinity_desc);
    fn lupos_affinity_possible_cpus() -> c_uint;
    fn lupos_affinity_warn_sets();
}

unsafe extern "C" fn default_calc_sets(affd: *mut irq_affinity, affvecs: c_uint) {
    // SAFETY: Only called with the description of `irq_create_affinity_masks()`.
    unsafe {
        (*affd).nr_sets = 1;
        (*affd).set_size[0] = affvecs;
    }
}

/// Create affinity masks for multiqueue spreading.
///
/// `nvecs` is the total number of vectors, and `affd` the description of the affinity
/// requirements. Returns the irq_affinity_desc pointer or NULL if allocation failed.
///
/// # Safety
/// `affd` is valid.
#[no_mangle]
pub unsafe extern "C" fn irq_create_affinity_masks(
    nvecs: c_uint,
    affd: *mut irq_affinity,
) -> *mut irq_affinity_desc {
    // SAFETY: Guaranteed by the caller. There are `nvecs` descriptions, and no more sets
    // and masks than vectors.
    unsafe {
        let (pre, post) = ((*affd).pre_vectors, (*affd).post_vectors);

        // Determine the number of vectors which need interrupt affinities
        // assigned. If the pre/post request exhausts the available vectors
        // then nothing to do here except for invoking the calc_sets()
        // callback so the device driver can adjust to the situation.
        let affvecs = if nvecs > pre.wrapping_add(post) {
            nvecs.wrapping_sub(pre).wrapping_sub(post)
        } else {
            0
        };

        // Simple invocations do not provide a calc_sets() callback. Install
        // the generic one.
        let calc_sets = *(*affd).calc_sets.get_or_insert(default_calc_sets);

        // Recalculate the sets
        calc_sets(affd, affvecs);

        let nr_sets = (*affd).nr_sets as usize;
        if nr_sets > MAX_SETS {
            lupos_affinity_warn_sets();
            return null_mut();
        }

        // Nothing to assign?
        if affvecs == 0 {
            return null_mut();
        }

        let masks = lupos_affinity_alloc(nvecs);
        if masks.is_null() {
            return null_mut();
        }
        let desc = |vec: c_uint| masks.wrapping_add(vec as usize);

        // The callback may have changed them.
        let (pre, post) = ((*affd).pre_vectors, (*affd).post_vectors);

        // Fill out vectors at the beginning that don't need affinity
        for vec in 0..pre {
            lupos_affinity_set(desc(vec), null());
        }

        // Spread on present CPUs starting from affd->pre_vectors. If we
        // have multiple sets, build each sets affinity mask separately.
        let mut used: c_uint = 0;
        for set in 0..nr_sets {
            let mut nr_masks = 0;
            let result = group_cpus_evenly((*affd).set_size[set], &mut nr_masks);

            if result.is_null() {
                kfree(masks.cast());
                return null_mut();
            }

            for j in 0..nr_masks {
                let vec = pre.wrapping_add(used).wrapping_add(j);
                lupos_affinity_set(desc(vec), result.wrapping_add(j as usize));
            }
            kfree(result.cast());

            used = used.wrapping_add(nr_masks);
        }

        // Fill out vectors at the end that don't need affinity
        for vec in pre.wrapping_add(used.min(affvecs))..nvecs {
            lupos_affinity_set(desc(vec), null());
        }

        // Mark the managed interrupts
        for vec in pre..nvecs.wrapping_sub(post) {
            lupos_affinity_set_managed(desc(vec));
        }

        masks
    }
}

/// Calculate the optimal number of vectors.
///
/// `minvec` and `maxvec` are the minimum and the maximum number of vectors available, and
/// `affd` is the description of the affinity requirements.
///
/// # Safety
/// `affd` is valid.
#[no_mangle]
pub unsafe extern "C" fn irq_calc_affinity_vectors(
    minvec: c_uint,
    maxvec: c_uint,
    affd: *const irq_affinity,
) -> c_uint {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let resv = (*affd).pre_vectors.wrapping_add((*affd).post_vectors);

        if resv > minvec {
            return 0;
        }

        let max = maxvec.wrapping_sub(resv);
        let set_vecs = if (*affd).calc_sets.is_some() {
            max
        } else {
            lupos_affinity_possible_cpus()
        };

        resv.wrapping_add(set_vecs.min(max))
    }
}
