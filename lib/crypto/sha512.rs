// SPDX-License-Identifier: GPL-2.0-or-later
/*
 * SHA-384, SHA-512, HMAC-SHA384, and HMAC-SHA512 library functions
 *
 * Copyright (c) Jean-Luc Cooke <jlcooke@certainkey.com>
 * Copyright (c) Andrew McDonald <andrew@mcdonald.org.uk>
 * Copyright (c) 2003 Kyle McMartin <kyle@debian.org>
 * Copyright 2025 Google LLC
 */

use super::memzero::memzero_explicit;
use super::merkle_damgard::{self as md, MerkleDamgard};
use core::mem::MaybeUninit;

const SHA384_DIGEST_SIZE: usize = 48;
const SHA512_DIGEST_SIZE: usize = 64;
const SHA512_BLOCK_SIZE: usize = 128;

/// `struct sha512_block_state`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Sha512BlockState {
    h: [u64; 8],
}

/// `struct __sha512_ctx`, also `struct sha384_ctx` and `struct sha512_ctx`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Sha512Ctx {
    state: Sha512BlockState,
    bytecount_lo: u64,
    bytecount_hi: u64,
    buf: [u8; SHA512_BLOCK_SIZE],
}

/// `struct __hmac_sha512_key` and the structures that only contain it.
#[repr(C)]
pub struct HmacSha512Key {
    istate: Sha512BlockState,
    ostate: Sha512BlockState,
}

/// `struct __hmac_sha512_ctx` and the structures that only contain it.
#[repr(C)]
pub struct HmacSha512Ctx {
    sha_ctx: Sha512Ctx,
    ostate: Sha512BlockState,
}

static SHA384_IV: Sha512BlockState = Sha512BlockState {
    h: [
        0xcbbb9d5dc1059ed8,
        0x629a292a367cd507,
        0x9159015a3070dd17,
        0x152fecd8f70e5939,
        0x67332667ffc00b31,
        0x8eb44a8768581511,
        0xdb0c2e0d64f98fa7,
        0x47b5481dbefa4fa4,
    ],
};

static SHA512_IV: Sha512BlockState = Sha512BlockState {
    h: [
        0x6a09e667f3bcc908,
        0xbb67ae8584caa73b,
        0x3c6ef372fe94f82b,
        0xa54ff53a5f1d36f1,
        0x510e527fade682d1,
        0x9b05688c2b3e6c1f,
        0x1f83d9abfb41bd6b,
        0x5be0cd19137e2179,
    ],
};

static SHA512_K: [u64; 80] = [
    0x428a2f98d728ae22,
    0x7137449123ef65cd,
    0xb5c0fbcfec4d3b2f,
    0xe9b5dba58189dbbc,
    0x3956c25bf348b538,
    0x59f111f1b605d019,
    0x923f82a4af194f9b,
    0xab1c5ed5da6d8118,
    0xd807aa98a3030242,
    0x12835b0145706fbe,
    0x243185be4ee4b28c,
    0x550c7dc3d5ffb4e2,
    0x72be5d74f27b896f,
    0x80deb1fe3b1696b1,
    0x9bdc06a725c71235,
    0xc19bf174cf692694,
    0xe49b69c19ef14ad2,
    0xefbe4786384f25e3,
    0x0fc19dc68b8cd5b5,
    0x240ca1cc77ac9c65,
    0x2de92c6f592b0275,
    0x4a7484aa6ea6e483,
    0x5cb0a9dcbd41fbd4,
    0x76f988da831153b5,
    0x983e5152ee66dfab,
    0xa831c66d2db43210,
    0xb00327c898fb213f,
    0xbf597fc7beef0ee4,
    0xc6e00bf33da88fc2,
    0xd5a79147930aa725,
    0x06ca6351e003826f,
    0x142929670a0e6e70,
    0x27b70a8546d22ffc,
    0x2e1b21385c26c926,
    0x4d2c6dfc5ac42aed,
    0x53380d139d95b3df,
    0x650a73548baf63de,
    0x766a0abb3c77b2a8,
    0x81c2c92e47edaee6,
    0x92722c851482353b,
    0xa2bfe8a14cf10364,
    0xa81a664bbc423001,
    0xc24b8b70d0f89791,
    0xc76c51a30654be30,
    0xd192e819d6ef5218,
    0xd69906245565a910,
    0xf40e35855771202a,
    0x106aa07032bbd1b8,
    0x19a4c116b8d2d0c8,
    0x1e376c085141ab53,
    0x2748774cdf8eeb99,
    0x34b0bcb5e19b48a8,
    0x391c0cb3c5c95a63,
    0x4ed8aa4ae3418acb,
    0x5b9cca4f7763e373,
    0x682e6ff3d6b2b8a3,
    0x748f82ee5defb2fc,
    0x78a5636f43172f60,
    0x84c87814a1f0ab72,
    0x8cc702081a6439ec,
    0x90befffa23631e28,
    0xa4506cebde82bde9,
    0xbef9a3f7b2c67915,
    0xc67178f2e372532b,
    0xca273eceea26619c,
    0xd186b8c721c0c207,
    0xeada7dd6cde0eb1e,
    0xf57d4f7fee6ed178,
    0x06f067aa72176fba,
    0x0a637dc5a2c898a6,
    0x113f9804bef90dae,
    0x1b710b35131c471b,
    0x28db77f523047d84,
    0x32caab7b40c72493,
    0x3c9ebe0a15c9bebc,
    0x431d67c49c100d4c,
    0x4cc5d4becb3e42b6,
    0x597f299cfc657e2a,
    0x5fcb6fab3ad6faec,
    0x6c44198c4a475817,
];

