// SPDX-License-Identifier: GPL-2.0-or-later
/*
 * SHA-224, SHA-256, HMAC-SHA224, and HMAC-SHA256 library functions
 *
 * Copyright (c) Jean-Luc Cooke <jlcooke@certainkey.com>
 * Copyright (c) Andrew McDonald <andrew@mcdonald.org.uk>
 * Copyright (c) 2002 James Morris <jmorris@intercode.com.au>
 * Copyright (c) 2014 Red Hat Inc.
 * Copyright 2025 Google LLC
 */

use super::memzero::memzero_explicit;
use super::merkle_damgard::{self as md, MerkleDamgard};
use core::mem::MaybeUninit;

const SHA224_DIGEST_SIZE: usize = 28;
const SHA256_DIGEST_SIZE: usize = 32;
const SHA256_BLOCK_SIZE: usize = 64;

/// `struct sha256_block_state`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Sha256BlockState {
    h: [u32; 8],
}

/// `struct __sha256_ctx`, also `struct sha224_ctx` and `struct sha256_ctx`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Sha256Ctx {
    state: Sha256BlockState,
    bytecount: u64,
    buf: [u8; SHA256_BLOCK_SIZE],
}

/// `struct __hmac_sha256_key` and the structures that only contain it.
#[repr(C)]
pub struct HmacSha256Key {
    istate: Sha256BlockState,
    ostate: Sha256BlockState,
}

/// `struct __hmac_sha256_ctx` and the structures that only contain it.
#[repr(C)]
pub struct HmacSha256Ctx {
    sha_ctx: Sha256Ctx,
    ostate: Sha256BlockState,
}

static SHA224_IV: Sha256BlockState = Sha256BlockState {
    h: [
        0xc1059ed8, 0x367cd507, 0x3070dd17, 0xf70e5939, 0xffc00b31, 0x68581511, 0x64f98fa7,
        0xbefa4fa4,
    ],
};

static INITIAL_SHA256_CTX: Sha256Ctx = Sha256Ctx {
    state: Sha256BlockState {
        h: [
            0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
            0x5be0cd19,
        ],
    },
    bytecount: 0,
    buf: [0; SHA256_BLOCK_SIZE],
};

static SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

extern "C" {
    /// The block function for this processor, in sha256_helpers.c.
    fn lupos_sha256_blocks(state: *mut Sha256BlockState, data: *const u8, nblocks: usize);
    fn lupos_sha256_finup_2x_arch(
        ctx: *const Sha256Ctx,
        data1: *const u8,
        data2: *const u8,
        len: usize,
        out1: *mut u8,
        out2: *mut u8,
    ) -> bool;
    fn lupos_sha256_finup_2x_is_optimized_arch() -> bool;
}

struct Sha256;

impl MerkleDamgard for Sha256 {
    type State = Sha256BlockState;
    const BLOCK_SIZE: usize = SHA256_BLOCK_SIZE;
    const LENGTH_SIZE: usize = 8;

    #[inline(always)]
    unsafe fn blocks(state: *mut Sha256BlockState, data: *const u8, nblocks: usize) {
        // SAFETY: Guaranteed by the caller.
        unsafe { lupos_sha256_blocks(state, data, nblocks) }
    }

    #[inline(always)]
    fn encode_length(bits: u128) -> [u8; 16] {
        bits.to_be_bytes()
    }

    #[inline(always)]
    unsafe fn store(state: *const Sha256BlockState, out: *mut u8, size: usize) {
        for i in 0..size / 4 {
            // SAFETY: Guaranteed by the caller; the digest has at most 8 words.
            unsafe {
                out.add(i * 4)
                    .cast::<[u8; 4]>()
                    .write_unaligned((*state).h[i].to_be_bytes());
            }
        }
    }
}

#[inline(always)]
fn ch(x: u32, y: u32, z: u32) -> u32 {
    z ^ (x & (y ^ z))
}

#[inline(always)]
fn maj(x: u32, y: u32, z: u32) -> u32 {
    (x & y) | (z & (x | y))
}

#[inline(always)]
fn e0(x: u32) -> u32 {
    x.rotate_right(2) ^ x.rotate_right(13) ^ x.rotate_right(22)
}

#[inline(always)]
fn e1(x: u32) -> u32 {
    x.rotate_right(6) ^ x.rotate_right(11) ^ x.rotate_right(25)
}

