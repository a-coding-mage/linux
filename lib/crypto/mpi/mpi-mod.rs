// SPDX-License-Identifier: GPL-2.0-or-later
/* mpi-mod.c -  Modular reduction
 * Copyright (C) 1998, 1999, 2001, 2002, 2003,
 *               2007  Free Software Foundation, Inc.
 *
 * This file is part of Libgcrypt.
 */

use super::internal::Mpi;
use super::mpi_fdiv_r;
use core::ffi::c_int;

/// REM = DIVIDEND mod DIVISOR, with the sign of the divisor.
///
/// # Safety
/// All arguments are valid numbers and the divisor is not 0.
#[no_mangle]
pub unsafe extern "C" fn mpi_mod(rem: Mpi, dividend: Mpi, divisor: Mpi) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe { mpi_fdiv_r(rem, dividend, divisor) }
}
