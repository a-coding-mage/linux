// SPDX-License-Identifier: GPL-2.0-or-later
/*
 * MD5 and HMAC-MD5 library functions
 *
 * md5_block() is derived from cryptoapi implementation, originally based on the
 * public domain implementation written by Colin Plumb in 1993.
 *
 * Copyright (c) Cryptoapi developers.
 * Copyright (c) 2002 James Morris <jmorris@intercode.com.au>
 * Copyright 2025 Google LLC
 */

use super::memzero::memzero_explicit;
use super::merkle_damgard::{self as md, MerkleDamgard};
use core::mem::MaybeUninit;

const MD5_DIGEST_SIZE: usize = 16;
const MD5_BLOCK_SIZE: usize = 64;

/// `struct md5_block_state`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Md5BlockState {
    h: [u32; 4],
}

/// `struct md5_ctx`.
#[repr(C)]
pub struct Md5Ctx {
    state: Md5BlockState,
    bytecount: u64,
    buf: [u8; MD5_BLOCK_SIZE],
}

/// `struct hmac_md5_key`.
#[repr(C)]
pub struct HmacMd5Key {
    istate: Md5BlockState,
    ostate: Md5BlockState,
}

/// `struct hmac_md5_ctx`.
#[repr(C)]
pub struct HmacMd5Ctx {
    hash_ctx: Md5Ctx,
    ostate: Md5BlockState,
}

static MD5_IV: Md5BlockState = Md5BlockState {
    h: [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476],
};

struct Md5;

impl MerkleDamgard for Md5 {
    type State = Md5BlockState;
    const BLOCK_SIZE: usize = MD5_BLOCK_SIZE;
    const LENGTH_SIZE: usize = 8;

    #[inline(always)]
    unsafe fn blocks(state: *mut Md5BlockState, data: *const u8, nblocks: usize) {
        // SAFETY: Guaranteed by the caller.
        unsafe { md5_blocks(state, data, nblocks) }
    }

    #[inline(always)]
    fn encode_length(bits: u128) -> [u8; 16] {
        let mut length = [0; 16];

        length[8..].copy_from_slice(&(bits as u64).to_le_bytes());
        length
    }

    #[inline(always)]
    unsafe fn store(state: *const Md5BlockState, out: *mut u8, size: usize) {
        for i in 0..size / 4 {
            // SAFETY: Guaranteed by the caller; the digest has 4 words.
            unsafe {
                out.add(i * 4)
                    .cast::<[u8; 4]>()
                    .write_unaligned((*state).h[i].to_le_bytes());
            }
        }
    }
}

#[inline(always)]
fn f1(x: u32, y: u32, z: u32) -> u32 {
    z ^ (x & (y ^ z))
}

#[inline(always)]
fn f2(x: u32, y: u32, z: u32) -> u32 {
    f1(z, x, y)
}

#[inline(always)]
fn f3(x: u32, y: u32, z: u32) -> u32 {
    x ^ y ^ z
}

#[inline(always)]
fn f4(x: u32, y: u32, z: u32) -> u32 {
    y ^ (x | !z)
}

