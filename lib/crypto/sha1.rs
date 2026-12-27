// SPDX-License-Identifier: GPL-2.0
/*
 * SHA-1 and HMAC-SHA1 library functions
 */

use super::memzero::memzero_explicit;
use super::merkle_damgard::{self as md, MerkleDamgard};
use core::mem::MaybeUninit;

const SHA1_DIGEST_SIZE: usize = 20;
const SHA1_BLOCK_SIZE: usize = 64;

/// `struct sha1_block_state`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Sha1BlockState {
    h: [u32; 5],
}

/// `struct sha1_ctx`.
#[repr(C)]
pub struct Sha1Ctx {
    state: Sha1BlockState,
    bytecount: u64,
    buf: [u8; SHA1_BLOCK_SIZE],
}

/// `struct hmac_sha1_key`.
#[repr(C)]
pub struct HmacSha1Key {
    istate: Sha1BlockState,
    ostate: Sha1BlockState,
}

/// `struct hmac_sha1_ctx`.
#[repr(C)]
pub struct HmacSha1Ctx {
    sha_ctx: Sha1Ctx,
    ostate: Sha1BlockState,
}

static SHA1_IV: Sha1BlockState = Sha1BlockState {
    h: [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0],
};

extern "C" {
    /// The block function for this processor, in sha1_helpers.c.
    fn lupos_sha1_blocks(state: *mut Sha1BlockState, data: *const u8, nblocks: usize);
}

struct Sha1;

impl MerkleDamgard for Sha1 {
    type State = Sha1BlockState;
    const BLOCK_SIZE: usize = SHA1_BLOCK_SIZE;
    const LENGTH_SIZE: usize = 8;

    #[inline(always)]
    unsafe fn blocks(state: *mut Sha1BlockState, data: *const u8, nblocks: usize) {
        // SAFETY: Guaranteed by the caller.
        unsafe { lupos_sha1_blocks(state, data, nblocks) }
    }

    #[inline(always)]
    fn encode_length(bits: u128) -> [u8; 16] {
        bits.to_be_bytes()
    }

    #[inline(always)]
    unsafe fn store(state: *const Sha1BlockState, out: *mut u8, size: usize) {
        for i in 0..size / 4 {
            // SAFETY: Guaranteed by the caller; the digest has 5 words.
            unsafe {
                out.add(i * 4)
                    .cast::<[u8; 4]>()
                    .write_unaligned((*state).h[i].to_be_bytes());
            }
        }
    }
}

fn block_generic(state: &mut Sha1BlockState, data: &[u8; SHA1_BLOCK_SIZE], w: &mut [u32; 16]) {
    let [mut a, mut b, mut c, mut d, mut e] = state.h;

    for (word, bytes) in w.iter_mut().zip(data.chunks_exact(4)) {
        *word = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    }

    macro_rules! rounds {
        ($range:expr, $mix:literal, $constant:literal, $f:expr) => {
            for t in $range {
                if $mix {
                    // This "rolls" over the 512-bit array.
                    w[t & 15] = (w[(t + 13) & 15] ^ w[(t + 8) & 15] ^ w[(t + 2) & 15] ^ w[t & 15])
                        .rotate_left(1);
                }
                let temp = a
                    .rotate_left(5)
                    .wrapping_add($f(b, c, d))
                    .wrapping_add(e)
                    .wrapping_add($constant)
                    .wrapping_add(w[t & 15]);
                e = d;
                d = c;
                c = b.rotate_right(2);
                b = a;
                a = temp;
            }
        };
    }
    let choose = |b: u32, c: u32, d: u32| ((c ^ d) & b) ^ d;
    let parity = |b: u32, c: u32, d: u32| b ^ c ^ d;
    // The two terms have no common bits.
    let majority = |b: u32, c: u32, d: u32| (b & c) | (d & (b ^ c));

    rounds!(0..16usize, false, 0x5a827999, choose);
    rounds!(16..20usize, true, 0x5a827999, choose);
    rounds!(20..40usize, true, 0x6ed9eba1, parity);
    rounds!(40..60usize, true, 0x8f1bbcdc, majority);
    rounds!(60..80usize, true, 0xca62c1d6, parity);

    for (word, v) in state.h.iter_mut().zip([a, b, c, d, e]) {
        *word = word.wrapping_add(v);
    }
}

/// The block function without special instructions.
///
/// # Safety
/// `data` has `nblocks` blocks and `nblocks` is not 0.
#[no_mangle]
pub unsafe extern "C" fn lupos_sha1_blocks_generic(
    state: *mut Sha1BlockState,
    data: *const u8,
    nblocks: usize,
) {
    let mut w = [0; 16];

    // SAFETY: Guaranteed by the caller.
    unsafe {
        for i in 0..nblocks {
            block_generic(&mut *state, &*data.add(i * SHA1_BLOCK_SIZE).cast(), &mut w);
        }
        memzero_explicit(&mut w);
    }
}

/// # Safety
/// `ctx` is valid for writes.
#[no_mangle]
pub unsafe extern "C" fn sha1_init(ctx: *mut Sha1Ctx) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        (*ctx).state = SHA1_IV;
        (*ctx).bytecount = 0;
    }
}

