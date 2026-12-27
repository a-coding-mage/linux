// SPDX-License-Identifier: GPL-2.0-or-later
/*
 * GF(2^128) polynomial hashing: GHASH and POLYVAL
 *
 * Copyright 2025 Google LLC
 */

/*
 * GHASH and POLYVAL are almost-XOR-universal hash functions.  They interpret
 * the message as the coefficients of a polynomial in the finite field GF(2^128)
 * and evaluate that polynomial at a secret point.
 *
 * Neither GHASH nor POLYVAL is a cryptographic hash function.  They should be
 * used only by algorithms that are specifically designed to use them.
 *
 * GHASH is the older variant, defined as part of GCM in NIST SP 800-38D
 * (https://nvlpubs.nist.gov/nistpubs/legacy/sp/nistspecialpublication800-38d.pdf).
 * GHASH is hard to implement directly, due to its backwards mapping between
 * bits and polynomial coefficients.  GHASH implementations typically pre and
 * post-process the inputs and outputs (mainly by byte-swapping) to convert the
 * GHASH computation into an equivalent computation over a different,
 * easier-to-use representation of GF(2^128).
 *
 * POLYVAL is a newer GF(2^128) polynomial hash, originally defined as part of
 * AES-GCM-SIV (https://datatracker.ietf.org/doc/html/rfc8452) and also used by
 * HCTR2 (https://eprint.iacr.org/2021/1441.pdf).  It uses that easier-to-use
 * field representation directly, eliminating the data conversion steps.
 *
 * This file provides library APIs for GHASH and POLYVAL.  These APIs can
 * delegate to either a generic implementation or an architecture-optimized
 * implementation.  Due to the mathematical relationship between GHASH and
 * POLYVAL, in some cases code for one is reused with the other.
 *
 * For the generic implementation, we don't use the traditional table approach
 * to GF(2^128) multiplication.  That approach is not constant-time and requires
 * a lot of memory.  Instead, we use a different approach which emulates
 * carryless multiplication using standard multiplications by spreading the data
 * bits apart using "holes".  This allows the carries to spill harmlessly.  This
 * approach is borrowed from BoringSSL, which in turn credits BearSSL's
 * documentation (https://bearssl.org/constanttime.html#ghash-for-gcm) for the
 * "holes" trick and a presentation by Shay Gueron
 * (https://crypto.stanford.edu/RealWorldCrypto/slides/gueron.pdf) for the
 * 256-bit => 128-bit reduction algorithm.
 */

use super::memzero::memzero_explicit;

const BLOCK_SIZE: usize = 16;

/// `struct polyval_elem`: an element of the field, little endian.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Elem {
    lo: u64,
    hi: u64,
}

/// `struct ghash_key`. Only the native leaves look inside.
#[repr(C)]
pub struct GhashKey {
    _opaque: [u8; 0],
}

/// `struct polyval_key`. Only the native leaves look inside.
#[repr(C)]
pub struct PolyvalKey {
    _opaque: [u8; 0],
}

/// `struct ghash_ctx` and `struct polyval_ctx`.
#[repr(C)]
pub struct Ctx<Key> {
    key: *const Key,
    acc: Elem,
    partial: usize,
}

extern "C" {
    // The functions for this processor, in gf128hash_helpers.c. `nblocks` is always
    // >= 1.
    fn lupos_ghash_preparekey(key: *mut GhashKey, raw_key: *const u8);
    fn lupos_ghash_mul(acc: *mut Elem, key: *const GhashKey);
    fn lupos_ghash_blocks(acc: *mut Elem, key: *const GhashKey, data: *const u8, nblocks: usize);
    fn lupos_polyval_preparekey(key: *mut PolyvalKey, raw_key: *const u8);
    fn lupos_polyval_mul(acc: *mut Elem, key: *const PolyvalKey);
    fn lupos_polyval_blocks(
        acc: *mut Elem,
        key: *const PolyvalKey,
        data: *const u8,
        nblocks: usize,
    );
}

/// Every fourth bit, from bit 0 on.
const HOLES: u64 = 0x1111_1111_1111_1111;