fn md5_block(state: &mut Md5BlockState, data: &[u8; MD5_BLOCK_SIZE]) {
    let [mut a, mut b, mut c, mut d] = state.h;
    let mut input = [0; 16];

    for (word, bytes) in input.iter_mut().zip(data.chunks_exact(4)) {
        *word = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    }

    macro_rules! step {
        ($f:ident, $w:ident, $x:ident, $y:ident, $z:ident, $i:literal, $k:literal, $s:literal) => {
            $w = $w
                .wrapping_add($f($x, $y, $z))
                .wrapping_add(input[$i])
                .wrapping_add($k)
                .rotate_left($s)
                .wrapping_add($x);
        };
    }

    step!(f1, a, b, c, d, 0, 0xd76aa478, 7);
    step!(f1, d, a, b, c, 1, 0xe8c7b756, 12);
    step!(f1, c, d, a, b, 2, 0x242070db, 17);
    step!(f1, b, c, d, a, 3, 0xc1bdceee, 22);
    step!(f1, a, b, c, d, 4, 0xf57c0faf, 7);
    step!(f1, d, a, b, c, 5, 0x4787c62a, 12);
    step!(f1, c, d, a, b, 6, 0xa8304613, 17);
    step!(f1, b, c, d, a, 7, 0xfd469501, 22);
    step!(f1, a, b, c, d, 8, 0x698098d8, 7);
    step!(f1, d, a, b, c, 9, 0x8b44f7af, 12);
    step!(f1, c, d, a, b, 10, 0xffff5bb1, 17);
    step!(f1, b, c, d, a, 11, 0x895cd7be, 22);
    step!(f1, a, b, c, d, 12, 0x6b901122, 7);
    step!(f1, d, a, b, c, 13, 0xfd987193, 12);
    step!(f1, c, d, a, b, 14, 0xa679438e, 17);
    step!(f1, b, c, d, a, 15, 0x49b40821, 22);

    step!(f2, a, b, c, d, 1, 0xf61e2562, 5);
    step!(f2, d, a, b, c, 6, 0xc040b340, 9);
    step!(f2, c, d, a, b, 11, 0x265e5a51, 14);
    step!(f2, b, c, d, a, 0, 0xe9b6c7aa, 20);
    step!(f2, a, b, c, d, 5, 0xd62f105d, 5);
    step!(f2, d, a, b, c, 10, 0x02441453, 9);
    step!(f2, c, d, a, b, 15, 0xd8a1e681, 14);
    step!(f2, b, c, d, a, 4, 0xe7d3fbc8, 20);
    step!(f2, a, b, c, d, 9, 0x21e1cde6, 5);
    step!(f2, d, a, b, c, 14, 0xc33707d6, 9);
    step!(f2, c, d, a, b, 3, 0xf4d50d87, 14);
    step!(f2, b, c, d, a, 8, 0x455a14ed, 20);
    step!(f2, a, b, c, d, 13, 0xa9e3e905, 5);
    step!(f2, d, a, b, c, 2, 0xfcefa3f8, 9);
    step!(f2, c, d, a, b, 7, 0x676f02d9, 14);
    step!(f2, b, c, d, a, 12, 0x8d2a4c8a, 20);

    step!(f3, a, b, c, d, 5, 0xfffa3942, 4);
    step!(f3, d, a, b, c, 8, 0x8771f681, 11);
    step!(f3, c, d, a, b, 11, 0x6d9d6122, 16);
    step!(f3, b, c, d, a, 14, 0xfde5380c, 23);
    step!(f3, a, b, c, d, 1, 0xa4beea44, 4);
    step!(f3, d, a, b, c, 4, 0x4bdecfa9, 11);
    step!(f3, c, d, a, b, 7, 0xf6bb4b60, 16);
    step!(f3, b, c, d, a, 10, 0xbebfbc70, 23);
    step!(f3, a, b, c, d, 13, 0x289b7ec6, 4);
    step!(f3, d, a, b, c, 0, 0xeaa127fa, 11);
    step!(f3, c, d, a, b, 3, 0xd4ef3085, 16);
    step!(f3, b, c, d, a, 6, 0x04881d05, 23);
    step!(f3, a, b, c, d, 9, 0xd9d4d039, 4);
    step!(f3, d, a, b, c, 12, 0xe6db99e5, 11);
    step!(f3, c, d, a, b, 15, 0x1fa27cf8, 16);
    step!(f3, b, c, d, a, 2, 0xc4ac5665, 23);

    step!(f4, a, b, c, d, 0, 0xf4292244, 6);
    step!(f4, d, a, b, c, 7, 0x432aff97, 10);
    step!(f4, c, d, a, b, 14, 0xab9423a7, 15);
    step!(f4, b, c, d, a, 5, 0xfc93a039, 21);
    step!(f4, a, b, c, d, 12, 0x655b59c3, 6);
    step!(f4, d, a, b, c, 3, 0x8f0ccc92, 10);
    step!(f4, c, d, a, b, 10, 0xffeff47d, 15);
    step!(f4, b, c, d, a, 1, 0x85845dd1, 21);
    step!(f4, a, b, c, d, 8, 0x6fa87e4f, 6);
    step!(f4, d, a, b, c, 15, 0xfe2ce6e0, 10);
    step!(f4, c, d, a, b, 6, 0xa3014314, 15);
    step!(f4, b, c, d, a, 13, 0x4e0811a1, 21);
    step!(f4, a, b, c, d, 4, 0xf7537e82, 6);
    step!(f4, d, a, b, c, 11, 0xbd3af235, 10);
    step!(f4, c, d, a, b, 2, 0x2ad7d2bb, 15);
    step!(f4, b, c, d, a, 9, 0xeb86d391, 21);

    for (word, v) in state.h.iter_mut().zip([a, b, c, d]) {
        *word = word.wrapping_add(v);
    }
}

/// # Safety
/// `data` has `nblocks` blocks.
unsafe fn md5_blocks(state: *mut Md5BlockState, data: *const u8, nblocks: usize) {
    for i in 0..nblocks {
        // SAFETY: Guaranteed by the caller.
        unsafe { md5_block(&mut *state, &*data.add(i * MD5_BLOCK_SIZE).cast()) };
    }
}

/// # Safety
/// `ctx` is valid for writes.
#[no_mangle]
pub unsafe extern "C" fn md5_init(ctx: *mut Md5Ctx) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        (*ctx).state = MD5_IV;
        (*ctx).bytecount = 0;
    }
}

/// # Safety
/// `ctx` is initialised and `data` has `len` bytes.
#[no_mangle]
pub unsafe extern "C" fn md5_update(ctx: *mut Md5Ctx, data: *const u8, len: usize) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let partial = (*ctx).bytecount as usize % MD5_BLOCK_SIZE;

        (*ctx).bytecount = (*ctx).bytecount.wrapping_add(len as u64);
        md::update::<Md5>(
            &raw mut (*ctx).state,
            (&raw mut (*ctx).buf).cast(),
            partial,
            data,
            len,
        );
    }
}

