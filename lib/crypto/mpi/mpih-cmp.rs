// SPDX-License-Identifier: GPL-2.0-or-later
/*
 * MPI helper functions
 *
 * Copyright (C) 1994, 1996, 1998, 1999, 2000 Free Software Foundation, Inc.
 *
 * This file is part of GnuPG.
 */

use core::ffi::{c_int, c_ulong};

/// Compare OP1_PTR/OP1_SIZE with OP2_PTR/OP2_SIZE.
/// There are no restrictions on the relative sizes of
/// the two arguments.
/// Return 1 if OP1 > OP2, 0 if they are equal, and -1 if OP1 < OP2.
///
/// # Safety
/// Both areas have `size` limbs.
#[no_mangle]
pub unsafe extern "C" fn mpihelp_cmp(
    op1_ptr: *const c_ulong,
    op2_ptr: *const c_ulong,
    size: c_int,
) -> c_int {
    let mut i = size;

    while i > 0 {
        i -= 1;
        // SAFETY: 0 <= i < size.
        let (op1_word, op2_word) = unsafe { (*op1_ptr.add(i as usize), *op2_ptr.add(i as usize)) };
        if op1_word != op2_word {
            return if op1_word > op2_word { 1 } else { -1 };
        }
    }
    0
}
