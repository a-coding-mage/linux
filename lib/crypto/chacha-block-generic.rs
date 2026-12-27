// SPDX-License-Identifier: GPL-2.0-or-later
/*
 * The "hash function" used as the core of the ChaCha stream cipher (RFC7539)
 *
 * Copyright (C) 2015 Martin Willi
 */

use super::memzero::memzero_explicit;
use core::ffi::c_int;

/// `struct chacha_state`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ChachaState {
    x: [u32; 16],
}

fn chacha_permute(state: &mut ChachaState, nrounds: c_int) {
    let x = &mut state.x;

    // Whitelist the allowed round counts.
    super::warn_on_once(nrounds != 20 && nrounds != 12);

    macro_rules! quarter_round {
        ($a:literal, $b:literal, $c:literal, $d:literal) => {
            x[$a] = x[$a].wrapping_add(x[$b]);
            x[$d] = (x[$d] ^ x[$a]).rotate_left(16);
            x[$c] = x[$c].wrapping_add(x[$d]);
            x[$b] = (x[$b] ^ x[$c]).rotate_left(12);
            x[$a] = x[$a].wrapping_add(x[$b]);
            x[$d] = (x[$d] ^ x[$a]).rotate_left(8);
            x[$c] = x[$c].wrapping_add(x[$d]);
            x[$b] = (x[$b] ^ x[$c]).rotate_left(7);
        };
    }

    let mut i = 0;
    while i < nrounds {
        quarter_round!(0, 4, 8, 12);
        quarter_round!(1, 5, 9, 13);
        quarter_round!(2, 6, 10, 14);
        quarter_round!(3, 7, 11, 15);
        quarter_round!(0, 5, 10, 15);
        quarter_round!(1, 6, 11, 12);
        quarter_round!(2, 7, 8, 13);
        quarter_round!(3, 4, 9, 14);
        i += 2;
    }
}

/// Generate one keystream block and increment the block counter.
///
/// This is the ChaCha core, a function from 64-byte strings to 64-byte strings.
/// The caller has already converted the endianness of the input. This function
/// also handles incrementing the block counter in the input matrix.
///
/// `nrounds` is the number of rounds (20 or 12; 20 is recommended).
///
/// # Safety
/// `state` is valid and `out` has 64 bytes.
#[no_mangle]
pub unsafe extern "C" fn chacha_block_generic(
    state: *mut ChachaState,
    out: *mut u8,
    nrounds: c_int,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let mut permuted_state = *state;

        chacha_permute(&mut permuted_state, nrounds);
        for i in 0..16 {
            let word = permuted_state.x[i].wrapping_add((*state).x[i]);
            out.add(i * 4)
                .cast::<[u8; 4]>()
                .write_unaligned(word.to_le_bytes());
        }
        (*state).x[12] = (*state).x[12].wrapping_add(1);

        memzero_explicit(&mut permuted_state);
    }
}

/// Abbreviated ChaCha core, for XChaCha.
///
/// HChaCha is the ChaCha equivalent of HSalsa and is an intermediate step
/// towards XChaCha (see https://cr.yp.to/snuffle/xsalsa-20081128.pdf). HChaCha
/// skips the final addition of the initial state, and outputs only certain words
/// of the state. It should not be used for streaming directly.
///
/// `nrounds` is the number of rounds (20 or 12; 20 is recommended).
///
/// # Safety
/// `state` is valid and `out` has 8 words.
#[no_mangle]
pub unsafe extern "C" fn hchacha_block_generic(
    state: *const ChachaState,
    out: *mut u32,
    nrounds: c_int,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let mut permuted_state = *state;

        chacha_permute(&mut permuted_state, nrounds);
        out.copy_from_nonoverlapping(permuted_state.x.as_ptr(), 4);
        out.add(4)
            .copy_from_nonoverlapping(permuted_state.x.as_ptr().add(12), 4);

        memzero_explicit(&mut permuted_state);
    }
}
