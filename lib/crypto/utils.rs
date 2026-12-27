// SPDX-License-Identifier: GPL-2.0-or-later
/*
 * Crypto library utility functions
 *
 * Copyright (c) 2006 Herbert Xu <herbert@gondor.apana.org.au>
 */

use core::ffi::c_uint;
use core::mem::size_of;

/// XOR `len` bytes from `src1` and `src2` together, writing the result to `dst`
/// (which may alias one of the sources). Don't call this directly; call
/// crypto_xor() or crypto_xor_cpy() instead.
///
/// The accesses are unaligned; the compiler splits them where the processor
/// needs that.
///
/// # Safety
/// All areas have `len` bytes.
#[no_mangle]
pub unsafe extern "C" fn __crypto_xor(
    mut dst: *mut u8,
    mut src1: *const u8,
    mut src2: *const u8,
    len: c_uint,
) {
    let mut len = len as usize;

    macro_rules! xor {
        ($t:ty) => {
            // SAFETY: At least the size of $t is left.
            unsafe {
                let l = src1.cast::<$t>().read_unaligned() ^ src2.cast::<$t>().read_unaligned();
                dst.cast::<$t>().write_unaligned(l);
                dst = dst.add(size_of::<$t>());
                src1 = src1.add(size_of::<$t>());
                src2 = src2.add(size_of::<$t>());
            }
            len -= size_of::<$t>();
        };
    }

    while len >= 8 {
        xor!(u64);
    }
    if len >= 4 {
        xor!(u32);
    }
    if len >= 2 {
        xor!(u16);
    }
    if len != 0 {
        // SAFETY: One byte is left.
        unsafe { *dst = *src1 ^ *src2 };
    }
}
