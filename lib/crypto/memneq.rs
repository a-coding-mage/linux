/*
 * Constant-time equality testing of memory regions.
 *
 * Authors:
 *
 *   James Yonan <james@openvpn.net>
 *   Daniel Borkmann <dborkman@redhat.com>
 *
 * This file is provided under a dual BSD/GPLv2 license.  When using or
 * redistributing this file, you may do so under either license.
 *
 * GPL LICENSE SUMMARY
 *
 * Copyright(c) 2013 OpenVPN Technologies, Inc. All rights reserved.
 *
 * This program is free software; you can redistribute it and/or modify
 * it under the terms of version 2 of the GNU General Public License as
 * published by the Free Software Foundation.
 *
 * This program is distributed in the hope that it will be useful, but
 * WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the GNU
 * General Public License for more details.
 *
 * You should have received a copy of the GNU General Public License
 * along with this program; if not, write to the Free Software
 * Foundation, Inc., 51 Franklin St - Fifth Floor, Boston, MA 02110-1301 USA.
 * The full GNU General Public License is included in this distribution
 * in the file called LICENSE.GPL.
 *
 * BSD LICENSE
 *
 * Copyright(c) 2013 OpenVPN Technologies, Inc. All rights reserved.
 *
 * Redistribution and use in source and binary forms, with or without
 * modification, are permitted provided that the following conditions
 * are met:
 *
 *   * Redistributions of source code must retain the above copyright
 *     notice, this list of conditions and the following disclaimer.
 *   * Redistributions in binary form must reproduce the above copyright
 *     notice, this list of conditions and the following disclaimer in
 *     the documentation and/or other materials provided with the
 *     distribution.
 *   * Neither the name of OpenVPN Technologies nor the names of its
 *     contributors may be used to endorse or promote products derived
 *     from this software without specific prior written permission.
 *
 * THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
 * "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
 * LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
 * A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
 * OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
 * SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
 * LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
 * DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
 * THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
 * (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
 * OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
 */

use core::arch::asm;
use core::ffi::{c_ulong, c_void};
use core::mem::size_of;

/// Keeps the compiler from knowing `neq`, so that it cannot leave a loop early
/// once the result is certain. This is what makes the time independent of the
/// data.
#[inline(always)]
fn hide(mut neq: c_ulong) -> c_ulong {
    // SAFETY: the template is empty.
    unsafe { asm!("/* {0} */", inout(reg) neq, options(nomem, nostack, preserves_flags)) };
    neq
}

/// Accumulates the difference of one `T` at `offset`.
///
/// # Safety
/// `a` and `b` are readable for a `T` at `offset`.
#[inline(always)]
unsafe fn step<T: Copy + core::ops::BitXor<Output = T>>(
    neq: c_ulong,
    a: *const u8,
    b: *const u8,
    offset: usize,
    widen: impl Fn(T) -> c_ulong,
) -> c_ulong {
    // SAFETY: the caller vouches for the range; the reads need no alignment.
    let diff = unsafe {
        a.add(offset).cast::<T>().read_unaligned() ^ b.add(offset).cast::<T>().read_unaligned()
    };
    hide(neq | widen(diff))
}

/* Generic path for arbitrary size */
#[inline(always)]
unsafe fn memneq_generic(a: *const u8, b: *const u8, size: usize) -> c_ulong {
    let mut neq = 0;
    let mut done = 0;

    // SAFETY: each step stays within `size`.
    unsafe {
        if cfg!(CONFIG_HAVE_EFFICIENT_UNALIGNED_ACCESS) {
            while size - done >= size_of::<c_ulong>() {
                neq = step::<c_ulong>(neq, a, b, done, |x| x);
                done += size_of::<c_ulong>();
            }
        }
        while done < size {
            neq = step::<u8>(neq, a, b, done, c_ulong::from);
            done += 1;
        }
    }
    neq
}

/* Loop-free fast-path for frequently used 16-byte size */
#[inline(always)]
unsafe fn memneq_16(a: *const u8, b: *const u8) -> c_ulong {
    let mut neq = 0;

    // SAFETY: the steps cover exactly 16 bytes.
    unsafe {
        if cfg!(CONFIG_HAVE_EFFICIENT_UNALIGNED_ACCESS) && size_of::<c_ulong>() == 8 {
            neq = step::<c_ulong>(neq, a, b, 0, |x| x);
            neq = step::<c_ulong>(neq, a, b, 8, |x| x);
        } else {
            for i in 0..16 {
                neq = step::<u8>(neq, a, b, i, c_ulong::from);
            }
        }
    }
    neq
}

/// Compare two areas of memory without leaking timing information,
/// and with special optimizations for common sizes.  Users should
/// not call this function directly, but should instead use
/// crypto_memneq defined in crypto/utils.h.
///
/// # Safety
/// `a` and `b` are readable for `size` bytes.
#[no_mangle]
#[inline(never)]
pub unsafe extern "C" fn __crypto_memneq(
    a: *const c_void,
    b: *const c_void,
    size: usize,
) -> c_ulong {
    // SAFETY: passed on from the caller.
    unsafe {
        match size {
            16 => memneq_16(a.cast(), b.cast()),
            _ => memneq_generic(a.cast(), b.cast(), size),
        }
    }
}