/// # Safety
/// `ctx` is initialised and `out`, which may be its buffer, has room for the
/// digest.
unsafe fn do_final(ctx: *mut Md5Ctx, out: *mut u8) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let partial = (*ctx).bytecount as usize % MD5_BLOCK_SIZE;
        let bits = u128::from((*ctx).bytecount) << 3;

        md::finish::<Md5>(
            &raw mut (*ctx).state,
            (&raw mut (*ctx).buf).cast(),
            partial,
            bits,
        );
        Md5::store(&raw const (*ctx).state, out, MD5_DIGEST_SIZE);
    }
}

/// # Safety
/// `ctx` is initialised and `out` has room for the digest.
#[no_mangle]
pub unsafe extern "C" fn md5_final(ctx: *mut Md5Ctx, out: *mut u8) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        do_final(ctx, out);
        memzero_explicit(ctx);
    }
}

/// # Safety
/// `data` has `len` bytes and `out` has room for the digest.
#[no_mangle]
pub unsafe extern "C" fn md5(data: *const u8, len: usize, out: *mut u8) {
    let mut ctx = MaybeUninit::uninit();
    let ctx = ctx.as_mut_ptr();

    // SAFETY: Guaranteed by the caller.
    unsafe {
        md5_init(ctx);
        md5_update(ctx, data, len);
        md5_final(ctx, out);
    }
}

/// # Safety
/// `key` is valid for writes and `raw_key` has `raw_key_len` bytes.
#[no_mangle]
pub unsafe extern "C" fn hmac_md5_preparekey(
    key: *mut HmacMd5Key,
    raw_key: *const u8,
    raw_key_len: usize,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        md::hmac_prepare_key::<Md5>(
            &raw mut (*key).istate,
            &raw mut (*key).ostate,
            raw_key,
            raw_key_len,
            &MD5_IV,
            md5,
        );
    }
}

/// # Safety
/// `ctx` is valid for writes and `key` is prepared.
#[no_mangle]
pub unsafe extern "C" fn hmac_md5_init(ctx: *mut HmacMd5Ctx, key: *const HmacMd5Key) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        (*ctx).hash_ctx.state = (*key).istate;
        (*ctx).hash_ctx.bytecount = MD5_BLOCK_SIZE as u64;
        (*ctx).ostate = (*key).ostate;
    }
}

/// # Safety
/// `ctx` is valid for writes and `raw_key` has `raw_key_len` bytes.
#[no_mangle]
pub unsafe extern "C" fn hmac_md5_init_usingrawkey(
    ctx: *mut HmacMd5Ctx,
    raw_key: *const u8,
    raw_key_len: usize,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        md::hmac_prepare_key::<Md5>(
            &raw mut (*ctx).hash_ctx.state,
            &raw mut (*ctx).ostate,
            raw_key,
            raw_key_len,
            &MD5_IV,
            md5,
        );
        (*ctx).hash_ctx.bytecount = MD5_BLOCK_SIZE as u64;
    }
}

/// # Safety
/// `ctx` is initialised and `out` has room for the digest.
#[no_mangle]
pub unsafe extern "C" fn hmac_md5_final(ctx: *mut HmacMd5Ctx, out: *mut u8) {
    // SAFETY: Guaranteed by the caller; the inner digest fits in the buffer.
    unsafe {
        let buf = (&raw mut (*ctx).hash_ctx.buf).cast();

        do_final(&raw mut (*ctx).hash_ctx, buf);
        md::hmac_finish::<Md5>(&raw mut (*ctx).ostate, buf, out, MD5_DIGEST_SIZE);
        memzero_explicit(ctx);
    }
}

/// # Safety
/// `key` is prepared, `data` has `data_len` bytes and `out` has room for the
/// digest.
#[no_mangle]
pub unsafe extern "C" fn hmac_md5(
    key: *const HmacMd5Key,
    data: *const u8,
    data_len: usize,
    out: *mut u8,
) {
    let mut ctx = MaybeUninit::uninit();
    let ctx = ctx.as_mut_ptr();

    // SAFETY: Guaranteed by the caller.
    unsafe {
        hmac_md5_init(ctx, key);
        md5_update(&raw mut (*ctx).hash_ctx, data, data_len);
        hmac_md5_final(ctx, out);
    }
}

/// # Safety
/// `raw_key` has `raw_key_len` bytes, `data` has `data_len` bytes and `out` has
/// room for the digest.
#[no_mangle]
pub unsafe extern "C" fn hmac_md5_usingrawkey(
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
        hmac_md5_init_usingrawkey(ctx, raw_key, raw_key_len);
        md5_update(&raw mut (*ctx).hash_ctx, data, data_len);
        hmac_md5_final(ctx, out);
    }
}