extern "C" {
    /// The block function for this processor, in sha512_helpers.c.
    fn lupos_sha512_blocks(state: *mut Sha512BlockState, data: *const u8, nblocks: usize);
}

struct Sha512;

impl MerkleDamgard for Sha512 {
    type State = Sha512BlockState;
    const BLOCK_SIZE: usize = SHA512_BLOCK_SIZE;
    const LENGTH_SIZE: usize = 16;

    #[inline(always)]
    unsafe fn blocks(state: *mut Sha512BlockState, data: *const u8, nblocks: usize) {
        // SAFETY: Guaranteed by the caller.
        unsafe { lupos_sha512_blocks(state, data, nblocks) }
    }

    #[inline(always)]
    fn encode_length(bits: u128) -> [u8; 16] {
        bits.to_be_bytes()
    }

    #[inline(always)]
    unsafe fn store(state: *const Sha512BlockState, out: *mut u8, size: usize) {
        for i in 0..size / 8 {
            // SAFETY: Guaranteed by the caller; the digest has at most 8 words.
            unsafe {
                out.add(i * 8)
                    .cast::<[u8; 8]>()
                    .write_unaligned((*state).h[i].to_be_bytes());
            }
        }
    }
}

#[inline(always)]
fn ch(x: u64, y: u64, z: u64) -> u64 {
    z ^ (x & (y ^ z))
}

#[inline(always)]
fn maj(x: u64, y: u64, z: u64) -> u64 {
    (x & y) | (z & (x | y))
}

#[inline(always)]
fn e0(x: u64) -> u64 {
    x.rotate_right(28) ^ x.rotate_right(34) ^ x.rotate_right(39)
}

#[inline(always)]
fn e1(x: u64) -> u64 {
    x.rotate_right(14) ^ x.rotate_right(18) ^ x.rotate_right(41)
}

#[inline(always)]
fn s0(x: u64) -> u64 {
    x.rotate_right(1) ^ x.rotate_right(8) ^ (x >> 7)
}

#[inline(always)]
fn s1(x: u64) -> u64 {
    x.rotate_right(19) ^ x.rotate_right(61) ^ (x >> 6)
}

