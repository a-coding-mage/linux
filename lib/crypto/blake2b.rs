// SPDX-License-Identifier: GPL-2.0 OR MIT
/*
 * Copyright (C) 2015-2019 Jason A. Donenfeld <Jason@zx2c4.com>. All Rights Reserved.
 * Copyright 2025 Google LLC
 *
 * This is an implementation of the BLAKE2b hash and PRF functions.
 *
 * Information: https://blake2.net/
 */

use super::memzero::memzero_explicit;
use core::ffi::c_uint;

const BLOCK_SIZE: usize = 128;
const IV: [u64; 8] = [
    0x6a09e667f3bcc908,
    0xbb67ae8584caa73b,
    0x3c6ef372fe94f82b,
    0xa54ff53a5f1d36f1,
    0x510e527fade682d1,
    0x9b05688c2b3e6c1f,
    0x1f83d9abfb41bd6b,
    0x5be0cd19137e2179,
];

/// `struct blake2b_ctx`.
#[repr(C)]
pub struct Blake2bCtx {
    h: [u64; 8],
    t: [u64; 2],
    f: [u64; 2],
    buf: [u8; BLOCK_SIZE],
    buflen: c_uint,
    outlen: c_uint,
}

const SIGMA: [[u8; 16]; 12] = [
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
    [14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3],
    [11, 8, 12, 0, 5, 2, 15, 13, 10, 14, 3, 6, 7, 1, 9, 4],
    [7, 9, 3, 1, 13, 12, 11, 14, 2, 6, 5, 10, 4, 0, 15, 8],
    [9, 0, 5, 7, 2, 4, 10, 15, 14, 1, 11, 12, 6, 8, 3, 13],
    [2, 12, 6, 10, 0, 11, 8, 3, 4, 13, 7, 5, 15, 14, 1, 9],
    [12, 5, 1, 15, 14, 13, 4, 10, 0, 7, 6, 3, 9, 2, 8, 11],
    [13, 11, 7, 14, 12, 1, 3, 9, 5, 0, 15, 4, 8, 6, 2, 10],
    [6, 15, 14, 9, 11, 3, 0, 8, 12, 2, 13, 7, 1, 4, 10, 5],
    [10, 2, 8, 4, 7, 6, 1, 5, 15, 11, 9, 14, 3, 12, 13, 0],
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
    [14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3],
];

extern "C" {
    /// The compression function for this processor, in blake2b_helpers.c.
    fn lupos_blake2b_compress(ctx: *mut Blake2bCtx, data: *const u8, nblocks: usize, inc: u32);
}

