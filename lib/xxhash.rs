// SPDX-License-Identifier: GPL-2.0-only OR BSD-2-Clause
/*
 * xxHash - Extremely Fast Hash algorithm
 * Copyright (C) 2012-2016, Yann Collet.
 *
 * BSD 2-Clause License (http://www.opensource.org/licenses/bsd-license.php)
 *
 * Redistribution and use in source and binary forms, with or without
 * modification, are permitted provided that the following conditions are
 * met:
 *
 *   * Redistributions of source code must retain the above copyright
 *     notice, this list of conditions and the following disclaimer.
 *   * Redistributions in binary form must reproduce the above
 *     copyright notice, this list of conditions and the following disclaimer
 *     in the documentation and/or other materials provided with the
 *     distribution.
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
 *
 * This program is free software; you can redistribute it and/or modify it under
 * the terms of the GNU General Public License version 2 as published by the
 * Free Software Foundation. This program is dual-licensed; you may select
 * either version 2 of the GNU General Public License ("GPL") or BSD license
 * ("BSD").
 *
 * You can contact the author at:
 * - xxHash homepage: https://cyan4973.github.io/xxHash/
 * - xxHash source repository: https://github.com/Cyan4973/xxHash
 */

use core::ffi::{c_int, c_void};

const EINVAL: c_int = 22;

const PRIME32_1: u32 = 2654435761;
const PRIME32_2: u32 = 2246822519;
const PRIME32_3: u32 = 3266489917;
const PRIME32_4: u32 = 668265263;
const PRIME32_5: u32 = 374761393;

const PRIME64_1: u64 = 11400714785074694791;
const PRIME64_2: u64 = 14029467366897019727;
const PRIME64_3: u64 = 1609587929392839161;
const PRIME64_4: u64 = 9650029242287828579;
const PRIME64_5: u64 = 2870177450012600261;

/// `struct xxh64_state`.
#[repr(C)]
pub struct Xxh64State {
    total_len: u64,
    v1: u64,
    v2: u64,
    v3: u64,
    v4: u64,
    mem64: [u64; 4],
    memsize: u32,
}

/// # Safety
/// `p` has 4 bytes.
#[inline(always)]
unsafe fn le32(p: *const u8) -> u32 {
    // SAFETY: Guaranteed by the caller.
    u32::from_le(unsafe { p.cast::<u32>().read_unaligned() })
}

/// # Safety
/// `p` has 8 bytes.
#[inline(always)]
unsafe fn le64(p: *const u8) -> u64 {
    // SAFETY: Guaranteed by the caller.
    u64::from_le(unsafe { p.cast::<u64>().read_unaligned() })
}

#[inline(always)]
fn xxh32_round(seed: u32, input: u32) -> u32 {
    seed.wrapping_add(input.wrapping_mul(PRIME32_2))
        .rotate_left(13)
        .wrapping_mul(PRIME32_1)
}