fn block_generic(state: &mut Sha512BlockState, data: &[u8; SHA512_BLOCK_SIZE], w: &mut [u64; 16]) {
    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state.h;

    for (word, bytes) in w.iter_mut().zip(data.chunks_exact(8)) {
        *word = u64::from_be_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ]);
    }

    for (i, k) in SHA512_K.chunks_exact(8).enumerate() {
        let base = (i & 1) * 8;

        if base == 0 && i != 0 {
            for j in 0..16 {
                w[j] = w[j]
                    .wrapping_add(s1(w[(j + 14) & 15]))
                    .wrapping_add(w[(j + 9) & 15])
                    .wrapping_add(s0(w[(j + 1) & 15]));
            }
        }

        macro_rules! round {
            ($i:literal, $a:ident, $b:ident, $c:ident, $d:ident,
             $e:ident, $f:ident, $g:ident, $h:ident) => {
                let t1 = $h
                    .wrapping_add(e1($e))
                    .wrapping_add(ch($e, $f, $g))
                    .wrapping_add(k[$i])
                    .wrapping_add(w[base + $i]);
                let t2 = e0($a).wrapping_add(maj($a, $b, $c));
                $d = $d.wrapping_add(t1);
                $h = t1.wrapping_add(t2);
            };
        }
        round!(0, a, b, c, d, e, f, g, h);
        round!(1, h, a, b, c, d, e, f, g);
        round!(2, g, h, a, b, c, d, e, f);
        round!(3, f, g, h, a, b, c, d, e);
        round!(4, e, f, g, h, a, b, c, d);
        round!(5, d, e, f, g, h, a, b, c);
        round!(6, c, d, e, f, g, h, a, b);
        round!(7, b, c, d, e, f, g, h, a);
    }

    for (word, v) in state.h.iter_mut().zip([a, b, c, d, e, f, g, h]) {
        *word = word.wrapping_add(v);
    }
}

/// The block function without special instructions.
///
/// # Safety
/// `data` has `nblocks` blocks and `nblocks` is not 0.
#[no_mangle]
pub unsafe extern "C" fn lupos_sha512_blocks_generic(
    state: *mut Sha512BlockState,
    data: *const u8,
    nblocks: usize,
) {
    let mut w = [0; 16];

    // SAFETY: Guaranteed by the caller.
    unsafe {
        for i in 0..nblocks {
            block_generic(
                &mut *state,
                &*data.add(i * SHA512_BLOCK_SIZE).cast(),
                &mut w,
            );
        }
        memzero_explicit(&mut w);
    }
}

/// # Safety
/// `ctx` is valid for writes.
#[inline(always)]
unsafe fn init(ctx: *mut Sha512Ctx, iv: &Sha512BlockState, initial_bytecount: u64) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        (*ctx).state = *iv;
        (*ctx).bytecount_lo = initial_bytecount;
        (*ctx).bytecount_hi = 0;
    }
}

/// # Safety
/// `ctx` is valid for writes.
#[no_mangle]
pub unsafe extern "C" fn sha384_init(ctx: *mut Sha512Ctx) {
    // SAFETY: Guaranteed by the caller.
    unsafe { init(ctx, &SHA384_IV, 0) }
}

/// # Safety
/// `ctx` is valid for writes.
#[no_mangle]
pub unsafe extern "C" fn sha512_init(ctx: *mut Sha512Ctx) {
    // SAFETY: Guaranteed by the caller.
    unsafe { init(ctx, &SHA512_IV, 0) }
}

/// # Safety
/// `ctx` is initialised and `data` has `len` bytes.
#[no_mangle]
pub unsafe extern "C" fn __sha512_update(ctx: *mut Sha512Ctx, data: *const u8, len: usize) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let partial = (*ctx).bytecount_lo as usize % SHA512_BLOCK_SIZE;
        let (count, carry) = (*ctx).bytecount_lo.overflowing_add(len as u64);

        (*ctx).bytecount_lo = count;
        if carry {
            (*ctx).bytecount_hi = (*ctx).bytecount_hi.wrapping_add(1);
        }
        md::update::<Sha512>(
            &raw mut (*ctx).state,
            (&raw mut (*ctx).buf).cast(),
            partial,
            data,
            len,
        );
    }
}

/// # Safety
/// `ctx` is initialised and `out`, which may be its buffer, has `digest_size`
/// bytes.
unsafe fn do_final(ctx: *mut Sha512Ctx, out: *mut u8, digest_size: usize) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let bytes = u128::from((*ctx).bytecount_hi) << 64 | u128::from((*ctx).bytecount_lo);
        let partial = (*ctx).bytecount_lo as usize % SHA512_BLOCK_SIZE;
        let bits = bytes << 3;

        md::finish::<Sha512>(
            &raw mut (*ctx).state,
            (&raw mut (*ctx).buf).cast(),
            partial,
            bits,
        );
        Sha512::store(&raw const (*ctx).state, out, digest_size);
    }
}

/// # Safety
/// `ctx` is initialised and `out` has room for the digest.
#[no_mangle]
pub unsafe extern "C" fn sha384_final(ctx: *mut Sha512Ctx, out: *mut u8) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        do_final(ctx, out, SHA384_DIGEST_SIZE);
        memzero_explicit(ctx);
    }
}