/// # Safety
/// `ctx` is initialised and `data` has `len` bytes.
#[no_mangle]
pub unsafe extern "C" fn sha1_update(ctx: *mut Sha1Ctx, data: *const u8, len: usize) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let partial = (*ctx).bytecount as usize % SHA1_BLOCK_SIZE;

        (*ctx).bytecount = (*ctx).bytecount.wrapping_add(len as u64);
        md::update::<Sha1>(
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
unsafe fn do_final(ctx: *mut Sha1Ctx, out: *mut u8) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let partial = (*ctx).bytecount as usize % SHA1_BLOCK_SIZE;
        let bits = u128::from((*ctx).bytecount) << 3;

        md::finish::<Sha1>(
            &raw mut (*ctx).state,
            (&raw mut (*ctx).buf).cast(),
            partial,
            bits,
        );
        Sha1::store(&raw const (*ctx).state, out, SHA1_DIGEST_SIZE);
    }
}

/// # Safety
/// `ctx` is initialised and `out` has room for the digest.
#[no_mangle]
pub unsafe extern "C" fn sha1_final(ctx: *mut Sha1Ctx, out: *mut u8) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        do_final(ctx, out);
        memzero_explicit(ctx);
    }
}

/// # Safety
/// `data` has `len` bytes and `out` has room for the digest.
#[no_mangle]
pub unsafe extern "C" fn sha1(data: *const u8, len: usize, out: *mut u8) {
    let mut ctx = MaybeUninit::uninit();
    let ctx = ctx.as_mut_ptr();

    // SAFETY: Guaranteed by the caller.
    unsafe {
        sha1_init(ctx);
        sha1_update(ctx, data, len);
        sha1_final(ctx, out);
    }
}

/// # Safety
/// `key` is valid for writes and `raw_key` has `raw_key_len` bytes.
#[no_mangle]
pub unsafe extern "C" fn hmac_sha1_preparekey(
    key: *mut HmacSha1Key,
    raw_key: *const u8,
    raw_key_len: usize,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        md::hmac_prepare_key::<Sha1>(
            &raw mut (*key).istate,
            &raw mut (*key).ostate,
            raw_key,
            raw_key_len,
            &SHA1_IV,
            sha1,
        );
    }
}

/// # Safety
/// `ctx` is valid for writes and `key` is prepared.
#[no_mangle]
pub unsafe extern "C" fn hmac_sha1_init(ctx: *mut HmacSha1Ctx, key: *const HmacSha1Key) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        (*ctx).sha_ctx.state = (*key).istate;
        (*ctx).sha_ctx.bytecount = SHA1_BLOCK_SIZE as u64;
        (*ctx).ostate = (*key).ostate;
    }
}

/// # Safety
/// `ctx` is valid for writes and `raw_key` has `raw_key_len` bytes.
#[no_mangle]
pub unsafe extern "C" fn hmac_sha1_init_usingrawkey(
    ctx: *mut HmacSha1Ctx,
    raw_key: *const u8,
    raw_key_len: usize,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        md::hmac_prepare_key::<Sha1>(
            &raw mut (*ctx).sha_ctx.state,
            &raw mut (*ctx).ostate,
            raw_key,
            raw_key_len,
            &SHA1_IV,
            sha1,
        );
        (*ctx).sha_ctx.bytecount = SHA1_BLOCK_SIZE as u64;
    }
}

/// # Safety
/// `ctx` is initialised and `out` has room for the digest.
#[no_mangle]
pub unsafe extern "C" fn hmac_sha1_final(ctx: *mut HmacSha1Ctx, out: *mut u8) {
    // SAFETY: Guaranteed by the caller; the inner digest fits in the buffer.
    unsafe {
        let buf = (&raw mut (*ctx).sha_ctx.buf).cast();

        do_final(&raw mut (*ctx).sha_ctx, buf);
        md::hmac_finish::<Sha1>(&raw mut (*ctx).ostate, buf, out, SHA1_DIGEST_SIZE);
        memzero_explicit(ctx);
    }
}

/// # Safety
/// `key` is prepared, `data` has `data_len` bytes and `out` has room for the
/// digest.
#[no_mangle]
pub unsafe extern "C" fn hmac_sha1(
    key: *const HmacSha1Key,
    data: *const u8,
    data_len: usize,
    out: *mut u8,
) {
    let mut ctx = MaybeUninit::uninit();
    let ctx = ctx.as_mut_ptr();

    // SAFETY: Guaranteed by the caller.
    unsafe {
        hmac_sha1_init(ctx, key);
        sha1_update(&raw mut (*ctx).sha_ctx, data, data_len);
        hmac_sha1_final(ctx, out);
    }
}

/// # Safety
/// `raw_key` has `raw_key_len` bytes, `data` has `data_len` bytes and `out` has
/// room for the digest.
#[no_mangle]
pub unsafe extern "C" fn hmac_sha1_usingrawkey(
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
        hmac_sha1_init_usingrawkey(ctx, raw_key, raw_key_len);
        sha1_update(&raw mut (*ctx).sha_ctx, data, data_len);
        hmac_sha1_final(ctx, out);
    }
}