/// Do a 64 x 64 => 128 bit carryless multiplication. Returns the low and the high
/// half.
#[inline(always)]
fn clmul64(a: u64, b: u64) -> (u64, u64) {
    // With 64-bit multiplicands and one term every 4 bits, there would be
    // up to 64 / 4 = 16 one bits per column when each multiplication is
    // written out as a series of additions in the schoolbook manner.
    // Unfortunately, that doesn't work since the value 16 is 1 too large to
    // fit in 4 bits.  Carries would sometimes overflow into the next term.
    //
    // Using one term every 5 bits would work.  However, that would cost
    // 5 x 5 = 25 multiplications instead of 4 x 4 = 16.
    //
    // Instead, mask off 4 bits from one multiplicand, giving a max of 15
    // one bits per column.  Then handle those 4 bits separately.
    let mul = |i: u32, j: u32| {
        let a = a & (HOLES << i) & !0xf;
        let b = b & (HOLES << j);
        u128::from(a).wrapping_mul(b.into())
    };

    // Multiply the high 60 bits of a by b.
    let c0 = mul(0, 0) ^ mul(1, 3) ^ mul(2, 2) ^ mul(3, 1);
    let c1 = mul(0, 1) ^ mul(1, 0) ^ mul(2, 3) ^ mul(3, 2);
    let c2 = mul(0, 2) ^ mul(1, 1) ^ mul(2, 0) ^ mul(3, 3);
    let c3 = mul(0, 3) ^ mul(1, 2) ^ mul(2, 1) ^ mul(3, 0);

    // Multiply the low 4 bits of a by b.
    let bit = |i: u32| ((a >> i) & 1).wrapping_neg() & b;
    let extra_lo = bit(0) ^ (bit(1) << 1) ^ (bit(2) << 2) ^ (bit(3) << 3);
    let extra_hi = (bit(1) >> 63) ^ (bit(2) >> 62) ^ (bit(3) >> 61);

    // Add all the intermediate products together.
    let half = |shift: u32| {
        ((c0 >> shift) as u64 & HOLES)
            ^ ((c1 >> shift) as u64 & (HOLES << 1))
            ^ ((c2 >> shift) as u64 & (HOLES << 2))
            ^ ((c3 >> shift) as u64 & (HOLES << 3))
    };
    (half(0) ^ extra_lo, half(64) ^ extra_hi)
}

impl Elem {
    /// Compute self * b * x^-128 in the POLYVAL field.
    #[inline(always)]
    fn mul(self, b: Self) -> Self {
        let (a_lo, a_hi) = (u64::from_le(self.lo), u64::from_le(self.hi));
        let (b_lo, b_hi) = (u64::from_le(b.lo), u64::from_le(b.hi));

        // Carryless-multiply a by b using Karatsuba multiplication.  Store
        // the 256-bit product in c0 (low) through c3 (high).
        let (c0, mut c1) = clmul64(a_lo, b_lo);
        let (mut c2, mut c3) = clmul64(a_hi, b_hi);
        let (mi0, mi1) = clmul64(a_lo ^ a_hi, b_lo ^ b_hi);
        (c1, c2) = (c1 ^ mi0 ^ c0 ^ c2, c2 ^ mi1 ^ c1 ^ c3);

        // Cancel out the low 128 bits of the product by adding multiples of
        // G(x) = x^128 + x^127 + x^126 + x^121 + 1.  Do this in two steps, each
        // of which cancels out 64 bits.  Note that we break G(x) into three
        // parts: 1, x^64 * (x^63 + x^62 + x^57), and x^128 * 1.

        // First, add G(x) times c0 as follows:
        //
        // (c0, c1, c2) = (0,
        //                 c1 + (c0 * (x^63 + x^62 + x^57) mod x^64),
        //                 c2 + c0 + floor((c0 * (x^63 + x^62 + x^57)) / x^64))
        c1 ^= (c0 << 63) ^ (c0 << 62) ^ (c0 << 57);
        c2 ^= c0 ^ (c0 >> 1) ^ (c0 >> 2) ^ (c0 >> 7);

        // Second, add G(x) times the new c1:
        //
        // (c1, c2, c3) = (0,
        //                 c2 + (c1 * (x^63 + x^62 + x^57) mod x^64),
        //                 c3 + c1 + floor((c1 * (x^63 + x^62 + x^57)) / x^64))
        c2 ^= (c1 << 63) ^ (c1 << 62) ^ (c1 << 57);
        c3 ^= c1 ^ (c1 >> 1) ^ (c1 >> 2) ^ (c1 >> 7);

        // Return (c2, c3).  This implicitly multiplies by x^-128.
        Self {
            lo: c2.to_le(),
            hi: c3.to_le(),
        }
    }