/// # Safety
/// `data` has `len` bytes and `out` has room for the digest.
#[no_mangle]
pub unsafe extern "C" fn sha384(data: *const u8, len: usize, out: *mut u8) {
    let mut ctx = MaybeUninit::uninit();
    let ctx = ctx.as_mut_ptr();

    // SAFETY: Guaranteed by the caller.
    unsafe {
        sha384_init(ctx);
        __sha512_update(ctx, data, len);
        sha384_final(ctx, out);
    }
}

/// # Safety
/// `ctx` is initialised and `out` has room for the digest.
#[no_mangle]
pub unsafe extern "C" fn sha512_final(ctx: *mut Sha512Ctx, out: *mut u8) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        do_final(ctx, out, SHA512_DIGEST_SIZE);
        memzero_explicit(ctx);
    }
}

/// # Safety
/// `data` has `len` bytes and `out` has room for the digest.
#[no_mangle]
pub unsafe extern "C" fn sha512(data: *const u8, len: usize, out: *mut u8) {
    let mut ctx = MaybeUninit::uninit();
    let ctx = ctx.as_mut_ptr();

    // SAFETY: Guaranteed by the caller.
    unsafe {
        sha512_init(ctx);
        __sha512_update(ctx, data, len);
        sha512_final(ctx, out);
    }
}

/// # Safety
/// `ctx` is valid for writes and `key` is prepared.
#[no_mangle]
pub unsafe extern "C" fn __hmac_sha512_init(ctx: *mut HmacSha512Ctx, key: *const HmacSha512Key) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        init(
            &raw mut (*ctx).sha_ctx,
            &(*key).istate,
            SHA512_BLOCK_SIZE as u64,
        );
        (*ctx).ostate = (*key).ostate;
    }
}

/// # Safety
/// `ctx` is initialised and `out` has `digest_size` bytes.
unsafe fn hmac_final(ctx: *mut HmacSha512Ctx, out: *mut u8, digest_size: usize) {
    // SAFETY: Guaranteed by the caller; the inner digest fits in the buffer.
    unsafe {
        let buf = (&raw mut (*ctx).sha_ctx.buf).cast();

        do_final(&raw mut (*ctx).sha_ctx, buf, digest_size);
        md::hmac_finish::<Sha512>(&raw mut (*ctx).ostate, buf, out, digest_size);
        memzero_explicit(ctx);
    }
}

/// # Safety
/// `key` is valid for writes and `raw_key` has `raw_key_len` bytes.
#[no_mangle]
pub unsafe extern "C" fn hmac_sha384_preparekey(
    key: *mut HmacSha512Key,
    raw_key: *const u8,
    raw_key_len: usize,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        md::hmac_prepare_key::<Sha512>(
            &raw mut (*key).istate,
            &raw mut (*key).ostate,
            raw_key,
            raw_key_len,
            &SHA384_IV,
            sha384,
        );
    }
}

/// # Safety
/// `ctx` is valid for writes and `raw_key` has `raw_key_len` bytes.
#[no_mangle]
pub unsafe extern "C" fn hmac_sha384_init_usingrawkey(
    ctx: *mut HmacSha512Ctx,
    raw_key: *const u8,
    raw_key_len: usize,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        md::hmac_prepare_key::<Sha512>(
            &raw mut (*ctx).sha_ctx.state,
            &raw mut (*ctx).ostate,
            raw_key,
            raw_key_len,
            &SHA384_IV,
            sha384,
        );
        (*ctx).sha_ctx.bytecount_lo = SHA512_BLOCK_SIZE as u64;
        (*ctx).sha_ctx.bytecount_hi = 0;
    }
}

/// # Safety
/// `ctx` is initialised and `out` has room for the digest.
#[no_mangle]
pub unsafe extern "C" fn hmac_sha384_final(ctx: *mut HmacSha512Ctx, out: *mut u8) {
    // SAFETY: Guaranteed by the caller.
    unsafe { hmac_final(ctx, out, SHA384_DIGEST_SIZE) }
}