/// The 32-bit hash of `len` bytes.
///
/// # Safety
/// `input` has `len` bytes.
#[no_mangle]
pub unsafe extern "C" fn xxh32(input: *const c_void, len: usize, seed: u32) -> u32 {
    let mut p = input.cast::<u8>();
    let mut left = len;
    let mut h32;

    // SAFETY: Guaranteed by the caller; `left` bytes are left at p.
    unsafe {
        if len >= 16 {
            let mut v1 = seed.wrapping_add(PRIME32_1).wrapping_add(PRIME32_2);
            let mut v2 = seed.wrapping_add(PRIME32_2);
            let mut v3 = seed;
            let mut v4 = seed.wrapping_sub(PRIME32_1);

            while left >= 16 {
                v1 = xxh32_round(v1, le32(p));
                v2 = xxh32_round(v2, le32(p.add(4)));
                v3 = xxh32_round(v3, le32(p.add(8)));
                v4 = xxh32_round(v4, le32(p.add(12)));
                p = p.add(16);
                left -= 16;
            }

            h32 = v1
                .rotate_left(1)
                .wrapping_add(v2.rotate_left(7))
                .wrapping_add(v3.rotate_left(12))
                .wrapping_add(v4.rotate_left(18));
        } else {
            h32 = seed.wrapping_add(PRIME32_5);
        }

        h32 = h32.wrapping_add(len as u32);

        while left >= 4 {
            h32 = h32
                .wrapping_add(le32(p).wrapping_mul(PRIME32_3))
                .rotate_left(17)
                .wrapping_mul(PRIME32_4);
            p = p.add(4);
            left -= 4;
        }
        while left > 0 {
            h32 = h32
                .wrapping_add(u32::from(*p).wrapping_mul(PRIME32_5))
                .rotate_left(11)
                .wrapping_mul(PRIME32_1);
            p = p.add(1);
            left -= 1;
        }
    }

    h32 ^= h32 >> 15;
    h32 = h32.wrapping_mul(PRIME32_2);
    h32 ^= h32 >> 13;
    h32 = h32.wrapping_mul(PRIME32_3);
    h32 ^ (h32 >> 16)
}

#[inline(always)]
fn xxh64_round(acc: u64, input: u64) -> u64 {
    acc.wrapping_add(input.wrapping_mul(PRIME64_2))
        .rotate_left(31)
        .wrapping_mul(PRIME64_1)
}

#[inline(always)]
fn xxh64_merge_round(acc: u64, val: u64) -> u64 {
    (acc ^ xxh64_round(0, val))
        .wrapping_mul(PRIME64_1)
        .wrapping_add(PRIME64_4)
}

/// Process all whole 32-byte stripes and return the number of bytes left.
///
/// # Safety
/// `p` has `len` bytes.
#[inline(always)]
unsafe fn stripes(v: &mut [u64; 4], mut p: *const u8, mut len: usize) -> usize {
    let [mut v1, mut v2, mut v3, mut v4] = *v;

    while len >= 32 {
        // SAFETY: At least 32 bytes are left.
        unsafe {
            v1 = xxh64_round(v1, le64(p));
            v2 = xxh64_round(v2, le64(p.add(8)));
            v3 = xxh64_round(v3, le64(p.add(16)));
            v4 = xxh64_round(v4, le64(p.add(24)));
            p = p.add(32);
        }
        len -= 32;
    }
    *v = [v1, v2, v3, v4];
    len
}

#[inline(always)]
fn converge([v1, v2, v3, v4]: [u64; 4]) -> u64 {
    let mut h64 = v1
        .rotate_left(1)
        .wrapping_add(v2.rotate_left(7))
        .wrapping_add(v3.rotate_left(12))
        .wrapping_add(v4.rotate_left(18));

    h64 = xxh64_merge_round(h64, v1);
    h64 = xxh64_merge_round(h64, v2);
    h64 = xxh64_merge_round(h64, v3);
    xxh64_merge_round(h64, v4)
}

#[inline(always)]
fn start(seed: u64) -> [u64; 4] {
    [
        seed.wrapping_add(PRIME64_1).wrapping_add(PRIME64_2),
        seed.wrapping_add(PRIME64_2),
        seed,
        seed.wrapping_sub(PRIME64_1),
    ]
}