#[inline(always)]
fn s0(x: u32) -> u32 {
    x.rotate_right(7) ^ x.rotate_right(18) ^ (x >> 3)
}

#[inline(always)]
fn s1(x: u32) -> u32 {
    x.rotate_right(17) ^ x.rotate_right(19) ^ (x >> 10)
}

fn block_generic(state: &mut Sha256BlockState, data: &[u8; SHA256_BLOCK_SIZE], w: &mut [u32; 16]) {
    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state.h;

    for (word, bytes) in w.iter_mut().zip(data.chunks_exact(4)) {
        *word = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    }

    for (i, k) in SHA256_K.chunks_exact(8).enumerate() {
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
pub unsafe extern "C" fn lupos_sha256_blocks_generic(
    state: *mut Sha256BlockState,
    data: *const u8,
    nblocks: usize,
) {
    let mut w = [0; 16];

    // SAFETY: Guaranteed by the caller.
    unsafe {
        for i in 0..nblocks {
            block_generic(
                &mut *state,
                &*data.add(i * SHA256_BLOCK_SIZE).cast(),
                &mut w,
            );
        }
        memzero_explicit(&mut w);
    }
}

/// # Safety
/// `ctx` is valid for writes.
#[inline(always)]
unsafe fn init(ctx: *mut Sha256Ctx, iv: &Sha256BlockState, initial_bytecount: u64) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        (*ctx).state = *iv;
        (*ctx).bytecount = initial_bytecount;
    }
}

/// # Safety
/// `ctx` is valid for writes.
#[no_mangle]
pub unsafe extern "C" fn sha224_init(ctx: *mut Sha256Ctx) {
    // SAFETY: Guaranteed by the caller.
    unsafe { init(ctx, &SHA224_IV, 0) }
}

/// # Safety
/// `ctx` is valid for writes.
#[no_mangle]
pub unsafe extern "C" fn sha256_init(ctx: *mut Sha256Ctx) {
    // SAFETY: Guaranteed by the caller.
    unsafe { init(ctx, &INITIAL_SHA256_CTX.state, 0) }
}

/// # Safety
/// `ctx` is initialised and `data` has `len` bytes.
#[no_mangle]
pub unsafe extern "C" fn __sha256_update(ctx: *mut Sha256Ctx, data: *const u8, len: usize) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let partial = (*ctx).bytecount as usize % SHA256_BLOCK_SIZE;

        (*ctx).bytecount = (*ctx).bytecount.wrapping_add(len as u64);
        md::update::<Sha256>(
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
unsafe fn do_final(ctx: *mut Sha256Ctx, out: *mut u8, digest_size: usize) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let partial = (*ctx).bytecount as usize % SHA256_BLOCK_SIZE;
        let bits = u128::from((*ctx).bytecount) << 3;

        md::finish::<Sha256>(
            &raw mut (*ctx).state,
            (&raw mut (*ctx).buf).cast(),
            partial,
            bits,
        );
        Sha256::store(&raw const (*ctx).state, out, digest_size);
    }
}

/// # Safety
/// `ctx` is initialised and `out` has room for the digest.
#[no_mangle]
pub unsafe extern "C" fn sha224_final(ctx: *mut Sha256Ctx, out: *mut u8) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        do_final(ctx, out, SHA224_DIGEST_SIZE);
        memzero_explicit(ctx);
    }
}

/// # Safety
/// `data` has `len` bytes and `out` has room for the digest.
#[no_mangle]
pub unsafe extern "C" fn sha224(data: *const u8, len: usize, out: *mut u8) {
    let mut ctx = MaybeUninit::uninit();
    let ctx = ctx.as_mut_ptr();

    // SAFETY: Guaranteed by the caller.
    unsafe {
        sha224_init(ctx);
        __sha256_update(ctx, data, len);
        sha224_final(ctx, out);
    }
}

/// # Safety
/// `ctx` is initialised and `out` has room for the digest.
#[no_mangle]
pub unsafe extern "C" fn sha256_final(ctx: *mut Sha256Ctx, out: *mut u8) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        do_final(ctx, out, SHA256_DIGEST_SIZE);
        memzero_explicit(ctx);
    }
}