/// # Safety
/// `key` is prepared, `data` has `data_len` bytes and `out` has room for the
/// digest.
#[no_mangle]
pub unsafe extern "C" fn hmac_sha384(
    key: *const HmacSha512Key,
    data: *const u8,
    data_len: usize,
    out: *mut u8,
) {
    let mut ctx = MaybeUninit::uninit();
    let ctx = ctx.as_mut_ptr();

    // SAFETY: Guaranteed by the caller.
    unsafe {
        __hmac_sha512_init(ctx, key);
        __sha512_update(&raw mut (*ctx).sha_ctx, data, data_len);
        hmac_sha384_final(ctx, out);
    }
}

/// # Safety
/// `raw_key` has `raw_key_len` bytes, `data` has `data_len` bytes and `out` has
/// room for the digest.
#[no_mangle]
pub unsafe extern "C" fn hmac_sha384_usingrawkey(
    raw_key: *const u8,
    raw_key_len: usize,
    data: *const u8,
    data_len: usize,
    out: *mut u8,
) {
    let mut ctx = MaybeUninit::uninit();
    let ctx = ctx.as_mut_ptr();

    // SAFETY: Guaranteed by the caller.
    unsafe {
        hmac_sha384_init_usingrawkey(ctx, raw_key, raw_key_len);
        __sha512_update(&raw mut (*ctx).sha_ctx, data, data_len);
        hmac_sha384_final(ctx, out);
    }
}

/// # Safety
/// `key` is valid for writes and `raw_key` has `raw_key_len` bytes.
#[no_mangle]
pub unsafe extern "C" fn hmac_sha512_preparekey(
    key: *mut HmacSha512Key,
    raw_key: *const u8,
    raw_key_len: usize,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        md::hmac_prepare_key::<Sha512>(
            &raw mut (*key).istate,
            &raw mut (*key).ostate,
            raw_key,
            raw_key_len,
            &SHA512_IV,
            sha512,
        );
    }
}

/// # Safety
/// `ctx` is valid for writes and `raw_key` has `raw_key_len` bytes.
#[no_mangle]
pub unsafe extern "C" fn hmac_sha512_init_usingrawkey(
    ctx: *mut HmacSha512Ctx,
    raw_key: *const u8,
    raw_key_len: usize,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        md::hmac_prepare_key::<Sha512>(
            &raw mut (*ctx).sha_ctx.state,
            &raw mut (*ctx).ostate,
            raw_key,
            raw_key_len,
            &SHA512_IV,
            sha512,
        );
        (*ctx).sha_ctx.bytecount_lo = SHA512_BLOCK_SIZE as u64;
        (*ctx).sha_ctx.bytecount_hi = 0;
    }
}

/// # Safety
/// `ctx` is initialised and `out` has room for the digest.
#[no_mangle]
pub unsafe extern "C" fn hmac_sha512_final(ctx: *mut HmacSha512Ctx, out: *mut u8) {
    // SAFETY: Guaranteed by the caller.
    unsafe { hmac_final(ctx, out, SHA512_DIGEST_SIZE) }
}

/// # Safety
/// `key` is prepared, `data` has `data_len` bytes and `out` has room for the
/// digest.
#[no_mangle]
pub unsafe extern "C" fn hmac_sha512(
    key: *const HmacSha512Key,
    data: *const u8,
    data_len: usize,
    out: *mut u8,
) {
    let mut ctx = MaybeUninit::uninit();
    let ctx = ctx.as_mut_ptr();

    // SAFETY: Guaranteed by the caller.
    unsafe {
        __hmac_sha512_init(ctx, key);
        __sha512_update(&raw mut (*ctx).sha_ctx, data, data_len);
        hmac_sha512_final(ctx, out);
    }
}

/// # Safety
/// `raw_key` has `raw_key_len` bytes, `data` has `data_len` bytes and `out` has
/// room for the digest.
#[no_mangle]
pub unsafe extern "C" fn hmac_sha512_usingrawkey(
    raw_key: *const u8,
    raw_key_len: usize,
    data: *const u8,
    data_len: usize,
    out: *mut u8,
) {
    let mut ctx = MaybeUninit::uninit();
    let ctx = ctx.as_mut_ptr();

    // SAFETY: Guaranteed by the caller.
    unsafe {
        hmac_sha512_init_usingrawkey(ctx, raw_key, raw_key_len);
        __sha512_update(&raw mut (*ctx).sha_ctx, data, data_len);
        hmac_sha512_final(ctx, out);
    }
}