    /// An element from the 16 bytes at `p`, in the byte order of GHASH.
    ///
    /// # Safety
    /// `p` has 16 bytes.
    #[inline(always)]
    unsafe fn from_ghash(p: *const u8) -> Self {
        // SAFETY: Guaranteed by the caller.
        let [hi, lo] = unsafe { p.cast::<[u64; 2]>().read_unaligned() };
        Self {
            lo: lo.swap_bytes(),
            hi: hi.swap_bytes(),
        }
    }

    /// An element from the 16 bytes at `p`, in the byte order of POLYVAL.
    ///
    /// # Safety
    /// `p` has 16 bytes.
    #[inline(always)]
    unsafe fn from_polyval(p: *const u8) -> Self {
        // SAFETY: Guaranteed by the caller.
        unsafe { p.cast::<Self>().read_unaligned() }
    }

    fn add(self, b: Self) -> Self {
        Self {
            lo: self.lo ^ b.lo,
            hi: self.hi ^ b.hi,
        }
    }
}

/// # Safety
/// The pointers are valid.
#[no_mangle]
pub unsafe extern "C" fn lupos_polyval_mul_generic(a: *mut Elem, b: *const Elem) {
    // SAFETY: Guaranteed by the caller.
    unsafe { *a = (*a).mul(*b) }
}

/// # Safety
/// `data` has `nblocks` blocks and the other pointers are valid.
#[no_mangle]
pub unsafe extern "C" fn lupos_ghash_blocks_generic(
    acc: *mut Elem,
    key: *const Elem,
    data: *const u8,
    nblocks: usize,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        for i in 0..nblocks {
            let block = Elem::from_ghash(data.add(i * BLOCK_SIZE));
            *acc = (*acc).add(block).mul(*key);
        }
    }
}

/// # Safety
/// `data` has `nblocks` blocks and the other pointers are valid.
#[no_mangle]
pub unsafe extern "C" fn lupos_polyval_blocks_generic(
    acc: *mut Elem,
    key: *const Elem,
    data: *const u8,
    nblocks: usize,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        for i in 0..nblocks {
            let block = Elem::from_polyval(data.add(i * BLOCK_SIZE));
            *acc = (*acc).add(block).mul(*key);
        }
    }
}

/// Convert the key from GHASH format to POLYVAL format.
///
/// # Safety
/// `raw_key` has 16 bytes and `out` is valid for writes.
#[no_mangle]
pub unsafe extern "C" fn lupos_ghash_key_to_polyval(raw_key: *const u8, out: *mut Elem) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let key = Elem::from_ghash(raw_key);
        let (lo, hi) = (u64::from_le(key.lo), u64::from_le(key.hi));
        let mask = (hi as i64 >> 63) as u64;

        *out = Elem {
            lo: ((lo << 1) ^ (mask & 1)).to_le(),
            hi: ((hi << 1) ^ (lo >> 63) ^ (mask & (0xc2 << 56))).to_le(),
        };
    }
}

/// The parts in which GHASH and POLYVAL differ.
pub trait Hash: Sized {
    /// The byte of the accumulator that belongs to byte `i` of a block.
    fn index(i: usize) -> usize;
    /// # Safety
    /// The pointers are valid.
    unsafe fn mul(acc: *mut Elem, key: *const Self);
    /// # Safety
    /// `data` has `nblocks` blocks and the other pointers are valid.
    unsafe fn blocks(acc: *mut Elem, key: *const Self, data: *const u8, nblocks: usize);
}

impl Hash for GhashKey {
    fn index(i: usize) -> usize {
        BLOCK_SIZE - 1 - i
    }

    unsafe fn mul(acc: *mut Elem, key: *const Self) {
        // SAFETY: Guaranteed by the caller.
        unsafe { lupos_ghash_mul(acc, key) }
    }

    unsafe fn blocks(acc: *mut Elem, key: *const Self, data: *const u8, nblocks: usize) {
        // SAFETY: Guaranteed by the caller.
        unsafe { lupos_ghash_blocks(acc, key, data, nblocks) }
    }
}

impl Hash for PolyvalKey {
    fn index(i: usize) -> usize {
        i
    }

    unsafe fn mul(acc: *mut Elem, key: *const Self) {
        // SAFETY: Guaranteed by the caller.
        unsafe { lupos_polyval_mul(acc, key) }
    }