/// # Safety
/// `data` has `len` bytes and `out` has room for the digest.
#[no_mangle]
pub unsafe extern "C" fn sha256(data: *const u8, len: usize, out: *mut u8) {
    let mut ctx = MaybeUninit::uninit();
    let ctx = ctx.as_mut_ptr();

    // SAFETY: Guaranteed by the caller.
    unsafe {
        sha256_init(ctx);
        __sha256_update(ctx, data, len);
        sha256_final(ctx, out);
    }
}

/// Sequential fallback implementation of sha256_finup_2x().
///
/// # Safety
/// As for [`sha256_finup_2x`], with a context.
#[inline(never)]
unsafe fn finup_2x_sequential(
    ctx: *const Sha256Ctx,
    data1: *const u8,
    data2: *const u8,
    len: usize,
    out1: *mut u8,
    out2: *mut u8,
) {
    let mut mut_ctx = MaybeUninit::uninit();
    let mut_ctx = mut_ctx.as_mut_ptr();

    // SAFETY: Guaranteed by the caller.
    unsafe {
        for (data, out) in [(data1, out1), (data2, out2)] {
            core::ptr::copy_nonoverlapping(ctx, mut_ctx, 1);
            __sha256_update(mut_ctx, data, len);
            do_final(mut_ctx, out, SHA256_DIGEST_SIZE);
        }
    }
}

/// Finish two messages that start with the data in `ctx`.
///
/// # Safety
/// `ctx` is null or initialised; `data1` and `data2` have `len` bytes, and
/// `out1` and `out2` have room for a digest.
#[no_mangle]
pub unsafe extern "C" fn sha256_finup_2x(
    mut ctx: *const Sha256Ctx,
    data1: *const u8,
    data2: *const u8,
    len: usize,
    out1: *mut u8,
    out2: *mut u8,
) {
    if ctx.is_null() {
        ctx = &INITIAL_SHA256_CTX;
    }

    // SAFETY: Guaranteed by the caller.
    unsafe {
        if !lupos_sha256_finup_2x_arch(ctx, data1, data2, len, out1, out2) {
            finup_2x_sequential(ctx, data1, data2, len, out1, out2);
        }
    }
}

/// Whether sha256_finup_2x() is faster than two single messages.
#[no_mangle]
pub extern "C" fn sha256_finup_2x_is_optimized() -> bool {
    // SAFETY: The function has no preconditions.
    unsafe { lupos_sha256_finup_2x_is_optimized_arch() }
}

/// # Safety
/// `ctx` is valid for writes and `key` is prepared.
#[no_mangle]
pub unsafe extern "C" fn __hmac_sha256_init(ctx: *mut HmacSha256Ctx, key: *const HmacSha256Key) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        init(
            &raw mut (*ctx).sha_ctx,
            &(*key).istate,
            SHA256_BLOCK_SIZE as u64,
        );
        (*ctx).ostate = (*key).ostate;
    }
}

/// # Safety
/// `ctx` is initialised and `out` has `digest_size` bytes.
unsafe fn hmac_final(ctx: *mut HmacSha256Ctx, out: *mut u8, digest_size: usize) {
    // SAFETY: Guaranteed by the caller; the inner digest fits in the buffer.
    unsafe {
        let buf = (&raw mut (*ctx).sha_ctx.buf).cast();

        do_final(&raw mut (*ctx).sha_ctx, buf, digest_size);
        md::hmac_finish::<Sha256>(&raw mut (*ctx).ostate, buf, out, digest_size);
        memzero_explicit(ctx);
    }
}

/// # Safety
/// `key` is valid for writes and `raw_key` has `raw_key_len` bytes.
#[no_mangle]
pub unsafe extern "C" fn hmac_sha224_preparekey(
    key: *mut HmacSha256Key,
    raw_key: *const u8,
    raw_key_len: usize,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        md::hmac_prepare_key::<Sha256>(
            &raw mut (*key).istate,
            &raw mut (*key).ostate,
            raw_key,
            raw_key_len,
            &SHA224_IV,
            sha224,
        );
    }
}

/// # Safety
/// `ctx` is valid for writes and `raw_key` has `raw_key_len` bytes.
#[no_mangle]
pub unsafe extern "C" fn hmac_sha224_init_usingrawkey(
    ctx: *mut HmacSha256Ctx,
    raw_key: *const u8,
    raw_key_len: usize,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        md::hmac_prepare_key::<Sha256>(
            &raw mut (*ctx).sha_ctx.state,
            &raw mut (*ctx).ostate,
            raw_key,
            raw_key_len,
            &SHA224_IV,
            sha224,
        );
        (*ctx).sha_ctx.bytecount = SHA256_BLOCK_SIZE as u64;
    }
}