/// Add the last bytes, fewer than 32, and mix the result.
///
/// # Safety
/// `p` has `left` bytes.
#[inline(always)]
unsafe fn finalize(mut h64: u64, mut p: *const u8, mut left: usize) -> u64 {
    // SAFETY: Guaranteed by the caller; `left` bytes are left at p.
    unsafe {
        while left >= 8 {
            h64 = (h64 ^ xxh64_round(0, le64(p)))
                .rotate_left(27)
                .wrapping_mul(PRIME64_1)
                .wrapping_add(PRIME64_4);
            p = p.add(8);
            left -= 8;
        }
        if left >= 4 {
            h64 = (h64 ^ u64::from(le32(p)).wrapping_mul(PRIME64_1))
                .rotate_left(23)
                .wrapping_mul(PRIME64_2)
                .wrapping_add(PRIME64_3);
            p = p.add(4);
            left -= 4;
        }
        while left > 0 {
            h64 = (h64 ^ u64::from(*p).wrapping_mul(PRIME64_5))
                .rotate_left(11)
                .wrapping_mul(PRIME64_1);
            p = p.add(1);
            left -= 1;
        }
    }

    h64 ^= h64 >> 33;
    h64 = h64.wrapping_mul(PRIME64_2);
    h64 ^= h64 >> 29;
    h64 = h64.wrapping_mul(PRIME64_3);
    h64 ^ (h64 >> 32)
}

/// The 64-bit hash of `len` bytes.
///
/// # Safety
/// `input` has `len` bytes.
#[no_mangle]
pub unsafe extern "C" fn xxh64(input: *const c_void, len: usize, seed: u64) -> u64 {
    let p = input.cast::<u8>();

    // SAFETY: Guaranteed by the caller.
    unsafe {
        let mut left = len;
        let h64 = if len >= 32 {
            let mut v = start(seed);
            left = stripes(&mut v, p, len);
            converge(v)
        } else {
            seed.wrapping_add(PRIME64_5)
        };

        finalize(h64.wrapping_add(len as u64), p.add(len - left), left)
    }
}

/// Start a hash.
///
/// # Safety
/// `state` is valid for writes.
#[no_mangle]
pub unsafe extern "C" fn xxh64_reset(state: *mut Xxh64State, seed: u64) {
    // SAFETY: Guaranteed by the caller. All-zero bytes are a valid state.
    unsafe {
        state.write_bytes(0, 1);
        [(*state).v1, (*state).v2, (*state).v3, (*state).v4] = start(seed);
    }
}

/// Add data to a hash.
///
/// # Safety
/// `state` is initialised and `input` is null or has `len` bytes.
#[no_mangle]
pub unsafe extern "C" fn xxh64_update(
    state: *mut Xxh64State,
    input: *const c_void,
    len: usize,
) -> c_int {
    if input.is_null() {
        return -EINVAL;
    }

    let mut p = input.cast::<u8>();
    let mut left = len;

    // SAFETY: Guaranteed by the caller; memsize is always less than 32.
    unsafe {
        let state = &mut *state;
        let mem = state.mem64.as_mut_ptr().cast::<u8>();
        let memsize = state.memsize as usize;

        state.total_len = state.total_len.wrapping_add(len as u64);

        if len < 32 - memsize {
            // Fill in tmp buffer.
            mem.add(memsize).copy_from_nonoverlapping(p, len);
            state.memsize += len as u32;
            return 0;
        }

        let mut v = [state.v1, state.v2, state.v3, state.v4];
        if memsize != 0 {
            // Tmp buffer is full.
            let fill = 32 - memsize;

            mem.add(memsize).copy_from_nonoverlapping(p, fill);
            stripes(&mut v, mem, 32);
            p = p.add(fill);
            left -= fill;
            state.memsize = 0;
        }

        let rest = stripes(&mut v, p, left);
        [state.v1, state.v2, state.v3, state.v4] = v;
        if rest != 0 {
            mem.copy_from_nonoverlapping(p.add(left - rest), rest);
            state.memsize = rest as u32;
        }
    }
    0
}

/// The hash of the data so far.
///
/// # Safety
/// `state` is initialised.
#[no_mangle]
pub unsafe extern "C" fn xxh64_digest(state: *const Xxh64State) -> u64 {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let state = &*state;
        let h64 = if state.total_len >= 32 {
            converge([state.v1, state.v2, state.v3, state.v4])
        } else {
            state.v3.wrapping_add(PRIME64_5)
        };

        finalize(
            h64.wrapping_add(state.total_len),
            state.mem64.as_ptr().cast(),
            state.memsize as usize,
        )
    }
}