/// The compression function without special instructions.
///
/// # Safety
/// `ctx` is initialised and `data`, which may be its buffer, has `nblocks`
/// blocks.
#[no_mangle]
pub unsafe extern "C" fn lupos_blake2b_compress_generic(
    ctx: *mut Blake2bCtx,
    data: *const u8,
    nblocks: usize,
    inc: u32,
) {
    // SAFETY: Guaranteed by the caller. The buffer is not in these fields.
    let (h, t, f) = unsafe { (&mut (*ctx).h, &mut (*ctx).t, &(*ctx).f) };

    for block in 0..nblocks {
        let mut m = [0; 16];
        // SAFETY: Guaranteed by the caller.
        let bytes = unsafe { &*data.add(block * BLOCK_SIZE).cast::<[u8; BLOCK_SIZE]>() };
        for (word, bytes) in m.iter_mut().zip(bytes.chunks_exact(8)) {
            *word = u64::from_le_bytes([
                bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
            ]);
        }

        let (count, carry) = t[0].overflowing_add(inc.into());
        t[0] = count;
        t[1] = t[1].wrapping_add(carry.into());

        let mut v = [
            h[0],
            h[1],
            h[2],
            h[3],
            h[4],
            h[5],
            h[6],
            h[7],
            IV[0],
            IV[1],
            IV[2],
            IV[3],
            IV[4] ^ t[0],
            IV[5] ^ t[1],
            IV[6] ^ f[0],
            IV[7] ^ f[1],
        ];

        macro_rules! g {
            ($r:literal, $i:literal, $a:literal, $b:literal, $c:literal, $d:literal) => {
                v[$a] = v[$a]
                    .wrapping_add(v[$b])
                    .wrapping_add(m[SIGMA[$r][2 * $i] as usize]);
                v[$d] = (v[$d] ^ v[$a]).rotate_right(32);
                v[$c] = v[$c].wrapping_add(v[$d]);
                v[$b] = (v[$b] ^ v[$c]).rotate_right(24);
                v[$a] = v[$a]
                    .wrapping_add(v[$b])
                    .wrapping_add(m[SIGMA[$r][2 * $i + 1] as usize]);
                v[$d] = (v[$d] ^ v[$a]).rotate_right(16);
                v[$c] = v[$c].wrapping_add(v[$d]);
                v[$b] = (v[$b] ^ v[$c]).rotate_right(63);
            };
        }
        // Unrolled, so that the SIGMA values are constants.
        macro_rules! rounds {
            ($($r:literal)*) => {$(
                g!($r, 0, 0, 4, 8, 12);
                g!($r, 1, 1, 5, 9, 13);
                g!($r, 2, 2, 6, 10, 14);
                g!($r, 3, 3, 7, 11, 15);
                g!($r, 4, 0, 5, 10, 15);
                g!($r, 5, 1, 6, 11, 12);
                g!($r, 6, 2, 7, 8, 13);
                g!($r, 7, 3, 4, 9, 14);
            )*};
        }
        rounds!(0 1 2 3 4 5 6 7 8 9 10 11);

        for i in 0..8 {
            h[i] ^= v[i] ^ v[i + 8];
        }
    }
}

/// # Safety
/// `ctx` is initialised and `input` has `inlen` bytes.
#[no_mangle]
pub unsafe extern "C" fn blake2b_update(
    ctx: *mut Blake2bCtx,
    mut input: *const u8,
    mut inlen: usize,
) {
    if inlen == 0 {
        return;
    }

    // SAFETY: Guaranteed by the caller; the buffer always holds the last data,
    // because its block is marked.
    unsafe {
        let buf = (&raw mut (*ctx).buf).cast::<u8>();
        let fill = BLOCK_SIZE - (*ctx).buflen as usize;

        if inlen > fill {
            buf.add((*ctx).buflen as usize)
                .copy_from_nonoverlapping(input, fill);
            lupos_blake2b_compress(ctx, buf, 1, BLOCK_SIZE as u32);
            (*ctx).buflen = 0;
            input = input.add(fill);
            inlen -= fill;
        }
        if inlen > BLOCK_SIZE {
            let nblocks = inlen.div_ceil(BLOCK_SIZE) - 1;

            lupos_blake2b_compress(ctx, input, nblocks, BLOCK_SIZE as u32);
            input = input.add(BLOCK_SIZE * nblocks);
            inlen -= BLOCK_SIZE * nblocks;
        }
        buf.add((*ctx).buflen as usize)
            .copy_from_nonoverlapping(input, inlen);
        (*ctx).buflen += inlen as c_uint;
    }
}

/// # Safety
/// `ctx` is initialised and `out` has room for the digest.
#[no_mangle]
pub unsafe extern "C" fn blake2b_final(ctx: *mut Blake2bCtx, out: *mut u8) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let buf = (&raw mut (*ctx).buf).cast::<u8>();
        let buflen = (*ctx).buflen as usize;

        (*ctx).f[0] = u64::MAX; // The last block.
        buf.add(buflen).write_bytes(0, BLOCK_SIZE - buflen); // Padding
        lupos_blake2b_compress(ctx, buf, 1, (*ctx).buflen);
        for word in &mut (*ctx).h {
            *word = word.to_le();
        }
        out.copy_from_nonoverlapping((&raw const (*ctx).h).cast(), (*ctx).outlen as usize);
        memzero_explicit(ctx);
    }
}
