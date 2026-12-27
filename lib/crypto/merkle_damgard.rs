// SPDX-License-Identifier: GPL-2.0-or-later
//! The buffering, padding and HMAC steps that MD5, SHA-1 and SHA-2 have in
//! common. Each hash library compiles its own copy.

use super::memzero::memzero_explicit;

/// The largest block of these hash functions.
const MAX_BLOCK_SIZE: usize = 128;
const HMAC_IPAD_VALUE: u8 = 0x36;
const HMAC_OPAD_VALUE: u8 = 0x5c;

/// A hash function that processes whole blocks and appends the length.
pub(crate) trait MerkleDamgard {
    type State: Copy;
    const BLOCK_SIZE: usize;
    /// The size of the length field at the end of the last block.
    const LENGTH_SIZE: usize;

    /// Process blocks, with the code for this processor.
    ///
    /// # Safety
    /// `data` has `nblocks` blocks and `nblocks` is not 0.
    unsafe fn blocks(state: *mut Self::State, data: *const u8, nblocks: usize);

    /// The length field, in the last `LENGTH_SIZE` bytes.
    fn encode_length(bits: u128) -> [u8; 16];

    /// Write the first `size` bytes of the digest.
    ///
    /// # Safety
    /// `out` has `size` bytes, a multiple of the word size.
    unsafe fn store(state: *const Self::State, out: *mut u8, size: usize);
}

/// Add data to a hash. `partial` bytes are in `buf`.
///
/// # Safety
/// `buf` has one block, `partial` is less than that and `data` has `len` bytes.
#[inline]
pub(crate) unsafe fn update<H: MerkleDamgard>(
    state: *mut H::State,
    buf: *mut u8,
    mut partial: usize,
    mut data: *const u8,
    mut len: usize,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if partial.wrapping_add(len) >= H::BLOCK_SIZE {
            if partial != 0 {
                let l = H::BLOCK_SIZE - partial;

                buf.add(partial).copy_from_nonoverlapping(data, l);
                data = data.add(l);
                len -= l;
                H::blocks(state, buf, 1);
            }

            let nblocks = len / H::BLOCK_SIZE;
            len %= H::BLOCK_SIZE;
            if nblocks != 0 {
                H::blocks(state, data, nblocks);
                data = data.add(nblocks * H::BLOCK_SIZE);
            }
            partial = 0;
        }
        if len != 0 {
            buf.add(partial).copy_from_nonoverlapping(data, len);
        }
    }
}

/// Pad and process the last data, which is the first `partial` bytes of `buf`.
/// `bits` is the length of the whole message.
///
/// # Safety
/// `buf` has one block and `partial` is less than that.
#[inline]
pub(crate) unsafe fn finish<H: MerkleDamgard>(
    state: *mut H::State,
    buf: *mut u8,
    mut partial: usize,
    bits: u128,
) {
    let length_at = H::BLOCK_SIZE - H::LENGTH_SIZE;
    let length = H::encode_length(bits);

    // SAFETY: Guaranteed by the caller.
    unsafe {
        *buf.add(partial) = 0x80;
        partial += 1;
        if partial > length_at {
            buf.add(partial).write_bytes(0, H::BLOCK_SIZE - partial);
            H::blocks(state, buf, 1);
            partial = 0;
        }
        buf.add(partial).write_bytes(0, length_at - partial);
        buf.add(length_at)
            .copy_from_nonoverlapping(length.as_ptr().add(16 - H::LENGTH_SIZE), H::LENGTH_SIZE);
        H::blocks(state, buf, 1);
    }
}

/// Prepare the states of HMAC after the inner and the outer key block.
/// `hash_key` writes the digest of a key that is longer than a block.
///
/// # Safety
/// The states are valid for writes and `raw_key` has `raw_key_len` bytes.
pub(crate) unsafe fn hmac_prepare_key<H: MerkleDamgard>(
    istate: *mut H::State,
    ostate: *mut H::State,
    raw_key: *const u8,
    raw_key_len: usize,
    iv: &H::State,
    hash_key: unsafe extern "C" fn(*const u8, usize, *mut u8),
) {
    #[repr(C, align(8))]
    struct DerivedKey([u8; MAX_BLOCK_SIZE]);
    let mut derived_key = DerivedKey([0; MAX_BLOCK_SIZE]);

    // SAFETY: Guaranteed by the caller; a block and a digest fit in the key.
    unsafe {
        let key = derived_key.0.as_mut_ptr();
        if raw_key_len > H::BLOCK_SIZE {
            hash_key(raw_key, raw_key_len, key);
        } else if raw_key_len != 0 {
            key.copy_from_nonoverlapping(raw_key, raw_key_len);
        }

        for b in &mut derived_key.0 {
            *b ^= HMAC_IPAD_VALUE;
        }
        istate.write(*iv);
        H::blocks(istate, derived_key.0.as_ptr(), 1);

        for b in &mut derived_key.0 {
            *b ^= HMAC_OPAD_VALUE ^ HMAC_IPAD_VALUE;
        }
        ostate.write(*iv);
        H::blocks(ostate, derived_key.0.as_ptr(), 1);

        memzero_explicit(&mut derived_key);
    }
}

/// Compute the outer hash, which gives the HMAC value, of the inner digest in
/// `buf`.
///
/// # Safety
/// `buf` has one block and `out` has `digest_size` bytes.
#[inline]
pub(crate) unsafe fn hmac_finish<H: MerkleDamgard>(
    ostate: *mut H::State,
    buf: *mut u8,
    out: *mut u8,
    digest_size: usize,
) {
    // SAFETY: Guaranteed by the caller. The digest, the padding and the length
    // fit in one block.
    unsafe {
        finish::<H>(
            ostate,
            buf,
            digest_size,
            8 * (H::BLOCK_SIZE + digest_size) as u128,
        );
        H::store(ostate, out, digest_size);
    }
}
