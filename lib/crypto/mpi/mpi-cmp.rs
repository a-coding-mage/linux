// SPDX-License-Identifier: GPL-2.0-or-later
/* mpi-cmp.c  -  MPI functions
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
use super::{mpi_normalize, mpihelp_cmp};
use core::ffi::{c_int, c_ulong};

/// Compare U with an unsigned integer.
///
/// # Safety
/// `u` is a valid number.
#[no_mangle]
pub unsafe extern "C" fn mpi_cmp_ui(u: Mpi, v: c_ulong) -> c_int {
    // SAFETY: Guaranteed by the caller; limb 0 exists when it is read.
    unsafe {
        mpi_normalize(u);
        if (*u).nlimbs == 0 {
            return if v == 0 { 0 } else { -1 };
        }
        if (*u).sign != 0 {
            return -1;
        }
        if (*u).nlimbs > 1 {
            return 1;
        }
        (*(*u).d).cmp(&v) as c_int
    }
}

/// Compare two numbers. Only the sign of the result has a meaning.
///
/// # Safety
/// Both arguments are valid numbers.
#[no_mangle]
pub unsafe extern "C" fn mpi_cmp(u: Mpi, v: Mpi) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        mpi_normalize(u);
        mpi_normalize(v);
        let (usize, vsize) = ((*u).nlimbs, (*v).nlimbs);
        let (uneg, vneg) = ((*u).sign != 0, (*v).sign != 0);

        if uneg != vneg {
            return if vneg { 1 } else { -1 };
        }
        let cmp = if usize != vsize {
            usize - vsize
        } else {
            mpihelp_cmp((*u).d, (*v).d, usize)
        };
        if uneg {
            -cmp
        } else {
            cmp
        }
    }
}