    unsafe fn blocks(acc: *mut Elem, key: *const Self, data: *const u8, nblocks: usize) {
        // SAFETY: Guaranteed by the caller.
        unsafe { lupos_polyval_blocks(acc, key, data, nblocks) }
    }
}

impl<Key: Hash> Ctx<Key> {
    /// Add `n` bytes to the accumulator, from byte `at` of the block on.
    ///
    /// # Safety
    /// `data` has `n` bytes and `at + n` is at most 16.
    #[inline(always)]
    unsafe fn absorb(&mut self, at: usize, data: *const u8, n: usize) {
        let acc = (&raw mut self.acc).cast::<u8>();

        for i in 0..n {
            // SAFETY: Guaranteed by the caller.
            unsafe { *acc.add(Key::index(at + i)) ^= *data.add(i) };
        }
    }

    /// # Safety
    /// `data` has `len` bytes and the key is valid.
    #[inline(always)]
    unsafe fn update(&mut self, mut data: *const u8, mut len: usize) {
        // SAFETY: Guaranteed by the caller; `partial` is less than 16.
        unsafe {
            if self.partial != 0 {
                let n = len.min(BLOCK_SIZE - self.partial);

                self.absorb(self.partial, data, n);
                self.partial += n;
                if self.partial < BLOCK_SIZE {
                    return;
                }
                data = data.add(n);
                len -= n;
                Key::mul(&mut self.acc, self.key);
            }
            if len >= BLOCK_SIZE {
                Key::blocks(&mut self.acc, self.key, data, len / BLOCK_SIZE);
                data = data.add(len & !(BLOCK_SIZE - 1));
                len &= BLOCK_SIZE - 1;
            }
            self.absorb(0, data, len);
            self.partial = len;
        }
    }

    /// Finish the last block and return the accumulator.
    ///
    /// # Safety
    /// The key is valid.
    #[inline(always)]
    unsafe fn finish(&mut self) -> Elem {
        if self.partial != 0 {
            // SAFETY: Guaranteed by the caller.
            unsafe { Key::mul(&mut self.acc, self.key) };
        }
        self.acc
    }
}

/// # Safety
/// `key` is valid for writes and `raw_key` has 16 bytes.
#[no_mangle]
pub unsafe extern "C" fn ghash_preparekey(key: *mut GhashKey, raw_key: *const u8) {
    // SAFETY: Guaranteed by the caller.
    unsafe { lupos_ghash_preparekey(key, raw_key) }
}

/// # Safety
/// `ctx` is initialised and `data` has `len` bytes.
#[no_mangle]
pub unsafe extern "C" fn ghash_update(ctx: *mut Ctx<GhashKey>, data: *const u8, len: usize) {
    // SAFETY: Guaranteed by the caller.
    unsafe { (*ctx).update(data, len) }
}

/// # Safety
/// `ctx` is initialised and `out` has 16 bytes.
#[no_mangle]
pub unsafe extern "C" fn ghash_final(ctx: *mut Ctx<GhashKey>, out: *mut u8) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let acc = (*ctx).finish();
        // Convert the accumulator from POLYVAL format to GHASH format.
        out.cast::<[u64; 2]>()
            .write_unaligned([acc.hi.swap_bytes(), acc.lo.swap_bytes()]);
        memzero_explicit(ctx);
    }
}

/// # Safety
/// `key` is valid for writes and `raw_key` has 16 bytes.
#[no_mangle]
pub unsafe extern "C" fn polyval_preparekey(key: *mut PolyvalKey, raw_key: *const u8) {
    // SAFETY: Guaranteed by the caller.
    unsafe { lupos_polyval_preparekey(key, raw_key) }
}

/// # Safety
/// `ctx` is initialised and `data` has `len` bytes.
#[no_mangle]
pub unsafe extern "C" fn polyval_update(ctx: *mut Ctx<PolyvalKey>, data: *const u8, len: usize) {
    // SAFETY: Guaranteed by the caller.
    unsafe { (*ctx).update(data, len) }
}

/// # Safety
/// `ctx` is initialised and `out` has 16 bytes.
#[no_mangle]
pub unsafe extern "C" fn polyval_final(ctx: *mut Ctx<PolyvalKey>, out: *mut u8) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let acc = (*ctx).finish();
        out.cast::<Elem>().write_unaligned(acc);
        memzero_explicit(ctx);
    }
}