/// # Safety
/// `ctx` is initialised and `out` has room for the digest.
#[no_mangle]
pub unsafe extern "C" fn hmac_sha224_final(ctx: *mut HmacSha256Ctx, out: *mut u8) {
    // SAFETY: Guaranteed by the caller.
    unsafe { hmac_final(ctx, out, SHA224_DIGEST_SIZE) }
}

/// # Safety
/// `key` is prepared, `data` has `data_len` bytes and `out` has room for the
/// digest.
#[no_mangle]
pub unsafe extern "C" fn hmac_sha224(
    key: *const HmacSha256Key,
    data: *const u8,
    data_len: usize,
    out: *mut u8,
) {
    let mut ctx = MaybeUninit::uninit();
    let ctx = ctx.as_mut_ptr();

    // SAFETY: Guaranteed by the caller.
    unsafe {
        __hmac_sha256_init(ctx, key);
        __sha256_update(&raw mut (*ctx).sha_ctx, data, data_len);
        hmac_sha224_final(ctx, out);
    }
}

/// # Safety
/// `raw_key` has `raw_key_len` bytes, `data` has `data_len` bytes and `out` has
/// room for the digest.
#[no_mangle]
pub unsafe extern "C" fn hmac_sha224_usingrawkey(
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
        hmac_sha224_init_usingrawkey(ctx, raw_key, raw_key_len);
        __sha256_update(&raw mut (*ctx).sha_ctx, data, data_len);
        hmac_sha224_final(ctx, out);
    }
}

/// # Safety
/// `key` is valid for writes and `raw_key` has `raw_key_len` bytes.
#[no_mangle]
pub unsafe extern "C" fn hmac_sha256_preparekey(
    key: *mut HmacSha256Key,
    raw_key: *const u8,
    raw_key_len: usize,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        md::hmac_prepare_key::<Sha256>(
            &raw mut (*key).istate,
            &raw mut (*key).ostate,
            raw_key,
            raw_key_len,
            &INITIAL_SHA256_CTX.state,
            sha256,
        );
    }
}

/// # Safety
/// `ctx` is valid for writes and `raw_key` has `raw_key_len` bytes.
#[no_mangle]
pub unsafe extern "C" fn hmac_sha256_init_usingrawkey(
    ctx: *mut HmacSha256Ctx,
    raw_key: *const u8,
    raw_key_len: usize,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        md::hmac_prepare_key::<Sha256>(
            &raw mut (*ctx).sha_ctx.state,
            &raw mut (*ctx).ostate,
            raw_key,
            raw_key_len,
            &INITIAL_SHA256_CTX.state,
            sha256,
        );
        (*ctx).sha_ctx.bytecount = SHA256_BLOCK_SIZE as u64;
    }
}

/// # Safety
/// `ctx` is initialised and `out` has room for the digest.
#[no_mangle]
pub unsafe extern "C" fn hmac_sha256_final(ctx: *mut HmacSha256Ctx, out: *mut u8) {
    // SAFETY: Guaranteed by the caller.
    unsafe { hmac_final(ctx, out, SHA256_DIGEST_SIZE) }
}

/// # Safety
/// `key` is prepared, `data` has `data_len` bytes and `out` has room for the
/// digest.
#[no_mangle]
pub unsafe extern "C" fn hmac_sha256(
    key: *const HmacSha256Key,
    data: *const u8,
    data_len: usize,
    out: *mut u8,
) {
    let mut ctx = MaybeUninit::uninit();
    let ctx = ctx.as_mut_ptr();

    // SAFETY: Guaranteed by the caller.
    unsafe {
        __hmac_sha256_init(ctx, key);
        __sha256_update(&raw mut (*ctx).sha_ctx, data, data_len);
        hmac_sha256_final(ctx, out);
    }
}

/// # Safety
/// `raw_key` has `raw_key_len` bytes, `data` has `data_len` bytes and `out` has
/// room for the digest.
#[no_mangle]
pub unsafe extern "C" fn hmac_sha256_usingrawkey(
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
        hmac_sha256_init_usingrawkey(ctx, raw_key, raw_key_len);
        __sha256_update(&raw mut (*ctx).sha_ctx, data, data_len);
        hmac_sha256_final(ctx, out);
    }
}
