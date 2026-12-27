// SPDX-License-Identifier: GPL-2.0-or-later
/* mpiutil.ac  -  Utility functions for MPI
 * Copyright (C) 1998, 1999 Free Software Foundation, Inc.
 *
 * This file is part of GnuPG.
 *
 * GnuPG is free software; you can redistribute it and/or modify
 * it under the terms of the GNU General Public License as published by
 * the Free Software Foundation; either version 2 of the License, or
 * (at your option) any later version.
 *
 * GnuPG is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU General Public License for more details.
 *
 * You should have received a copy of the GNU General Public License
 * along with this program; if not, write to the Free Software
 * Foundation, Inc., 59 Temple Place - Suite 330, Boston, MA 02111-1307, USA
 */

use super::internal::*;
use core::ffi::{c_int, c_uint};
use core::mem::size_of;
use core::ptr::null_mut;

/// Allocate a number with room for `nlimbs` limbs; its value is 0.
#[no_mangle]
pub extern "C" fn mpi_alloc(nlimbs: c_uint) -> Mpi {
    // SAFETY: The allocation has the size of the structure and is initialised
    // completely before use.
    unsafe {
        let a = lupos_mpi_kmalloc(size_of::<GcryMpi>()).cast::<GcryMpi>();
        if a.is_null() {
            return a;
        }

        let mut d = null_mut();
        if nlimbs != 0 {
            d = mpi_alloc_limb_space(nlimbs);
            if d.is_null() {
                lupos_mpi_kfree(a.cast());
                return null_mut();
            }
        }

        a.write(GcryMpi {
            alloced: nlimbs as c_int,
            nlimbs: 0,
            nbits: 0,
            sign: 0,
            flags: 0,
            d,
        });
        a
    }
}

/// Allocate `nlimbs` limbs without clearing them; `NULL` for no limbs.
#[no_mangle]
pub extern "C" fn mpi_alloc_limb_space(nlimbs: c_uint) -> LimbPtr {
    let len = nlimbs as usize * size_of::<Limb>();

    if len == 0 {
        return null_mut();
    }
    // SAFETY: Allocation has no preconditions here.
    unsafe { lupos_mpi_kmalloc(len).cast() }
}

/// Clear and free limbs.
///
/// # Safety
/// `a` is null or was allocated by this library.
#[no_mangle]
pub unsafe extern "C" fn mpi_free_limb_space(a: LimbPtr) {
    if !a.is_null() {
        // SAFETY: Guaranteed by the caller.
        unsafe { lupos_mpi_kfree_sensitive(a.cast()) };
    }
}

/// Replace the limbs of `a`.
///
/// # Safety
/// `a` is valid and takes ownership of `ap`, which has `nlimbs` limbs.
#[no_mangle]
pub unsafe extern "C" fn mpi_assign_limb_space(a: Mpi, ap: LimbPtr, nlimbs: c_uint) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        mpi_free_limb_space((*a).d);
        (*a).d = ap;
        (*a).alloced = nlimbs as c_int;
    }
}

/// Resize the array of A to NLIMBS. The additional space is cleared.
///
/// # Safety
/// `a` is a valid number.
#[no_mangle]
pub unsafe extern "C" fn mpi_resize(a: Mpi, nlimbs: c_uint) -> c_int {
    // SAFETY: `a` is valid and `d`, if set, has `alloced` limbs.
    unsafe {
        if nlimbs <= (*a).alloced as c_uint {
            return 0;
        }

        let p = lupos_mpi_kcalloc(nlimbs as usize, size_of::<Limb>()).cast::<Limb>();
        if p.is_null() {
            return -ENOMEM;
        }
        if !(*a).d.is_null() {
            core::ptr::copy_nonoverlapping((*a).d, p, (*a).alloced as usize);
            lupos_mpi_kfree_sensitive((*a).d.cast());
        }
        (*a).d = p;
        (*a).alloced = nlimbs as c_int;
    }
    0
}

/// Free a number.
///
/// # Safety
/// `a` is null or a valid number, which is not used again.
#[no_mangle]
pub unsafe extern "C" fn mpi_free(a: Mpi) {
    if a.is_null() {
        return;
    }

    // SAFETY: Guaranteed by the caller. Flag 4 only marks limbs that did not
    // come from mpi_alloc_limb_space(); both kinds are cleared and freed alike.
    unsafe {
        lupos_mpi_kfree_sensitive((*a).d.cast());
        if (*a).flags & !7 != 0 {
            lupos_mpi_invalid_flag();
        }
        lupos_mpi_kfree(a.cast());
    }
}

/// Copy a number transparently, without interpreting it.
///
/// # Safety
/// `a` is null or a valid number.
#[no_mangle]
pub unsafe extern "C" fn mpi_copy(a: Mpi) -> Mpi {
    if a.is_null() {
        return null_mut();
    }

    // SAFETY: `a` is valid and `b` gets room for all its limbs.
    unsafe {
        let b = mpi_alloc((*a).nlimbs as c_uint);
        if b.is_null() {
            return null_mut();
        }
        (*b).nlimbs = (*a).nlimbs;
        (*b).sign = (*a).sign;
        // Reset the immutable and constant flags.
        (*b).flags = (*a).flags & !(16 | 32);
        mpn_copy((*b).d, (*a).d, (*b).nlimbs);
        b
    }
}
