// SPDX-License-Identifier: GPL-2.0
/*
 * Copyright (C) 2017-2019 Linaro Ltd <ard.biesheuvel@linaro.org>
 * Copyright 2026 Google LLC
 */

use core::ffi::{c_int, c_uint};

pub use self::block::*;
#[cfg(CONFIG_CRYPTO_LIB_AES_CBC)]
pub use self::cbc::*;
#[cfg(CONFIG_CRYPTO_LIB_AES_CBC_MACS)]
pub use self::cbc_macs::*;
#[cfg(CONFIG_CRYPTO_LIB_AES_CCM)]
pub use self::ccm::*;
#[cfg(CONFIG_CRYPTO_LIB_AES_CTR)]
pub use self::ctr::*;
#[cfg(CONFIG_CRYPTO_LIB_AES_ECB)]
pub use self::ecb::*;
#[cfg(CONFIG_CRYPTO_FIPS)]
pub use self::fips::*;
#[cfg(CONFIG_CRYPTO_LIB_AES_GCM)]
pub use self::gcm::*;
#[cfg(CONFIG_CRYPTO_LIB_AES_XTS)]
pub use self::xts::*;

const BLOCK_SIZE: usize = 16;
const KEYSIZE_128: usize = 16;
const KEYSIZE_192: usize = 24;
const KEYSIZE_256: usize = 32;
const MAX_KEYLENGTH_U32: usize = 60;
const EINVAL: c_int = 22;

/// The round keys of `union aes_enckey_arch` and `union aes_invkey_arch`.
type RoundKeys = [u32; MAX_KEYLENGTH_U32];

/// `struct aes_enckey`: a key for encryption only.
#[repr(C)]
pub struct EncKey {
    len: u32,
    nrounds: u32,
    padding: [u32; 2],
    k: RoundKeys,
}

/// `struct aes_key`: a key for encryption and decryption. The first field is
/// all that encryption needs, so a pointer to this is also a pointer to an
/// [`EncKey`].
#[repr(C)]
pub struct Key {
    enc: EncKey,
    inv_k: RoundKeys,
}

/// `struct crypto_aes_ctx`.
#[repr(C)]
pub struct AesCtx {
    key_enc: RoundKeys,
    key_dec: RoundKeys,
    key_length: u32,
}

/// A block aligned for access by words.
#[repr(C, align(8))]
#[derive(Clone, Copy)]
struct Block([u8; BLOCK_SIZE]);

/// `WARN_ON_ONCE()`, once for each place that uses it.
#[allow(unused_macros)] // Not every configuration has a mode that uses it.
macro_rules! warn_on_once {
    ($condition:expr) => {{
        static WARNED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
        let condition = $condition;

        if condition && !WARNED.swap(true, core::sync::atomic::Ordering::Relaxed) {
            crate::warn();
        }
        condition
    }};
}

/// `crypto_xor_cpy()` for one block. `dst` may be the same as a source.
///
/// # Safety
/// All areas have 16 bytes.
#[allow(dead_code)] // Not every configuration has a mode that uses it.
#[inline(always)]
unsafe fn xor_block(dst: *mut u8, src1: *const u8, src2: *const u8) {
    let (dst, src1, src2) = (dst.cast::<u64>(), src1.cast::<u64>(), src2.cast::<u64>());

    for i in 0..2 {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            dst.add(i)
                .write_unaligned(src1.add(i).read_unaligned() ^ src2.add(i).read_unaligned());
        }
    }
}

/// `crypto_xor_cpy()` for less than two blocks. `dst` may be the same as a
/// source.
///
/// # Safety
/// All areas have `len` bytes.
#[allow(dead_code)] // Not every configuration has a mode that uses it.
#[inline(always)]
unsafe fn xor_bytes(dst: *mut u8, src1: *const u8, src2: *const u8, len: usize) {
    extern "C" {
        fn __crypto_xor(dst: *mut u8, src1: *const u8, src2: *const u8, size: c_uint);
    }

    // SAFETY: Guaranteed by the caller.
    unsafe { __crypto_xor(dst, src1, src2, len as c_uint) };
}

/// Copy one block.
///
/// # Safety
/// Both areas have 16 bytes. They may be the same.
#[allow(dead_code)] // Not every configuration has a mode that uses it.
#[inline(always)]
unsafe fn copy_block(dst: *mut u8, src: *const u8) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        dst.cast::<Unaligned>()
            .write(src.cast::<Unaligned>().read())
    };
}

#[allow(dead_code)]
type Unaligned = [u8; BLOCK_SIZE];

/// `round_down(len, AES_BLOCK_SIZE)`.
#[allow(dead_code)] // Not every configuration has a mode that uses it.
#[inline(always)]
const fn whole_blocks(len: usize) -> usize {
    len & !(BLOCK_SIZE - 1)
}

/// Compare a tag with the expected one without leaking where they differ.
///
/// # Safety
/// Both areas have `len` bytes.
#[cfg(any(CONFIG_CRYPTO_LIB_AES_GCM, CONFIG_CRYPTO_LIB_AES_CCM))]
unsafe fn check_tag(a: *const u8, b: *const u8, len: usize) -> c_int {
    extern "C" {
        fn __crypto_memneq(
            a: *const core::ffi::c_void,
            b: *const core::ffi::c_void,
            size: usize,
        ) -> core::ffi::c_ulong;
    }

    // SAFETY: Guaranteed by the caller.
    if unsafe { __crypto_memneq(a.cast(), b.cast(), len) } != 0 {
        -EBADMSG
    } else {
        0
    }
}

#[cfg(any(CONFIG_CRYPTO_LIB_AES_GCM, CONFIG_CRYPTO_LIB_AES_CCM))]
const EBADMSG: c_int = 74;

/// The block cipher and its keys.
mod block {
    use super::*;

    /// A table that begins on a cache line.
    #[repr(C, align(64))]
    pub struct Table<T, const N: usize>([T; N]);

    /// The step for reading a table into the cache. The native leaves check that
    /// no cache line is smaller.
    const PREFETCH_STEP: usize = 64;

    /// The substitution box of AES.
    #[no_mangle]
    #[allow(non_upper_case_globals)]
    pub static crypto_aes_sbox: Table<u8, 256> = Table([
        0x63, 0x7c, 0x77, 0x7b, 0xf2, 0x6b, 0x6f, 0xc5, 0x30, 0x01, 0x67, 0x2b, 0xfe, 0xd7, 0xab,
        0x76, 0xca, 0x82, 0xc9, 0x7d, 0xfa, 0x59, 0x47, 0xf0, 0xad, 0xd4, 0xa2, 0xaf, 0x9c, 0xa4,
        0x72, 0xc0, 0xb7, 0xfd, 0x93, 0x26, 0x36, 0x3f, 0xf7, 0xcc, 0x34, 0xa5, 0xe5, 0xf1, 0x71,
        0xd8, 0x31, 0x15, 0x04, 0xc7, 0x23, 0xc3, 0x18, 0x96, 0x05, 0x9a, 0x07, 0x12, 0x80, 0xe2,
        0xeb, 0x27, 0xb2, 0x75, 0x09, 0x83, 0x2c, 0x1a, 0x1b, 0x6e, 0x5a, 0xa0, 0x52, 0x3b, 0xd6,
        0xb3, 0x29, 0xe3, 0x2f, 0x84, 0x53, 0xd1, 0x00, 0xed, 0x20, 0xfc, 0xb1, 0x5b, 0x6a, 0xcb,
        0xbe, 0x39, 0x4a, 0x4c, 0x58, 0xcf, 0xd0, 0xef, 0xaa, 0xfb, 0x43, 0x4d, 0x33, 0x85, 0x45,
        0xf9, 0x02, 0x7f, 0x50, 0x3c, 0x9f, 0xa8, 0x51, 0xa3, 0x40, 0x8f, 0x92, 0x9d, 0x38, 0xf5,
        0xbc, 0xb6, 0xda, 0x21, 0x10, 0xff, 0xf3, 0xd2, 0xcd, 0x0c, 0x13, 0xec, 0x5f, 0x97, 0x44,
        0x17, 0xc4, 0xa7, 0x7e, 0x3d, 0x64, 0x5d, 0x19, 0x73, 0x60, 0x81, 0x4f, 0xdc, 0x22, 0x2a,
        0x90, 0x88, 0x46, 0xee, 0xb8, 0x14, 0xde, 0x5e, 0x0b, 0xdb, 0xe0, 0x32, 0x3a, 0x0a, 0x49,
        0x06, 0x24, 0x5c, 0xc2, 0xd3, 0xac, 0x62, 0x91, 0x95, 0xe4, 0x79, 0xe7, 0xc8, 0x37, 0x6d,
        0x8d, 0xd5, 0x4e, 0xa9, 0x6c, 0x56, 0xf4, 0xea, 0x65, 0x7a, 0xae, 0x08, 0xba, 0x78, 0x25,
        0x2e, 0x1c, 0xa6, 0xb4, 0xc6, 0xe8, 0xdd, 0x74, 0x1f, 0x4b, 0xbd, 0x8b, 0x8a, 0x70, 0x3e,
        0xb5, 0x66, 0x48, 0x03, 0xf6, 0x0e, 0x61, 0x35, 0x57, 0xb9, 0x86, 0xc1, 0x1d, 0x9e, 0xe1,
        0xf8, 0x98, 0x11, 0x69, 0xd9, 0x8e, 0x94, 0x9b, 0x1e, 0x87, 0xe9, 0xce, 0x55, 0x28, 0xdf,
        0x8c, 0xa1, 0x89, 0x0d, 0xbf, 0xe6, 0x42, 0x68, 0x41, 0x99, 0x2d, 0x0f, 0xb0, 0x54, 0xbb,
        0x16,
    ]);

    /// The inverse substitution box of AES.
    #[no_mangle]
    #[allow(non_upper_case_globals)]
    pub static crypto_aes_inv_sbox: Table<u8, 256> = Table([
        0x52, 0x09, 0x6a, 0xd5, 0x30, 0x36, 0xa5, 0x38, 0xbf, 0x40, 0xa3, 0x9e, 0x81, 0xf3, 0xd7,
        0xfb, 0x7c, 0xe3, 0x39, 0x82, 0x9b, 0x2f, 0xff, 0x87, 0x34, 0x8e, 0x43, 0x44, 0xc4, 0xde,
        0xe9, 0xcb, 0x54, 0x7b, 0x94, 0x32, 0xa6, 0xc2, 0x23, 0x3d, 0xee, 0x4c, 0x95, 0x0b, 0x42,
        0xfa, 0xc3, 0x4e, 0x08, 0x2e, 0xa1, 0x66, 0x28, 0xd9, 0x24, 0xb2, 0x76, 0x5b, 0xa2, 0x49,
        0x6d, 0x8b, 0xd1, 0x25, 0x72, 0xf8, 0xf6, 0x64, 0x86, 0x68, 0x98, 0x16, 0xd4, 0xa4, 0x5c,
        0xcc, 0x5d, 0x65, 0xb6, 0x92, 0x6c, 0x70, 0x48, 0x50, 0xfd, 0xed, 0xb9, 0xda, 0x5e, 0x15,
        0x46, 0x57, 0xa7, 0x8d, 0x9d, 0x84, 0x90, 0xd8, 0xab, 0x00, 0x8c, 0xbc, 0xd3, 0x0a, 0xf7,
        0xe4, 0x58, 0x05, 0xb8, 0xb3, 0x45, 0x06, 0xd0, 0x2c, 0x1e, 0x8f, 0xca, 0x3f, 0x0f, 0x02,
        0xc1, 0xaf, 0xbd, 0x03, 0x01, 0x13, 0x8a, 0x6b, 0x3a, 0x91, 0x11, 0x41, 0x4f, 0x67, 0xdc,
        0xea, 0x97, 0xf2, 0xcf, 0xce, 0xf0, 0xb4, 0xe6, 0x73, 0x96, 0xac, 0x74, 0x22, 0xe7, 0xad,
        0x35, 0x85, 0xe2, 0xf9, 0x37, 0xe8, 0x1c, 0x75, 0xdf, 0x6e, 0x47, 0xf1, 0x1a, 0x71, 0x1d,
        0x29, 0xc5, 0x89, 0x6f, 0xb7, 0x62, 0x0e, 0xaa, 0x18, 0xbe, 0x1b, 0xfc, 0x56, 0x3e, 0x4b,
        0xc6, 0xd2, 0x79, 0x20, 0x9a, 0xdb, 0xc0, 0xfe, 0x78, 0xcd, 0x5a, 0xf4, 0x1f, 0xdd, 0xa8,
        0x33, 0x88, 0x07, 0xc7, 0x31, 0xb1, 0x12, 0x10, 0x59, 0x27, 0x80, 0xec, 0x5f, 0x60, 0x51,
        0x7f, 0xa9, 0x19, 0xb5, 0x4a, 0x0d, 0x2d, 0xe5, 0x7a, 0x9f, 0x93, 0xc9, 0x9c, 0xef, 0xa0,
        0xe0, 0x3b, 0x4d, 0xae, 0x2a, 0xf5, 0xb0, 0xc8, 0xeb, 0xbb, 0x3c, 0x83, 0x53, 0x99, 0x61,
        0x17, 0x2b, 0x04, 0x7e, 0xba, 0x77, 0xd6, 0x26, 0xe1, 0x69, 0x14, 0x63, 0x55, 0x21, 0x0c,
        0x7d,
    ]);

    /// aes_enc_tab[i] contains MixColumn([SubByte(i), 0, 0, 0]).
    #[no_mangle]
    #[allow(non_upper_case_globals)]
    pub static aes_enc_tab: Table<u32, 256> = Table([
        0xa56363c6, 0x847c7cf8, 0x997777ee, 0x8d7b7bf6, 0x0df2f2ff, 0xbd6b6bd6, 0xb16f6fde,
        0x54c5c591, 0x50303060, 0x03010102, 0xa96767ce, 0x7d2b2b56, 0x19fefee7, 0x62d7d7b5,
        0xe6abab4d, 0x9a7676ec, 0x45caca8f, 0x9d82821f, 0x40c9c989, 0x877d7dfa, 0x15fafaef,
        0xeb5959b2, 0xc947478e, 0x0bf0f0fb, 0xecadad41, 0x67d4d4b3, 0xfda2a25f, 0xeaafaf45,
        0xbf9c9c23, 0xf7a4a453, 0x967272e4, 0x5bc0c09b, 0xc2b7b775, 0x1cfdfde1, 0xae93933d,
        0x6a26264c, 0x5a36366c, 0x413f3f7e, 0x02f7f7f5, 0x4fcccc83, 0x5c343468, 0xf4a5a551,
        0x34e5e5d1, 0x08f1f1f9, 0x937171e2, 0x73d8d8ab, 0x53313162, 0x3f15152a, 0x0c040408,
        0x52c7c795, 0x65232346, 0x5ec3c39d, 0x28181830, 0xa1969637, 0x0f05050a, 0xb59a9a2f,
        0x0907070e, 0x36121224, 0x9b80801b, 0x3de2e2df, 0x26ebebcd, 0x6927274e, 0xcdb2b27f,
        0x9f7575ea, 0x1b090912, 0x9e83831d, 0x742c2c58, 0x2e1a1a34, 0x2d1b1b36, 0xb26e6edc,
        0xee5a5ab4, 0xfba0a05b, 0xf65252a4, 0x4d3b3b76, 0x61d6d6b7, 0xceb3b37d, 0x7b292952,
        0x3ee3e3dd, 0x712f2f5e, 0x97848413, 0xf55353a6, 0x68d1d1b9, 0x00000000, 0x2cededc1,
        0x60202040, 0x1ffcfce3, 0xc8b1b179, 0xed5b5bb6, 0xbe6a6ad4, 0x46cbcb8d, 0xd9bebe67,
        0x4b393972, 0xde4a4a94, 0xd44c4c98, 0xe85858b0, 0x4acfcf85, 0x6bd0d0bb, 0x2aefefc5,
        0xe5aaaa4f, 0x16fbfbed, 0xc5434386, 0xd74d4d9a, 0x55333366, 0x94858511, 0xcf45458a,
        0x10f9f9e9, 0x06020204, 0x817f7ffe, 0xf05050a0, 0x443c3c78, 0xba9f9f25, 0xe3a8a84b,
        0xf35151a2, 0xfea3a35d, 0xc0404080, 0x8a8f8f05, 0xad92923f, 0xbc9d9d21, 0x48383870,
        0x04f5f5f1, 0xdfbcbc63, 0xc1b6b677, 0x75dadaaf, 0x63212142, 0x30101020, 0x1affffe5,
        0x0ef3f3fd, 0x6dd2d2bf, 0x4ccdcd81, 0x140c0c18, 0x35131326, 0x2fececc3, 0xe15f5fbe,
        0xa2979735, 0xcc444488, 0x3917172e, 0x57c4c493, 0xf2a7a755, 0x827e7efc, 0x473d3d7a,
        0xac6464c8, 0xe75d5dba, 0x2b191932, 0x957373e6, 0xa06060c0, 0x98818119, 0xd14f4f9e,
        0x7fdcdca3, 0x66222244, 0x7e2a2a54, 0xab90903b, 0x8388880b, 0xca46468c, 0x29eeeec7,
        0xd3b8b86b, 0x3c141428, 0x79dedea7, 0xe25e5ebc, 0x1d0b0b16, 0x76dbdbad, 0x3be0e0db,
        0x56323264, 0x4e3a3a74, 0x1e0a0a14, 0xdb494992, 0x0a06060c, 0x6c242448, 0xe45c5cb8,
        0x5dc2c29f, 0x6ed3d3bd, 0xefacac43, 0xa66262c4, 0xa8919139, 0xa4959531, 0x37e4e4d3,
        0x8b7979f2, 0x32e7e7d5, 0x43c8c88b, 0x5937376e, 0xb76d6dda, 0x8c8d8d01, 0x64d5d5b1,
        0xd24e4e9c, 0xe0a9a949, 0xb46c6cd8, 0xfa5656ac, 0x07f4f4f3, 0x25eaeacf, 0xaf6565ca,
        0x8e7a7af4, 0xe9aeae47, 0x18080810, 0xd5baba6f, 0x887878f0, 0x6f25254a, 0x722e2e5c,
        0x241c1c38, 0xf1a6a657, 0xc7b4b473, 0x51c6c697, 0x23e8e8cb, 0x7cdddda1, 0x9c7474e8,
        0x211f1f3e, 0xdd4b4b96, 0xdcbdbd61, 0x868b8b0d, 0x858a8a0f, 0x907070e0, 0x423e3e7c,
        0xc4b5b571, 0xaa6666cc, 0xd8484890, 0x05030306, 0x01f6f6f7, 0x120e0e1c, 0xa36161c2,
        0x5f35356a, 0xf95757ae, 0xd0b9b969, 0x91868617, 0x58c1c199, 0x271d1d3a, 0xb99e9e27,
        0x38e1e1d9, 0x13f8f8eb, 0xb398982b, 0x33111122, 0xbb6969d2, 0x70d9d9a9, 0x898e8e07,
        0xa7949433, 0xb69b9b2d, 0x221e1e3c, 0x92878715, 0x20e9e9c9, 0x49cece87, 0xff5555aa,
        0x78282850, 0x7adfdfa5, 0x8f8c8c03, 0xf8a1a159, 0x80898909, 0x170d0d1a, 0xdabfbf65,
        0x31e6e6d7, 0xc6424284, 0xb86868d0, 0xc3414182, 0xb0999929, 0x772d2d5a, 0x110f0f1e,
        0xcbb0b07b, 0xfc5454a8, 0xd6bbbb6d, 0x3a16162c,
    ]);

    /// aes_dec_tab[i] contains InvMixColumn([InvSubByte(i), 0, 0, 0]).
    #[no_mangle]
    #[allow(non_upper_case_globals)]
    pub static aes_dec_tab: Table<u32, 256> = Table([
        0x50a7f451, 0x5365417e, 0xc3a4171a, 0x965e273a, 0xcb6bab3b, 0xf1459d1f, 0xab58faac,
        0x9303e34b, 0x55fa3020, 0xf66d76ad, 0x9176cc88, 0x254c02f5, 0xfcd7e54f, 0xd7cb2ac5,
        0x80443526, 0x8fa362b5, 0x495ab1de, 0x671bba25, 0x980eea45, 0xe1c0fe5d, 0x02752fc3,
        0x12f04c81, 0xa397468d, 0xc6f9d36b, 0xe75f8f03, 0x959c9215, 0xeb7a6dbf, 0xda595295,
        0x2d83bed4, 0xd3217458, 0x2969e049, 0x44c8c98e, 0x6a89c275, 0x78798ef4, 0x6b3e5899,
        0xdd71b927, 0xb64fe1be, 0x17ad88f0, 0x66ac20c9, 0xb43ace7d, 0x184adf63, 0x82311ae5,
        0x60335197, 0x457f5362, 0xe07764b1, 0x84ae6bbb, 0x1ca081fe, 0x942b08f9, 0x58684870,
        0x19fd458f, 0x876cde94, 0xb7f87b52, 0x23d373ab, 0xe2024b72, 0x578f1fe3, 0x2aab5566,
        0x0728ebb2, 0x03c2b52f, 0x9a7bc586, 0xa50837d3, 0xf2872830, 0xb2a5bf23, 0xba6a0302,
        0x5c8216ed, 0x2b1ccf8a, 0x92b479a7, 0xf0f207f3, 0xa1e2694e, 0xcdf4da65, 0xd5be0506,
        0x1f6234d1, 0x8afea6c4, 0x9d532e34, 0xa055f3a2, 0x32e18a05, 0x75ebf6a4, 0x39ec830b,
        0xaaef6040, 0x069f715e, 0x51106ebd, 0xf98a213e, 0x3d06dd96, 0xae053edd, 0x46bde64d,
        0xb58d5491, 0x055dc471, 0x6fd40604, 0xff155060, 0x24fb9819, 0x97e9bdd6, 0xcc434089,
        0x779ed967, 0xbd42e8b0, 0x888b8907, 0x385b19e7, 0xdbeec879, 0x470a7ca1, 0xe90f427c,
        0xc91e84f8, 0x00000000, 0x83868009, 0x48ed2b32, 0xac70111e, 0x4e725a6c, 0xfbff0efd,
        0x5638850f, 0x1ed5ae3d, 0x27392d36, 0x64d90f0a, 0x21a65c68, 0xd1545b9b, 0x3a2e3624,
        0xb1670a0c, 0x0fe75793, 0xd296eeb4, 0x9e919b1b, 0x4fc5c080, 0xa220dc61, 0x694b775a,
        0x161a121c, 0x0aba93e2, 0xe52aa0c0, 0x43e0223c, 0x1d171b12, 0x0b0d090e, 0xadc78bf2,
        0xb9a8b62d, 0xc8a91e14, 0x8519f157, 0x4c0775af, 0xbbdd99ee, 0xfd607fa3, 0x9f2601f7,
        0xbcf5725c, 0xc53b6644, 0x347efb5b, 0x7629438b, 0xdcc623cb, 0x68fcedb6, 0x63f1e4b8,
        0xcadc31d7, 0x10856342, 0x40229713, 0x2011c684, 0x7d244a85, 0xf83dbbd2, 0x1132f9ae,
        0x6da129c7, 0x4b2f9e1d, 0xf330b2dc, 0xec52860d, 0xd0e3c177, 0x6c16b32b, 0x99b970a9,
        0xfa489411, 0x2264e947, 0xc48cfca8, 0x1a3ff0a0, 0xd82c7d56, 0xef903322, 0xc74e4987,
        0xc1d138d9, 0xfea2ca8c, 0x360bd498, 0xcf81f5a6, 0x28de7aa5, 0x268eb7da, 0xa4bfad3f,
        0xe49d3a2c, 0x0d927850, 0x9bcc5f6a, 0x62467e54, 0xc2138df6, 0xe8b8d890, 0x5ef7392e,
        0xf5afc382, 0xbe805d9f, 0x7c93d069, 0xa92dd56f, 0xb31225cf, 0x3b99acc8, 0xa77d1810,
        0x6e639ce8, 0x7bbb3bdb, 0x097826cd, 0xf418596e, 0x01b79aec, 0xa89a4f83, 0x656e95e6,
        0x7ee6ffaa, 0x08cfbc21, 0xe6e815ef, 0xd99be7ba, 0xce366f4a, 0xd4099fea, 0xd67cb029,
        0xafb2a431, 0x31233f2a, 0x3094a5c6, 0xc066a235, 0x37bc4e74, 0xa6ca82fc, 0xb0d090e0,
        0x15d8a733, 0x4a9804f1, 0xf7daec41, 0x0e50cd7f, 0x2ff69117, 0x8dd64d76, 0x4db0ef43,
        0x544daacc, 0xdf0496e4, 0xe3b5d19e, 0x1b886a4c, 0xb81f2cc1, 0x7f516546, 0x04ea5e9d,
        0x5d358c01, 0x737487fa, 0x2e410bfb, 0x5a1d67b3, 0x52d2db92, 0x335610e9, 0x1347d66d,
        0x8c61d79a, 0x7a0ca137, 0x8e14f859, 0x893c13eb, 0xee27a9ce, 0x35c961b7, 0xede51ce1,
        0x3cb1477a, 0x59dfd29c, 0x3f73f255, 0x79ce1418, 0xbf37c773, 0xeacdf753, 0x5baafd5f,
        0x146f3ddf, 0x86db4478, 0x81f3afca, 0x3ec468b9, 0x2c342438, 0x5f40a3c2, 0x72c31d16,
        0x0c25e2bc, 0x8b493c28, 0x41950dff, 0x7101a839, 0xdeb30c08, 0x9ce4b4d8, 0x90c15664,
        0x6184cb7b, 0x70b632d5, 0x745c6c48, 0x4257b8d0,
    ]);

    extern "C" {
        // The code for this processor, in aes_helpers.c. The output may be the same
        // as the input.
        fn lupos_aes_preparekey(
            k: *mut RoundKeys,
            inv_k: *mut RoundKeys,
            in_key: *const u8,
            key_len: c_int,
            nrounds: c_int,
        );
        fn lupos_aes_encrypt(key: *const EncKey, out: *mut u8, input: *const u8);
        fn lupos_aes_decrypt(key: *const Key, out: *mut u8, input: *const u8);
    }

    impl<T, const N: usize> Table<T, N> {
        /// Read the whole table, so that it is in the L1 cache.
        #[inline(always)]
        fn prefetch(&self) {
            let mem = self.0.as_ptr().cast::<u8>();

            for i in (0..core::mem::size_of_val(&self.0)).step_by(PREFETCH_STEP) {
                // SAFETY: `i` is inside the table.
                unsafe { mem.add(i).read_volatile() };
            }
            core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
        }
    }

    const fn mul_by_x(w: u32) -> u32 {
        let x = w & 0x7f7f7f7f;
        let y = w & 0x80808080;

        // multiply by polynomial 'x' (0b10) in GF(2^8)
        (x << 1) ^ ((y >> 7) * 0x1b)
    }

    const fn mul_by_x2(w: u32) -> u32 {
        let x = w & 0x3f3f3f3f;
        let y = w & 0x80808080;
        let z = w & 0x40404040;

        // multiply by polynomial 'x^2' (0b100) in GF(2^8)
        (x << 2) ^ ((y >> 7) * 0x36) ^ ((z >> 6) * 0x1b)
    }

    const fn mix_columns(x: u32) -> u32 {
        // Perform the following matrix multiplication in GF(2^8)
        //
        // | 0x2 0x3 0x1 0x1 |   | x[0] |
        // | 0x1 0x2 0x3 0x1 |   | x[1] |
        // | 0x1 0x1 0x2 0x3 | x | x[2] |
        // | 0x3 0x1 0x1 0x2 |   | x[3] |
        let y = mul_by_x(x) ^ x.rotate_right(16);

        y ^ (x ^ y).rotate_right(8)
    }

    const fn inv_mix_columns(x: u32) -> u32 {
        // Perform the following matrix multiplication in GF(2^8)
        //
        // | 0xe 0xb 0xd 0x9 |   | x[0] |
        // | 0x9 0xe 0xb 0xd |   | x[1] |
        // | 0xd 0x9 0xe 0xb | x | x[2] |
        // | 0xb 0xd 0x9 0xe |   | x[3] |
        //
        // which can conveniently be reduced to
        //
        // | 0x2 0x3 0x1 0x1 |   | 0x5 0x0 0x4 0x0 |   | x[0] |
        // | 0x1 0x2 0x3 0x1 |   | 0x0 0x5 0x0 0x4 |   | x[1] |
        // | 0x1 0x1 0x2 0x3 | x | 0x4 0x0 0x5 0x0 | x | x[2] |
        // | 0x3 0x1 0x1 0x2 |   | 0x0 0x4 0x0 0x5 |   | x[3] |
        let y = mul_by_x2(x);

        mix_columns(x ^ y ^ y.rotate_right(16))
    }

    fn subw(w: u32) -> u32 {
        u32::from_le_bytes(w.to_le_bytes().map(|b| crypto_aes_sbox.0[b as usize]))
    }

    /// Expand a key of 16, 24 or 32 bytes without special instructions.
    ///
    /// # Safety
    /// `rndkeys` has room for the round keys and so has `inv_rndkeys`, unless it
    /// is null. `in_key` has `key_len` bytes.
    #[no_mangle]
    pub unsafe extern "C" fn lupos_aes_expandkey_generic(
        rndkeys: *mut u32,
        inv_rndkeys: *mut u32,
        in_key: *const u8,
        key_len: c_int,
    ) {
        // SAFETY: Guaranteed by the caller.
        let rk = unsafe { &mut *rndkeys.cast::<RoundKeys>() };
        let key_len = key_len as usize;
        let kwords = key_len / 4;
        let mut rc = 1;

        for (i, word) in rk[..kwords].iter_mut().enumerate() {
            // SAFETY: The key has `kwords` words.
            *word = u32::from_le(unsafe { in_key.cast::<u32>().add(i).read_unaligned() });
        }

        for i in 0..10 {
            let rki = i * kwords;
            let rko = rki + kwords;

            rk[rko] = subw(rk[rko - 1]).rotate_right(8) ^ rc ^ rk[rki];
            for j in 1..4 {
                rk[rko + j] = rk[rko + j - 1] ^ rk[rki + j];
            }

            if key_len == KEYSIZE_192 {
                if i >= 7 {
                    break;
                }
                rk[rko + 4] = rk[rko + 3] ^ rk[rki + 4];
                rk[rko + 5] = rk[rko + 4] ^ rk[rki + 5];
            } else if key_len == KEYSIZE_256 {
                if i >= 6 {
                    break;
                }
                rk[rko + 4] = subw(rk[rko + 3]) ^ rk[rki + 4];
                for j in 5..8 {
                    rk[rko + j] = rk[rko + j - 1] ^ rk[rki + j];
                }
            }
            rc = mul_by_x(rc);
        }

        // Generate the decryption keys for the Equivalent Inverse Cipher.
        // This involves reversing the order of the round keys, and applying
        // the Inverse Mix Columns transformation to all but the first and
        // the last one.
        if inv_rndkeys.is_null() {
            return;
        }
        // SAFETY: Guaranteed by the caller.
        let inv = unsafe { &mut *inv_rndkeys.cast::<RoundKeys>() };
        let last = key_len + 24;

        inv[..4].copy_from_slice(&rk[last..last + 4]);
        for i in (4..last).step_by(4) {
            for j in 0..4 {
                inv[i + j] = inv_mix_columns(rk[last - i + j]);
            }
        }
        inv[last..last + 4].copy_from_slice(&rk[..4]);
    }

    const fn valid_keylen(key_len: usize) -> bool {
        matches!(key_len, KEYSIZE_128 | KEYSIZE_192 | KEYSIZE_256)
    }

    /// Expand a key into round keys for encryption and decryption.
    ///
    /// # Safety
    /// `ctx` is valid for writes and `in_key` has `key_len` bytes.
    #[no_mangle]
    pub unsafe extern "C" fn aes_expandkey(
        ctx: *mut AesCtx,
        in_key: *const u8,
        key_len: c_uint,
    ) -> c_int {
        if !valid_keylen(key_len as usize) {
            return -EINVAL;
        }
        // SAFETY: Guaranteed by the caller.
        unsafe {
            (*ctx).key_length = key_len;
            lupos_aes_expandkey_generic(
                (&raw mut (*ctx).key_enc).cast(),
                (&raw mut (*ctx).key_dec).cast(),
                in_key,
                key_len as c_int,
            );
        }
        0
    }

    /// Read a block and add the first round key.
    ///
    /// # Safety
    /// `input` has 16 bytes and `rk` four words.
    #[inline(always)]
    unsafe fn first_round(rk: *const u32, input: *const u8) -> [u32; 4] {
        // SAFETY: Guaranteed by the caller.
        core::array::from_fn(|i| unsafe {
            u32::from_le(input.cast::<u32>().add(i).read_unaligned()) ^ *rk.add(i)
        })
    }

    /// Write the last state as a block.
    ///
    /// # Safety
    /// `out` has 16 bytes.
    #[inline(always)]
    unsafe fn store(out: *mut u8, w: [u32; 4]) {
        for (i, word) in w.into_iter().enumerate() {
            // SAFETY: Guaranteed by the caller.
            unsafe { out.cast::<u32>().add(i).write_unaligned(word.to_le()) };
        }
    }

    /// Byte `n` of a word, as a table index.
    #[inline(always)]
    const fn byte(w: u32, n: u32) -> usize {
        (w >> (8 * n)) as u8 as usize
    }

    #[inline(always)]
    fn enc_quarterround(w: &[u32; 4], i: usize, rk: u32) -> u32 {
        let t = &aes_enc_tab.0;

        rk ^ t[byte(w[i], 0)]
            ^ t[byte(w[(i + 1) % 4], 1)].rotate_left(8)
            ^ t[byte(w[(i + 2) % 4], 2)].rotate_left(16)
            ^ t[byte(w[(i + 3) % 4], 3)].rotate_left(24)
    }

    #[inline(always)]
    fn enclast_quarterround(w: &[u32; 4], i: usize, rk: u32) -> u32 {
        let t = &aes_enc_tab.0;

        rk ^ ((t[byte(w[i], 0)] & 0x0000ff00) >> 8)
            ^ (t[byte(w[(i + 1) % 4], 1)] & 0x0000ff00)
            ^ ((t[byte(w[(i + 2) % 4], 2)] & 0x0000ff00) << 8)
            ^ ((t[byte(w[(i + 3) % 4], 3)] & 0x0000ff00) << 16)
    }

    #[inline(always)]
    fn dec_quarterround(w: &[u32; 4], i: usize, rk: u32) -> u32 {
        let t = &aes_dec_tab.0;

        rk ^ t[byte(w[i], 0)]
            ^ t[byte(w[(i + 3) % 4], 1)].rotate_left(8)
            ^ t[byte(w[(i + 2) % 4], 2)].rotate_left(16)
            ^ t[byte(w[(i + 1) % 4], 3)].rotate_left(24)
    }

    #[inline(always)]
    fn declast_quarterround(w: &[u32; 4], i: usize, rk: u32) -> u32 {
        let t = &crypto_aes_inv_sbox.0;

        rk ^ t[byte(w[i], 0)] as u32
            ^ ((t[byte(w[(i + 3) % 4], 1)] as u32) << 8)
            ^ ((t[byte(w[(i + 2) % 4], 2)] as u32) << 16)
            ^ ((t[byte(w[(i + 1) % 4], 3)] as u32) << 24)
    }

    /// Encrypt one block without special instructions.
    ///
    /// # Safety
    /// `rndkeys` has the keys for `nrounds` rounds. `out` and `input` have 16
    /// bytes each and may be the same.
    #[no_mangle]
    pub unsafe extern "C" fn lupos_aes_encrypt_generic(
        rndkeys: *const u32,
        nrounds: c_int,
        out: *mut u8,
        input: *const u8,
    ) {
        let mut rk = rndkeys;
        // SAFETY: Guaranteed by the caller.
        let mut w = unsafe { first_round(rk, input) };

        // Prefetch the table before doing data and key-dependent loads from it.
        //
        // This is intended only as a basic constant-time hardening measure that
        // avoids interfering with performance too much.  Its effectiveness is
        // not guaranteed.  For proper constant-time AES, a CPU that supports
        // AES instructions should be used instead.
        aes_enc_tab.prefetch();

        for _ in 1..nrounds {
            // SAFETY: Guaranteed by the caller.
            unsafe {
                rk = rk.add(4);
                w = [
                    enc_quarterround(&w, 0, *rk),
                    enc_quarterround(&w, 1, *rk.add(1)),
                    enc_quarterround(&w, 2, *rk.add(2)),
                    enc_quarterround(&w, 3, *rk.add(3)),
                ];
            }
        }

        // SAFETY: Guaranteed by the caller.
        unsafe {
            rk = rk.add(4);
            let last = core::array::from_fn(|i| enclast_quarterround(&w, i, *rk.add(i)));
            store(out, last);
        }
    }

    /// Decrypt one block without special instructions.
    ///
    /// # Safety
    /// `inv_rndkeys` has the keys for `nrounds` rounds. `out` and `input` have 16
    /// bytes each and may be the same.
    #[no_mangle]
    pub unsafe extern "C" fn lupos_aes_decrypt_generic(
        inv_rndkeys: *const u32,
        nrounds: c_int,
        out: *mut u8,
        input: *const u8,
    ) {
        let mut rk = inv_rndkeys;
        // SAFETY: Guaranteed by the caller.
        let mut w = unsafe { first_round(rk, input) };

        aes_dec_tab.prefetch();

        for _ in 1..nrounds {
            // SAFETY: Guaranteed by the caller.
            unsafe {
                rk = rk.add(4);
                w = [
                    dec_quarterround(&w, 0, *rk),
                    dec_quarterround(&w, 1, *rk.add(1)),
                    dec_quarterround(&w, 2, *rk.add(2)),
                    dec_quarterround(&w, 3, *rk.add(3)),
                ];
            }
        }

        crypto_aes_inv_sbox.prefetch();
        // SAFETY: Guaranteed by the caller.
        unsafe {
            rk = rk.add(4);
            let last = core::array::from_fn(|i| declast_quarterround(&w, i, *rk.add(i)));
            store(out, last);
        }
    }

    /// # Safety
    /// `key` is valid for writes, `inv_k` too unless it is null, and `in_key` has
    /// `key_len` bytes.
    unsafe fn preparekey(
        key: *mut EncKey,
        inv_k: *mut RoundKeys,
        in_key: *const u8,
        key_len: usize,
    ) -> c_int {
        if !valid_keylen(key_len) {
            return -EINVAL;
        }
        let nrounds = 6 + key_len as u32 / 4;

        // SAFETY: Guaranteed by the caller.
        unsafe {
            (*key).len = key_len as u32;
            (*key).nrounds = nrounds;
            // The code for the processor might not really expand the key.
            lupos_aes_preparekey(
                &raw mut (*key).k,
                inv_k,
                in_key,
                key_len as c_int,
                nrounds as c_int,
            );
        }
        0
    }

    /// Prepare a key for encryption and decryption.
    ///
    /// # Safety
    /// `key` is valid for writes and `in_key` has `key_len` bytes.
    #[no_mangle]
    pub unsafe extern "C" fn aes_preparekey(
        key: *mut Key,
        in_key: *const u8,
        key_len: usize,
    ) -> c_int {
        // SAFETY: Guaranteed by the caller.
        unsafe { preparekey(key.cast(), &raw mut (*key).inv_k, in_key, key_len) }
    }

    /// Prepare a key for encryption only.
    ///
    /// # Safety
    /// `key` is valid for writes and `in_key` has `key_len` bytes.
    #[no_mangle]
    pub unsafe extern "C" fn aes_prepareenckey(
        key: *mut EncKey,
        in_key: *const u8,
        key_len: usize,
    ) -> c_int {
        // SAFETY: Guaranteed by the caller.
        unsafe { preparekey(key, core::ptr::null_mut(), in_key, key_len) }
    }

    /// Encrypt one block.
    ///
    /// # Safety
    /// `key` is a prepared key. `out` and `input` have 16 bytes each and may be
    /// the same.
    #[no_mangle]
    pub unsafe extern "C" fn aes_encrypt(key: *const EncKey, out: *mut u8, input: *const u8) {
        // SAFETY: Guaranteed by the caller.
        unsafe { lupos_aes_encrypt(key, out, input) };
    }

    /// Decrypt one block.
    ///
    /// # Safety
    /// As for [`aes_encrypt`].
    #[no_mangle]
    pub unsafe extern "C" fn aes_decrypt(key: *const Key, out: *mut u8, input: *const u8) {
        // SAFETY: Guaranteed by the caller.
        unsafe { lupos_aes_decrypt(key, out, input) };
    }
}

/// AES-CMAC, AES-XCBC-MAC and AES-CBC-MAC.
#[cfg(CONFIG_CRYPTO_LIB_AES_CBC_MACS)]
mod cbc_macs {
    use super::*;
    use crate::memzero::memzero_explicit;

    /// `struct aes_cmac_key`.
    #[repr(C)]
    pub struct CmacKey {
        aes: EncKey,
        k_final: [Block; 2],
    }

    /// `struct aes_cmac_ctx` with a [`CmacKey`], `struct aes_cbcmac_ctx` with an
    /// [`EncKey`].
    #[repr(C)]
    pub struct MacCtx<K> {
        key: *const K,
        partial_len: usize,
        h: Block,
    }

    /// # Safety
    /// As for [`cbcmac_blocks`].
    #[cfg(CONFIG_ARM64)]
    unsafe fn cbcmac_blocks_arch(
        h: *mut u8,
        key: *const EncKey,
        data: *const u8,
        nblocks: usize,
        enc_before: bool,
        enc_after: bool,
    ) -> bool {
        extern "C" {
            fn lupos_aes_cbcmac_blocks_arch(
                h: *mut u8,
                key: *const EncKey,
                data: *const u8,
                nblocks: usize,
                enc_before: bool,
                enc_after: bool,
            ) -> bool;
        }

        // SAFETY: Guaranteed by the caller.
        unsafe { lupos_aes_cbcmac_blocks_arch(h, key, data, nblocks, enc_before, enc_after) }
    }

    /// Add blocks to a CBC-MAC. This assumes nblocks >= 1.
    ///
    /// # Safety
    /// `h` has 16 bytes, `key` is a prepared key and `data` has `nblocks` blocks.
    pub(super) unsafe fn cbcmac_blocks(
        h: *mut u8,
        key: *const EncKey,
        mut data: *const u8,
        nblocks: usize,
        enc_before: bool,
        enc_after: bool,
    ) {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            #[cfg(CONFIG_ARM64)]
            if cbcmac_blocks_arch(h, key, data, nblocks, enc_before, enc_after) {
                return;
            }

            if enc_before {
                aes_encrypt(key, h, h);
            }
            for _ in 1..nblocks {
                xor_block(h, h, data);
                data = data.add(BLOCK_SIZE);
                aes_encrypt(key, h, h);
            }
            xor_block(h, h, data);
            if enc_after {
                aes_encrypt(key, h, h);
            }
        }
    }

    /// Prepare a key for AES-CMAC.
    ///
    /// # Safety
    /// `key` is valid for writes and `in_key` has `key_len` bytes.
    #[no_mangle]
    pub unsafe extern "C" fn aes_cmac_preparekey(
        key: *mut CmacKey,
        in_key: *const u8,
        key_len: usize,
    ) -> c_int {
        // SAFETY: Guaranteed by the caller.
        let err = unsafe { aes_prepareenckey(&raw mut (*key).aes, in_key, key_len) };

        if err != 0 {
            return err;
        }

        // Prepare the subkeys K1 and K2 by encrypting the all-zeroes block,
        // then multiplying by 'x' and 'x^2' (respectively) in GF(2^128).
        // Reference: NIST SP 800-38B, Section 6.1 "Subkey Generation".
        let mut l = [0; BLOCK_SIZE];
        // SAFETY: The key has just been prepared and `l` is one block.
        unsafe { aes_encrypt(&raw const (*key).aes, l.as_mut_ptr(), l.as_ptr()) };
        let mut l = u128::from_be_bytes(l);

        for i in 0..2 {
            l = (l << 1) ^ (((l as i128) >> 127) as u128 & 0x87);
            // SAFETY: Guaranteed by the caller.
            unsafe { (*key).k_final[i] = Block(l.to_be_bytes()) };
        }
        0
    }

    /// Prepare a key of 16 bytes for AES-XCBC-MAC.
    ///
    /// # Safety
    /// `key` is valid for writes and `in_key` has 16 bytes.
    #[no_mangle]
    pub unsafe extern "C" fn aes_xcbcmac_preparekey(key: *mut CmacKey, in_key: *const u8) {
        let mut new_aes_key = [0u8; BLOCK_SIZE];

        // SAFETY: Guaranteed by the caller. All blocks have 16 bytes, which is
        // also the key size.
        unsafe {
            let aes = &raw mut (*key).aes;

            aes_prepareenckey(aes, in_key, BLOCK_SIZE);
            aes_encrypt(aes, new_aes_key.as_mut_ptr(), [1; BLOCK_SIZE].as_ptr());
            for i in 0..2 {
                let k_final = (&raw mut (*key).k_final[i]).cast();

                aes_encrypt(aes, k_final, [2 + i as u8; BLOCK_SIZE].as_ptr());
            }
            aes_prepareenckey(aes, new_aes_key.as_ptr(), BLOCK_SIZE);
            memzero_explicit(&mut new_aes_key);
        }
    }

    /// Add data to an AES-CMAC or AES-XCBC-MAC.
    ///
    /// # Safety
    /// `ctx` is an initialized context and `data` has `data_len` bytes.
    #[no_mangle]
    pub unsafe extern "C" fn aes_cmac_update(
        ctx: *mut MacCtx<CmacKey>,
        mut data: *const u8,
        mut data_len: usize,
    ) {
        // SAFETY: Guaranteed by the caller.
        let (ctx, aes) = unsafe { (&mut *ctx, &raw const (*(*ctx).key).aes) };
        let h = ctx.h.0.as_mut_ptr();
        let mut enc_before = false;

        if ctx.partial_len != 0 {
            // XOR data into a pending block.
            let l = data_len.min(BLOCK_SIZE - ctx.partial_len);

            // SAFETY: `l` bytes are left in the block and in the data.
            unsafe {
                let part = h.add(ctx.partial_len);

                xor_bytes(part, part, data, l);
                data = data.add(l);
            }
            data_len -= l;
            ctx.partial_len += l;
            if data_len == 0 {
                // Either the pending block hasn't been filled yet, or
                // no more data was given so it's not yet known whether
                // the block is the final block.
                return;
            }
            // Pending block has been filled and isn't the final block.
            enc_before = true;
        }

        let nblocks = data_len / BLOCK_SIZE;
        data_len %= BLOCK_SIZE;
        // SAFETY: The data has `nblocks` blocks and then `data_len` bytes.
        unsafe {
            if nblocks == 0 {
                // 0 additional full blocks, then optionally a partial block
                if enc_before {
                    aes_encrypt(aes, h, h);
                }
                xor_bytes(h, h, data, data_len);
                ctx.partial_len = data_len;
            } else if data_len != 0 {
                // 1 or more additional full blocks, then a partial block
                cbcmac_blocks(h, aes, data, nblocks, enc_before, true);
                data = data.add(nblocks * BLOCK_SIZE);
                xor_bytes(h, h, data, data_len);
                ctx.partial_len = data_len;
            } else {
                // 1 or more additional full blocks only.  Encryption of the
                // last block is delayed until it's known whether it's the final
                // block in the message or not.
                cbcmac_blocks(h, aes, data, nblocks, enc_before, false);
                ctx.partial_len = BLOCK_SIZE;
            }
        }
    }

    /// Finish an AES-CMAC or AES-XCBC-MAC and clear the context.
    ///
    /// # Safety
    /// `ctx` is an initialized context and `out` has 16 bytes.
    #[no_mangle]
    pub unsafe extern "C" fn aes_cmac_final(ctx: *mut MacCtx<CmacKey>, out: *mut u8) {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            let key = (*ctx).key;
            let h = (&raw mut (*ctx).h).cast::<u8>();
            let partial_len = (*ctx).partial_len;
            let k_final = if partial_len == BLOCK_SIZE {
                // Final block is a full block.  Use k_final[0].
                &raw const (*key).k_final[0]
            } else {
                // Final block is a partial block.  Pad, and use k_final[1].
                *h.add(partial_len) ^= 0x80;
                &raw const (*key).k_final[1]
            };

            xor_block(h, h, k_final.cast());
            aes_encrypt(&raw const (*key).aes, out, h);
            memzero_explicit(ctx);
        }
    }

    /// Add data to an AES-CBC-MAC.
    ///
    /// # Safety
    /// `ctx` is an initialized context and `data` has `data_len` bytes.
    #[no_mangle]
    pub unsafe extern "C" fn aes_cbcmac_update(
        ctx: *mut MacCtx<EncKey>,
        data: *const u8,
        data_len: usize,
    ) {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            let h = (&raw mut (*ctx).h).cast();

            (*ctx).partial_len = cbcmac_update(h, (*ctx).partial_len, (*ctx).key, data, data_len);
        }
    }

    /// Add data to a CBC-MAC of which the last block has `partial_len` bytes.
    /// Returns the new number of bytes in the last block, 0 if it is complete.
    ///
    /// # Safety
    /// `h` has 16 bytes, `key` is a prepared key and `data` has `len` bytes.
    pub(super) unsafe fn cbcmac_update(
        h: *mut u8,
        mut partial_len: usize,
        key: *const EncKey,
        mut data: *const u8,
        mut len: usize,
    ) -> usize {
        let mut enc_before = false;

        if partial_len != 0 {
            let l = len.min(BLOCK_SIZE - partial_len);

            // SAFETY: `l` bytes are left in the block and in the data.
            unsafe {
                let part = h.add(partial_len);

                xor_bytes(part, part, data, l);
                data = data.add(l);
            }
            len -= l;
            partial_len += l;
            if partial_len < BLOCK_SIZE {
                return partial_len;
            }
            enc_before = true;
        }

        let nblocks = len / BLOCK_SIZE;
        len %= BLOCK_SIZE;
        // SAFETY: The data has `nblocks` blocks and then `len` bytes.
        unsafe {
            if nblocks == 0 {
                if enc_before {
                    aes_encrypt(key, h, h);
                }
            } else {
                cbcmac_blocks(h, key, data, nblocks, enc_before, true);
                data = data.add(nblocks * BLOCK_SIZE);
            }
            xor_bytes(h, h, data, len);
        }
        len
    }

    /// Finish an AES-CBC-MAC and clear the context.
    ///
    /// # Safety
    /// `ctx` is an initialized context and `out` has 16 bytes.
    #[no_mangle]
    pub unsafe extern "C" fn aes_cbcmac_final(ctx: *mut MacCtx<EncKey>, out: *mut u8) {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            let h = (&raw const (*ctx).h).cast();

            if (*ctx).partial_len != 0 {
                aes_encrypt((*ctx).key, out, h);
            } else {
                copy_block(out, h);
            }
            memzero_explicit(ctx);
        }
    }
}

/// AES-ECB.
#[cfg(CONFIG_CRYPTO_LIB_AES_ECB)]
mod ecb {
    use super::*;

    /// Encrypt whole blocks with AES-ECB.
    ///
    /// # Safety
    /// `dst` and `src` have `len` bytes each and may be the same. `key` is a
    /// prepared key.
    #[no_mangle]
    pub unsafe extern "C" fn aes_ecb_encrypt(
        dst: *mut u8,
        src: *const u8,
        len: usize,
        key: *const EncKey,
    ) {
        warn_on_once!(len % BLOCK_SIZE != 0);
        for i in (0..whole_blocks(len)).step_by(BLOCK_SIZE) {
            // SAFETY: Guaranteed by the caller.
            unsafe { aes_encrypt(key, dst.add(i), src.add(i)) };
        }
    }

    /// Decrypt whole blocks with AES-ECB.
    ///
    /// # Safety
    /// As for [`aes_ecb_encrypt`].
    #[no_mangle]
    pub unsafe extern "C" fn aes_ecb_decrypt(
        dst: *mut u8,
        src: *const u8,
        len: usize,
        key: *const Key,
    ) {
        warn_on_once!(len % BLOCK_SIZE != 0);
        for i in (0..whole_blocks(len)).step_by(BLOCK_SIZE) {
            // SAFETY: Guaranteed by the caller.
            unsafe { aes_decrypt(key, dst.add(i), src.add(i)) };
        }
    }
}

/// AES-CBC and AES-CBC-CTS.
#[cfg(CONFIG_CRYPTO_LIB_AES_CBC)]
mod cbc {
    use super::*;
    use crate::memzero::memzero_explicit;

    /// Encrypt whole blocks with AES-CBC. `iv` becomes the one for the next call.
    ///
    /// # Safety
    /// `dst` and `src` have `len` bytes each and may be the same, `iv` has 16
    /// bytes and `key` is a prepared key.
    #[no_mangle]
    pub unsafe extern "C" fn aes_cbc_encrypt(
        dst: *mut u8,
        src: *const u8,
        len: usize,
        iv: *mut u8,
        key: *const EncKey,
    ) {
        let mut prev = iv.cast_const();

        warn_on_once!(len % BLOCK_SIZE != 0);
        let len = whole_blocks(len);
        if len == 0 {
            return;
        }

        for i in (0..len).step_by(BLOCK_SIZE) {
            // SAFETY: Guaranteed by the caller.
            unsafe {
                let out = dst.add(i);

                xor_block(out, src.add(i), prev);
                aes_encrypt(key, out, out);
                prev = out;
            }
        }
        // SAFETY: Guaranteed by the caller.
        unsafe { copy_block(iv, prev) };
    }

    /// Decrypt whole blocks with AES-CBC. `iv` becomes the one for the next call.
    ///
    /// # Safety
    /// As for [`aes_cbc_encrypt`].
    #[no_mangle]
    pub unsafe extern "C" fn aes_cbc_decrypt(
        dst: *mut u8,
        src: *const u8,
        len: usize,
        iv: *mut u8,
        key: *const Key,
    ) {
        warn_on_once!(len % BLOCK_SIZE != 0);
        let len = whole_blocks(len);
        if len == 0 {
            return;
        }

        // Go from the last block to the first, because the decryption can be
        // in-place and each block needs the ciphertext of the one before it.
        let mut next_iv = [0u8; BLOCK_SIZE];
        let mut i = len - BLOCK_SIZE;
        // SAFETY: Guaranteed by the caller; `i` is the offset of a block.
        unsafe {
            copy_block(next_iv.as_mut_ptr(), src.add(i));
            loop {
                let out = dst.add(i);

                aes_decrypt(key, out, src.add(i));
                if i == 0 {
                    break;
                }
                i -= BLOCK_SIZE;
                xor_block(out, out, src.add(i));
            }
            xor_block(dst, dst, iv);
            copy_block(iv, next_iv.as_ptr());
        }
    }

    /// Encrypt at least one block with AES-CBC-CTS.
    ///
    /// # Safety
    /// As for [`aes_cbc_encrypt`].
    #[no_mangle]
    pub unsafe extern "C" fn aes_cbc_cts_encrypt(
        dst: *mut u8,
        src: *const u8,
        len: usize,
        iv: *mut u8,
        key: *const EncKey,
    ) {
        if warn_on_once!(len < BLOCK_SIZE) {
            return;
        }
        if len == BLOCK_SIZE {
            // SAFETY: Guaranteed by the caller.
            unsafe { aes_cbc_encrypt(dst, src, len, iv, key) };
            return;
        }

        // Offset to P[n] and C[n] (last plaintext and ciphertext block)
        let pn_offset = whole_blocks(len - 1);
        // Length of P[n] and C[n], 1 <= pn_len <= AES_BLOCK_SIZE
        let pn_len = len - pn_offset;
        let mut tmp = Block([0; BLOCK_SIZE]);
        let t = tmp.0.as_mut_ptr();

        // SAFETY: Guaranteed by the caller; there are at least two blocks and the
        // last one has `pn_len` bytes.
        unsafe {
            // CBC-encrypt all blocks except the last.
            aes_cbc_encrypt(dst, src, pn_offset, iv, key);

            // Compute C[n] and C[n - 1].
            //
            // Careful: src may equal dst (i.e., the encryption can be in-place), so
            // src[pn_offset..] can't be read after dst[pn_offset..] is written.
            let pad = dst.add(pn_offset - BLOCK_SIZE);

            copy_block(t, pad);
            xor_bytes(t, t, src.add(pn_offset), pn_len);
            dst.add(pn_offset).copy_from_nonoverlapping(pad, pn_len); // C[n]
            aes_encrypt(key, pad, t); // C[n - 1]
            memzero_explicit(&mut tmp);
        }
    }

    /// Decrypt at least one block with AES-CBC-CTS.
    ///
    /// # Safety
    /// As for [`aes_cbc_encrypt`].
    #[no_mangle]
    pub unsafe extern "C" fn aes_cbc_cts_decrypt(
        dst: *mut u8,
        src: *const u8,
        len: usize,
        iv: *mut u8,
        key: *const Key,
    ) {
        if warn_on_once!(len < BLOCK_SIZE) {
            return;
        }
        if len == BLOCK_SIZE {
            // SAFETY: Guaranteed by the caller.
            unsafe { aes_cbc_decrypt(dst, src, len, iv, key) };
            return;
        }

        // Offset to P[n] and C[n] (last plaintext and ciphertext block)
        let pn_offset = whole_blocks(len - 1);
        // Length of P[n] and C[n], 1 <= pn_len <= AES_BLOCK_SIZE
        let pn_len = len - pn_offset;
        let pad_offset = pn_offset - BLOCK_SIZE;

        // SAFETY: Guaranteed by the caller; there are at least two blocks and the
        // last one has `pn_len` bytes.
        unsafe {
            // Compute P[0]..P[n - 2].
            aes_cbc_decrypt(dst, src, pad_offset, iv, key);

            // Compute P[n] and P[n - 1].
            //
            // Careful: src may equal dst (i.e., the decryption can be in-place), so
            // src[pn_offset..] can't be read after dst[pn_offset..] is written.
            //
            // To avoid needing a temporary buffer, do a "redundant" XOR to recover
            // src[pn_offset..] from dst[pn_offset..] after the latter is written.
            let pad = dst.add(pad_offset);
            let pn = dst.add(pn_offset);

            aes_decrypt(key, pad, src.add(pad_offset));
            xor_bytes(pn, src.add(pn_offset), pad, pn_len); // P[n]
            xor_bytes(pad, pad, pn, pn_len);
            aes_decrypt(key, pad, pad);
            xor_block(pad, pad, iv); // P[n - 1]
        }
    }
}

/// AES-CTR and AES-XCTR.
#[cfg(CONFIG_CRYPTO_LIB_AES_CTR)]
mod ctr {
    use super::*;
    use crate::memzero::memzero_explicit;

    /// Add 1 to a big endian counter.
    ///
    /// # Safety
    /// `ctr` has 16 bytes.
    #[inline(always)]
    pub(super) unsafe fn inc_be128_ctr(ctr: *mut u8) {
        let ctr = ctr.cast::<[u8; BLOCK_SIZE]>();

        // SAFETY: Guaranteed by the caller.
        unsafe { *ctr = u128::from_be_bytes(*ctr).wrapping_add(1).to_be_bytes() };
    }

    /// Encrypt or decrypt with AES-CTR. `ctr` is increased for each block, also
    /// for a partial one.
    ///
    /// # Safety
    /// `dst` and `src` have `len` bytes each and may be the same, `ctr` has 16
    /// bytes and `key` is a prepared key.
    #[no_mangle]
    pub unsafe extern "C" fn aes_ctr(
        dst: *mut u8,
        src: *const u8,
        len: usize,
        ctr: *mut u8,
        key: *const EncKey,
    ) {
        let mut keystream = Block([0; BLOCK_SIZE]);
        let ks = keystream.0.as_mut_ptr();
        let full = whole_blocks(len);

        // SAFETY: Guaranteed by the caller.
        unsafe {
            // Handle the full blocks.
            for i in (0..full).step_by(BLOCK_SIZE) {
                aes_encrypt(key, ks, ctr);
                xor_block(dst.add(i), src.add(i), ks);
                inc_be128_ctr(ctr);
            }
            // Handle any partial block at the end.
            if full != len {
                aes_encrypt(key, ks, ctr);
                xor_bytes(dst.add(full), src.add(full), ks, len - full);
                // Counter is incremented even with just a partial block.
                inc_be128_ctr(ctr);
            }
            memzero_explicit(&mut keystream);
        }
    }

    /// Encrypt or decrypt with AES-XCTR. `ctr` is increased for each block, also
    /// for a partial one.
    ///
    /// # Safety
    /// `dst` and `src` have `len` bytes each and may be the same, `ctr` is valid,
    /// `iv` has 16 bytes and `key` is a prepared key.
    #[no_mangle]
    pub unsafe extern "C" fn aes_xctr(
        dst: *mut u8,
        src: *const u8,
        len: usize,
        ctr: *mut u64,
        iv: *const u8,
        key: *const EncKey,
    ) {
        // SAFETY: Guaranteed by the caller.
        let mut aes_input = unsafe { iv.cast::<[u64; 2]>().read_unaligned() };
        let iv0 = aes_input[0];
        let mut keystream = Block([0; BLOCK_SIZE]);
        let ks = keystream.0.as_mut_ptr();
        let full = whole_blocks(len);

        // SAFETY: Guaranteed by the caller.
        unsafe {
            let mut next_block = || {
                aes_input[0] = iv0 ^ (*ctr).to_le();
                *ctr = (*ctr).wrapping_add(1);
                aes_encrypt(key, ks, aes_input.as_ptr().cast());
            };

            // Handle the full blocks.
            for i in (0..full).step_by(BLOCK_SIZE) {
                next_block();
                xor_block(dst.add(i), src.add(i), ks);
            }
            // Handle any partial block at the end.
            if full != len {
                // Counter is incremented even with just a partial block.
                next_block();
                xor_bytes(dst.add(full), src.add(full), ks, len - full);
            }
            memzero_explicit(&mut keystream);
            memzero_explicit(&mut aes_input);
        }
    }
}

/// AES-XTS.
#[cfg(CONFIG_CRYPTO_LIB_AES_XTS)]
mod xts {
    use super::*;
    use crate::memzero::memzero_explicit;

    const XTS_FORBID_WEAK_KEYS: c_int = 1 << 0;

    /// `struct aes_xts_key`.
    #[repr(C)]
    pub struct XtsKey {
        main_key: Key,
        tweak_key: EncKey,
    }

    /// `__xts_verify_key()`.
    ///
    /// # Safety
    /// `key` has `key_len` bytes.
    unsafe fn verify_key(key: *const u8, key_len: usize, flags: c_int) -> c_int {
        extern "C" {
            #[cfg(CONFIG_CRYPTO_FIPS)]
            static fips_enabled: c_int;
            fn __crypto_memneq(
                a: *const core::ffi::c_void,
                b: *const core::ffi::c_void,
                size: usize,
            ) -> core::ffi::c_ulong;
        }

        #[cfg(CONFIG_CRYPTO_FIPS)]
        // SAFETY: Only written during start-up.
        let fips = unsafe { (&raw const fips_enabled).read_volatile() } != 0;
        #[cfg(not(CONFIG_CRYPTO_FIPS))]
        let fips = false;
        let half = key_len / 2;

        // key consists of keys of equal size concatenated, therefore the
        // length must be even.
        if key_len % 2 != 0 {
            return -EINVAL;
        }
        // In FIPS mode only a combined key length of either 256 or
        // 512 bits is allowed, c.f. FIPS 140-3 IG C.I.
        if fips && key_len != 32 && key_len != 64 {
            return -EINVAL;
        }
        // Ensure that the AES and tweak key are not identical when
        // in FIPS mode or the FORBID_WEAK_KEYS flag is set.
        if (fips || flags & XTS_FORBID_WEAK_KEYS != 0)
            // SAFETY: Each half of the key has `half` bytes.
            && unsafe { __crypto_memneq(key.cast(), key.add(half).cast(), half) } == 0
        {
            return -EINVAL;
        }
        0
    }

    /// Prepare a key for AES-XTS. On an error the key is cleared.
    ///
    /// # Safety
    /// `key` is valid for writes and `in_key` has `key_len` bytes.
    #[no_mangle]
    pub unsafe extern "C" fn aes_xts_preparekey(
        key: *mut XtsKey,
        in_key: *const u8,
        key_len: usize,
        flags: c_int,
    ) -> c_int {
        let half = key_len / 2;

        // SAFETY: Guaranteed by the caller.
        unsafe {
            let mut err = verify_key(in_key, key_len, flags);

            if err == 0 {
                // First half of XTS key is the main key
                err = aes_preparekey(&raw mut (*key).main_key, in_key, half);
            }
            if err == 0 {
                // Second half of XTS key is the tweak key
                err = aes_prepareenckey(&raw mut (*key).tweak_key, in_key.add(half), half);
            }
            if err != 0 {
                memzero_explicit(key);
            }
            err
        }
    }

    /// `gf128mul_x_ble()`: multiply a tweak by 'x' in GF(2^128).
    #[inline(always)]
    const fn mul_x_ble(t: Block) -> Block {
        let t = u128::from_le_bytes(t.0);

        Block(((t << 1) ^ (((t as i128) >> 127) as u128 & 0x87)).to_le_bytes())
    }

    /// Encrypt or decrypt one block with a tweak.
    ///
    /// # Safety
    /// `dst` and `src` have 16 bytes each and may be the same, `tweak` has 16
    /// bytes and `key` is a prepared key.
    #[inline(always)]
    unsafe fn crypt_block<const ENC: bool>(
        dst: *mut u8,
        src: *const u8,
        tweak: *const u8,
        key: *const Key,
    ) {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            xor_block(dst, src, tweak);
            if ENC {
                aes_encrypt(key.cast(), dst, dst);
            } else {
                aes_decrypt(key, dst, dst);
            }
            xor_block(dst, dst, tweak);
        }
    }

    /// Encrypt or decrypt whole blocks. `tweak` becomes the one for the next
    /// block. If `cont` is not set, it is the IV and still has to be encrypted.
    ///
    /// # Safety
    /// `dst` and `src` have `len` bytes each and may be the same, `tweak` has 16
    /// bytes and `key` is a prepared key.
    unsafe fn crypt_nocts<const ENC: bool>(
        dst: *mut u8,
        src: *const u8,
        len: usize,
        tweak: *mut u8,
        key: *const XtsKey,
        cont: bool,
    ) {
        let mut t = Block([0; BLOCK_SIZE]);

        // SAFETY: Guaranteed by the caller.
        unsafe {
            if cont {
                copy_block(t.0.as_mut_ptr(), tweak);
            } else {
                aes_encrypt(&raw const (*key).tweak_key, t.0.as_mut_ptr(), tweak);
            }
            for i in (0..len).step_by(BLOCK_SIZE) {
                let main_key = &raw const (*key).main_key;

                crypt_block::<ENC>(dst.add(i), src.add(i), t.0.as_ptr(), main_key);
                t = mul_x_ble(t);
            }
            copy_block(tweak, t.0.as_ptr());
            memzero_explicit(&mut t);
        }
    }

    /// Swap the partial block after a full block with the first bytes of the full
    /// block. A temporary buffer is needed, because `src` can be the same as
    /// `dst`.
    ///
    /// # Safety
    /// `dst` has 16 + `partial_len` bytes, `src` has `partial_len` bytes and `tmp`
    /// has 16 bytes. `partial_len` is less than 16.
    unsafe fn steal(dst: *mut u8, src: *const u8, partial_len: usize, tmp: *mut u8) {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            tmp.copy_from_nonoverlapping(src, partial_len);
            dst.add(BLOCK_SIZE)
                .copy_from_nonoverlapping(dst, partial_len);
            dst.copy_from_nonoverlapping(tmp, partial_len);
        }
    }

    /// # Safety
    /// As for [`aes_xts_encrypt`], with a partial block at the end.
    #[inline(never)]
    unsafe fn encrypt_cts(
        mut dst: *mut u8,
        mut src: *const u8,
        len: usize,
        tweak: *mut u8,
        key: *const XtsKey,
        cont: bool,
    ) {
        let partial_len = len % BLOCK_SIZE; // Length of partial block
        let nocts_len = whole_blocks(len);
        let mut tmp = Block([0; BLOCK_SIZE]);

        // SAFETY: Guaranteed by the caller.
        unsafe {
            // Encrypt all full blocks.
            crypt_nocts::<true>(dst, src, nocts_len, tweak, key, cont);
            dst = dst.add(nocts_len - BLOCK_SIZE);
            src = src.add(nocts_len);

            steal(dst, src, partial_len, tmp.0.as_mut_ptr());

            // Encrypt the last full block again.
            crypt_block::<true>(dst, dst, tweak, &raw const (*key).main_key);
            memzero_explicit(&mut tmp);
        }
    }

    /// # Safety
    /// As for [`aes_xts_decrypt`], with a partial block at the end.
    #[inline(never)]
    unsafe fn decrypt_cts(
        mut dst: *mut u8,
        mut src: *const u8,
        len: usize,
        tweak: *mut u8,
        key: *const XtsKey,
        cont: bool,
    ) {
        let partial_len = len % BLOCK_SIZE; // Length of partial block
        let nocts_len = whole_blocks(len) - BLOCK_SIZE;
        let mut tmp = Block([0; BLOCK_SIZE]);

        // SAFETY: Guaranteed by the caller.
        unsafe {
            let main_key = &raw const (*key).main_key;

            // Decrypt all blocks except the last full block and the partial block.
            // The last full block has to be handled specially because decryption
            // ciphertext stealing uses the last two tweaks in reverse order.
            // `nocts_len` can be 0 here; then this only prepares the tweak.
            crypt_nocts::<false>(dst, src, nocts_len, tweak, key, cont);
            dst = dst.add(nocts_len);
            src = src.add(nocts_len);

            // Copy the tweak, advance it again, then decrypt last full block.
            copy_block(tmp.0.as_mut_ptr(), tweak);
            tmp = mul_x_ble(tmp);
            crypt_block::<false>(dst, src, tmp.0.as_ptr(), main_key);

            steal(dst, src.add(BLOCK_SIZE), partial_len, tmp.0.as_mut_ptr());

            // Decrypt the last full block again.
            crypt_block::<false>(dst, dst, tweak, main_key);
            memzero_explicit(&mut tmp);
        }
    }

    /// Encrypt at least one block with AES-XTS.
    ///
    /// # Safety
    /// `dst` and `src` have `len` bytes each and may be the same, `tweak` has 16
    /// bytes and `key` is a prepared key.
    #[no_mangle]
    pub unsafe extern "C" fn aes_xts_encrypt(
        dst: *mut u8,
        src: *const u8,
        len: usize,
        tweak: *mut u8,
        key: *const XtsKey,
        cont: bool,
    ) {
        if warn_on_once!(len < BLOCK_SIZE) {
            return;
        }

        // SAFETY: Guaranteed by the caller.
        unsafe {
            if len % BLOCK_SIZE != 0 {
                encrypt_cts(dst, src, len, tweak, key, cont);
            } else {
                crypt_nocts::<true>(dst, src, len, tweak, key, cont);
            }
        }
    }

    /// Decrypt at least one block with AES-XTS.
    ///
    /// # Safety
    /// As for [`aes_xts_encrypt`].
    #[no_mangle]
    pub unsafe extern "C" fn aes_xts_decrypt(
        dst: *mut u8,
        src: *const u8,
        len: usize,
        tweak: *mut u8,
        key: *const XtsKey,
        cont: bool,
    ) {
        if warn_on_once!(len < BLOCK_SIZE) {
            return;
        }

        // SAFETY: Guaranteed by the caller.
        unsafe {
            if len % BLOCK_SIZE != 0 {
                decrypt_cts(dst, src, len, tweak, key, cont);
            } else {
                crypt_nocts::<false>(dst, src, len, tweak, key, cont);
            }
        }
    }
}

/// AES-GCM.
#[cfg(CONFIG_CRYPTO_LIB_AES_GCM)]
mod gcm {
    use super::*;
    use crate::memzero::memzero_explicit;
    use core::mem::MaybeUninit;

    /// Maximum AES-GCM associated data length in bytes
    const MAX_AD_LEN: u64 = (1 << 61) - 1;
    /// Maximum AES-GCM en/decrypted data length in bytes
    const MAX_DATA_LEN: u64 = (1 << 36) - 32;

    /// `struct ghash_key`: the hash key in POLYVAL format.
    #[repr(C)]
    pub struct GhashKey {
        h: [u64; 2],
    }

    /// `struct ghash_ctx`.
    #[repr(C)]
    struct GhashCtx {
        key: *const GhashKey,
        acc: [u64; 2],
        partial: usize,
    }

    /// `struct aes_gcm_key`.
    #[repr(C)]
    pub struct GcmKey {
        aes: EncKey,
        ghash: GhashKey,
        authtag_len: usize,
    }

    /// `struct aes_gcm_ctx`.
    #[repr(C)]
    pub struct GcmCtx {
        key: *const GcmKey,
        ghash: GhashCtx,
        ctr: Block,
        keystream: Block,
        j0_enc: Block,
        ad_len: u64,
        data_len: u64,
    }

    extern "C" {
        fn ghash_preparekey(key: *mut GhashKey, raw_key: *const u8);
        fn ghash_update(ctx: *mut GhashCtx, data: *const u8, len: usize);
        fn ghash_final(ctx: *mut GhashCtx, out: *mut u8);
    }

    /// Prepare a key for AES-GCM.
    ///
    /// # Safety
    /// `key` is valid for writes and `in_key` has `key_len` bytes.
    #[no_mangle]
    pub unsafe extern "C" fn aes_gcm_preparekey(
        key: *mut GcmKey,
        in_key: *const u8,
        key_len: usize,
        authtag_len: usize,
    ) -> c_int {
        let mut h = [0u8; BLOCK_SIZE];

        if !matches!(authtag_len, 4 | 8 | 12..=16) {
            return -EINVAL;
        }

        // SAFETY: Guaranteed by the caller.
        unsafe {
            let aes = &raw mut (*key).aes;
            let err = aes_prepareenckey(aes, in_key, key_len);

            if err != 0 {
                return err;
            }
            aes_encrypt(aes, h.as_mut_ptr(), h.as_ptr());
            ghash_preparekey(&raw mut (*key).ghash, h.as_ptr());
            (*key).authtag_len = authtag_len;
            memzero_explicit(&mut h);
        }
        0
    }

    /// Start to encrypt or decrypt a message with AES-GCM.
    ///
    /// # Safety
    /// `ctx` is valid for writes, `nonce` has 12 bytes and `key` is a prepared key
    /// that lives as long as the context.
    #[no_mangle]
    pub unsafe extern "C" fn aes_gcm_init(ctx: *mut GcmCtx, nonce: *const u8, key: *const GcmKey) {
        let mut ctr = [0; BLOCK_SIZE];

        ctr[15] = 1;
        // SAFETY: Guaranteed by the caller.
        unsafe {
            ctr.as_mut_ptr().copy_from_nonoverlapping(nonce, 12);
            aes_encrypt(
                &raw const (*key).aes,
                (&raw mut (*ctx).j0_enc).cast(),
                ctr.as_ptr(),
            );
            ctr[15] = 2;
            (*ctx).key = key;
            (*ctx).ghash = GhashCtx {
                key: &raw const (*key).ghash,
                acc: [0; 2],
                partial: 0,
            };
            (*ctx).ctr = Block(ctr);
            (*ctx).keystream = Block([0; BLOCK_SIZE]);
            (*ctx).ad_len = 0;
            (*ctx).data_len = 0;
        }
    }

    /// Add associated data. All of it comes before the message.
    ///
    /// # Safety
    /// `ctx` is an initialized context and `ad` has `len` bytes.
    #[no_mangle]
    pub unsafe extern "C" fn aes_gcm_auth_update(ctx: *mut GcmCtx, ad: *const u8, len: usize) {
        // SAFETY: Guaranteed by the caller.
        let ctx = unsafe { &mut *ctx };

        warn_on_once!(ctx.data_len != 0);
        if len != 0 {
            // SAFETY: Guaranteed by the caller.
            unsafe { ghash_update(&mut ctx.ghash, ad, len) };
            ctx.ad_len = ctx.ad_len.wrapping_add(len as u64);
        }
    }

    /// Fill the last block of the hash with zeroes.
    #[inline(always)]
    fn ghash_pad(ghash: &mut GhashCtx, len: u64) {
        let pad = len.wrapping_neg() as usize % BLOCK_SIZE;

        if pad != 0 {
            // SAFETY: The data has a block and `pad` is less than that.
            unsafe { ghash_update(ghash, [0; BLOCK_SIZE].as_ptr(), pad) };
        }
    }

    /// Encrypt or decrypt a part of the message. The hash is always over the
    /// ciphertext.
    ///
    /// # Safety
    /// `dst` and `src` have `len` bytes each and may be the same.
    #[inline(always)]
    unsafe fn crypt_update<const ENC: bool>(
        ctx: &mut GcmCtx,
        mut dst: *mut u8,
        mut src: *const u8,
        mut len: usize,
    ) {
        if len == 0 {
            return;
        }

        // SAFETY: The key is valid for as long as the context.
        let aes = unsafe { &raw const (*ctx.key).aes };
        let partial_len = ctx.data_len as usize % BLOCK_SIZE;
        if ctx.data_len == 0 {
            ghash_pad(&mut ctx.ghash, ctx.ad_len);
        }
        ctx.data_len = ctx.data_len.wrapping_add(len as u64);

        // SAFETY: Guaranteed by the caller. No more than `len` bytes are used in
        // total, and no more than one block of the keystream.
        unsafe {
            if partial_len != 0 {
                // The previous call ended on a non-block-aligned data_len, so
                // continue using a previously-generated keystream block.
                let n = len.min(BLOCK_SIZE - partial_len);
                let ks = ctx.keystream.0.as_ptr().add(partial_len);

                if ENC {
                    xor_bytes(dst, src, ks, n);
                    ghash_update(&mut ctx.ghash, dst, n);
                } else {
                    ghash_update(&mut ctx.ghash, src, n);
                    xor_bytes(dst, src, ks, n);
                }
                dst = dst.add(n);
                src = src.add(n);
                len -= n;
            }

            if len >= BLOCK_SIZE {
                let n = whole_blocks(len);
                let ctr = ctx.ctr.0.as_mut_ptr();

                if ENC {
                    aes_ctr(dst, src, n, ctr, aes);
                    ghash_update(&mut ctx.ghash, dst, n);
                } else {
                    ghash_update(&mut ctx.ghash, src, n);
                    aes_ctr(dst, src, n, ctr, aes);
                }
                dst = dst.add(n);
                src = src.add(n);
                len -= n;
            }

            if len != 0 {
                // Ending on a non-block aligned data_len.  Generate the next
                // keystream block, use the needed portion of it, and leave it
                // cached in ctx->keystream in case this isn't the final call.
                let ks = ctx.keystream.0.as_mut_ptr();
                let ctr32 = ctx.ctr.0.as_mut_ptr().add(12).cast::<u32>();

                aes_encrypt(aes, ks, ctx.ctr.0.as_ptr());
                *ctr32 = u32::from_be(*ctr32).wrapping_add(1).to_be();
                if ENC {
                    xor_bytes(dst, src, ks, len);
                    ghash_update(&mut ctx.ghash, dst, len);
                } else {
                    ghash_update(&mut ctx.ghash, src, len);
                    xor_bytes(dst, src, ks, len);
                }
            }
        }
    }

    /// Encrypt a part of the message.
    ///
    /// # Safety
    /// `ctx` is an initialized context. `dst` and `src` have `len` bytes each and
    /// may be the same.
    #[no_mangle]
    pub unsafe extern "C" fn aes_gcm_encrypt_update(
        ctx: *mut GcmCtx,
        dst: *mut u8,
        src: *const u8,
        len: usize,
    ) {
        // SAFETY: Guaranteed by the caller.
        unsafe { crypt_update::<true>(&mut *ctx, dst, src, len) };
    }

    /// Decrypt a part of the message.
    ///
    /// # Safety
    /// As for [`aes_gcm_encrypt_update`].
    #[no_mangle]
    pub unsafe extern "C" fn aes_gcm_decrypt_update(
        ctx: *mut GcmCtx,
        dst: *mut u8,
        src: *const u8,
        len: usize,
    ) {
        // SAFETY: Guaranteed by the caller.
        unsafe { crypt_update::<false>(&mut *ctx, dst, src, len) };
    }

    /// Finish the hash. The full tag is then in `ctx.ctr`.
    fn finish(ctx: &mut GcmCtx) {
        ghash_pad(
            &mut ctx.ghash,
            if ctx.data_len == 0 {
                ctx.ad_len
            } else {
                ctx.data_len
            },
        );

        let tail = [
            ctx.ad_len.wrapping_mul(8).to_be(),
            ctx.data_len.wrapping_mul(8).to_be(),
        ];
        let tag = ctx.ctr.0.as_mut_ptr();
        // SAFETY: `tail` and `tag` have 16 bytes each.
        unsafe {
            ghash_update(&mut ctx.ghash, tail.as_ptr().cast(), BLOCK_SIZE);
            ghash_final(&mut ctx.ghash, tag);
            xor_block(tag, tag, ctx.j0_enc.0.as_ptr());
        }
    }

    /// Finish encryption: write the tag and clear the context.
    ///
    /// # Safety
    /// `ctx` is an initialized context and `authtag` has room for the tag.
    #[no_mangle]
    pub unsafe extern "C" fn aes_gcm_encrypt_final(ctx: *mut GcmCtx, authtag: *mut u8) {
        // SAFETY: Guaranteed by the caller. A tag has no more than 16 bytes.
        unsafe {
            warn_on_once!((*ctx).ad_len > MAX_AD_LEN);
            warn_on_once!((*ctx).data_len > MAX_DATA_LEN);

            finish(&mut *ctx);
            let tag = (&raw const (*ctx).ctr).cast::<u8>();
            authtag.copy_from_nonoverlapping(tag, (*(*ctx).key).authtag_len);
            memzero_explicit(ctx);
        }
    }

    /// Finish decryption: check the tag and clear the context.
    ///
    /// # Safety
    /// `ctx` is an initialized context and `authtag` has the tag.
    #[no_mangle]
    pub unsafe extern "C" fn aes_gcm_decrypt_final(ctx: *mut GcmCtx, authtag: *const u8) -> c_int {
        // SAFETY: Guaranteed by the caller. A tag has no more than 16 bytes.
        unsafe {
            let err = if warn_on_once!((*ctx).ad_len > MAX_AD_LEN)
                || warn_on_once!((*ctx).data_len > MAX_DATA_LEN)
            {
                -EBADMSG
            } else {
                finish(&mut *ctx);
                let tag = (&raw const (*ctx).ctr).cast();
                check_tag(tag, authtag, (*(*ctx).key).authtag_len)
            };

            memzero_explicit(ctx);
            err
        }
    }

    /// Encrypt a message with AES-GCM.
    ///
    /// # Safety
    /// `dst` and `src` have `data_len` bytes each and may be the same, `authtag`
    /// has room for the tag, `ad` has `ad_len` bytes, `nonce` has 12 bytes and
    /// `key` is a prepared key.
    #[no_mangle]
    pub unsafe extern "C" fn aes_gcm_encrypt(
        dst: *mut u8,
        src: *const u8,
        data_len: usize,
        authtag: *mut u8,
        ad: *const u8,
        ad_len: usize,
        nonce: *const u8,
        key: *const GcmKey,
    ) {
        let mut ctx = MaybeUninit::uninit();
        let ctx = ctx.as_mut_ptr();

        // SAFETY: Guaranteed by the caller.
        unsafe {
            aes_gcm_init(ctx, nonce, key);
            aes_gcm_auth_update(ctx, ad, ad_len);
            aes_gcm_encrypt_update(ctx, dst, src, data_len);
            aes_gcm_encrypt_final(ctx, authtag);
        }
    }

    /// Decrypt a message with AES-GCM and check it.
    ///
    /// # Safety
    /// As for [`aes_gcm_encrypt`].
    #[no_mangle]
    pub unsafe extern "C" fn aes_gcm_decrypt(
        dst: *mut u8,
        src: *const u8,
        data_len: usize,
        authtag: *const u8,
        ad: *const u8,
        ad_len: usize,
        nonce: *const u8,
        key: *const GcmKey,
    ) -> c_int {
        let mut ctx = MaybeUninit::uninit();
        let ctx = ctx.as_mut_ptr();

        // SAFETY: Guaranteed by the caller.
        unsafe {
            aes_gcm_init(ctx, nonce, key);
            aes_gcm_auth_update(ctx, ad, ad_len);
            aes_gcm_decrypt_update(ctx, dst, src, data_len);
            let err = aes_gcm_decrypt_final(ctx, authtag);
            if err != 0 && data_len != 0 {
                // Clear the inauthentic decrypted data so that callers won't
                // receive it even if they fail to correctly handle errors.
                dst.write_bytes(0, data_len);
            }
            err
        }
    }
}

/// AES-CCM.
#[cfg(CONFIG_CRYPTO_LIB_AES_CCM)]
mod ccm {
    use super::*;
    use crate::memzero::memzero_explicit;
    use core::mem::MaybeUninit;

    const EOVERFLOW: c_int = 75;

    /// `struct aes_ccm_key`.
    #[repr(C)]
    pub struct CcmKey {
        aes: EncKey,
        authtag_len: usize,
    }

    /// `struct aes_ccm_ctx`.
    #[repr(C)]
    pub struct CcmCtx {
        key: *const CcmKey,
        mac: Block,
        ctr: Block,
        keystream: Block,
        s0: Block,
        ad_remaining: u64,
        data_remaining: u64,
        partial_len: u32,
        ad_padded: bool,
    }

    /// Prepare a key for AES-CCM.
    ///
    /// # Safety
    /// `key` is valid for writes and `in_key` has `key_len` bytes.
    #[no_mangle]
    pub unsafe extern "C" fn aes_ccm_preparekey(
        key: *mut CcmKey,
        in_key: *const u8,
        key_len: usize,
        authtag_len: usize,
    ) -> c_int {
        if !(4..=16).contains(&authtag_len) || authtag_len % 2 != 0 {
            return -EINVAL;
        }

        // SAFETY: Guaranteed by the caller.
        unsafe {
            let err = aes_prepareenckey(&raw mut (*key).aes, in_key, key_len);

            if err == 0 {
                (*key).authtag_len = authtag_len;
            }
            err
        }
    }

    /// Start to encrypt or decrypt a message with AES-CCM.
    ///
    /// # Safety
    /// `ctx` is valid for writes, `nonce` has `nonce_len` bytes and `key` is a
    /// prepared key that lives as long as the context.
    #[no_mangle]
    pub unsafe extern "C" fn aes_ccm_init(
        ctx: *mut CcmCtx,
        data_len: u64,
        ad_len: u64,
        nonce: *const u8,
        nonce_len: usize,
        key: *const CcmKey,
    ) -> c_int {
        if !(7..=13).contains(&nonce_len) {
            return -EINVAL;
        }
        // This is the value L defined in the CCM specification.  It determines
        // the maximum allowed message length, and it is itself determined by
        // the nonce length.  They are inversely related, i.e. the longer the
        // nonce the smaller the maximum message length is.
        //
        // Thus 2 <= l <= 8.
        let l = 15 - nonce_len;

        // Check whether data_len can be represented in 'l' bytes.
        if data_len > u64::MAX >> (64 - 8 * l) {
            return -EOVERFLOW;
        }

        // Initialize the zero-th counter block to:
        //
        //	L - 1 || nonce || 0
        //
        // ... and the zero-th CBC-MAC block to:
        //
        //	Flags || nonce || data_len
        let mut ctr = [0u8; BLOCK_SIZE];
        let mut mac = [0u8; BLOCK_SIZE];
        // SAFETY: Guaranteed by the caller.
        let (aes, authtag_len) = unsafe { (&raw const (*key).aes, (*key).authtag_len) };
        // SAFETY: Guaranteed by the caller.
        let nonce = unsafe { core::slice::from_raw_parts(nonce, nonce_len) };

        ctr[0] = l as u8 - 1;
        ctr[1..1 + nonce_len].copy_from_slice(nonce);
        mac[8..].copy_from_slice(&data_len.to_be_bytes());
        mac[0] = if ad_len != 0 { 0x40 } else { 0 }
            | ((authtag_len.wrapping_sub(2) / 2) << 3) as u8
            | (l as u8 - 1);
        mac[1..1 + nonce_len].copy_from_slice(nonce); // Overlapping store

        // Generate S_0 by encrypting the counter (this is used to encrypt the
        // auth tag later), and encrypt the zero-th CBC-MAC block.
        // SAFETY: Guaranteed by the caller.
        unsafe {
            aes_encrypt(aes, (&raw mut (*ctx).s0).cast(), ctr.as_ptr());
            aes_encrypt(aes, mac.as_mut_ptr(), mac.as_ptr());
        }

        // Increment the counter from 0 to 1.
        ctr[15] = 1;

        // Update CBC-MAC with the associated data length, represented
        // using either 2, 6, or 10 bytes depending on the length.
        let mut partial_len = 0;
        let mut add = |bytes: &[u8]| {
            for byte in bytes {
                mac[partial_len] ^= byte;
                partial_len += 1;
            }
        };
        if ad_len == 0 {
        } else if ad_len < 0xff00 {
            add(&(ad_len as u16).to_be_bytes());
        } else if ad_len <= u32::MAX as u64 {
            add(&[0xff, 0xfe]);
            add(&(ad_len as u32).to_be_bytes());
        } else {
            add(&[0xff, 0xff]);
            add(&ad_len.to_be_bytes());
        }

        // SAFETY: Guaranteed by the caller.
        unsafe {
            (*ctx).key = key;
            (*ctx).mac = Block(mac);
            (*ctx).ctr = Block(ctr);
            (*ctx).ad_remaining = ad_len;
            (*ctx).data_remaining = data_len;
            (*ctx).partial_len = partial_len as u32;
            (*ctx).ad_padded = false;
        }
        0
    }

    /// Add associated data. All of it comes before the message.
    ///
    /// # Safety
    /// `ctx` is an initialized context and `ad` has `len` bytes.
    #[no_mangle]
    pub unsafe extern "C" fn aes_ccm_auth_update(ctx: *mut CcmCtx, ad: *const u8, len: usize) {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            let ctx = &mut *ctx;

            warn_on_once!(ctx.ad_padded);

            // We could warn on len > ad_remaining here, but underflow will be
            // caught by the != 0 check at the end anyway.  (It's a u64, so it isn't
            // going to underflow all the way back to 0.)
            ctx.ad_remaining = ctx.ad_remaining.wrapping_sub(len as u64);

            ctx.partial_len = cbcmac_update(
                ctx.mac.0.as_mut_ptr(),
                ctx.partial_len as usize,
                &raw const (*ctx.key).aes,
                ad,
                len,
            ) as u32;
        }
    }

    /// Encrypt or decrypt a part of the message. The MAC is always over the
    /// plaintext.
    ///
    /// # Safety
    /// `dst` and `src` have `len` bytes each and may be the same.
    #[inline(always)]
    unsafe fn crypt_update<const ENC: bool>(
        ctx: &mut CcmCtx,
        mut dst: *mut u8,
        mut src: *const u8,
        mut len: usize,
    ) {
        if len == 0 {
            return;
        }

        warn_on_once!(ctx.ad_remaining != 0);

        // We could warn on len > data_remaining here, but underflow will be
        // caught by the != 0 check at the end anyway.  (It's a u64, so it isn't
        // going to underflow all the way back to 0.)
        ctx.data_remaining = ctx.data_remaining.wrapping_sub(len as u64);

        // SAFETY: The key is valid for as long as the context.
        let aes = unsafe { &raw const (*ctx.key).aes };
        let mac = ctx.mac.0.as_mut_ptr();
        let ctr = ctx.ctr.0.as_mut_ptr();
        let ks = ctx.keystream.0.as_mut_ptr();
        let mut partial_len = ctx.partial_len as usize;

        // SAFETY: Guaranteed by the caller. No more than `len` bytes are used in
        // total, and no more than one block of the keystream.
        unsafe {
            if !ctx.ad_padded {
                ctx.ad_padded = true;
                if partial_len != 0 {
                    aes_encrypt(aes, mac, mac);
                }
            } else if partial_len != 0 {
                // The previous call ended on a non-block-aligned data_len, so
                // continue using a previously-generated keystream block.
                let n = len.min(BLOCK_SIZE - partial_len);
                let part = mac.add(partial_len);

                if ENC {
                    xor_bytes(part, part, src, n);
                }
                xor_bytes(dst, src, ks.add(partial_len), n);
                if !ENC {
                    xor_bytes(part, part, dst, n);
                }
                dst = dst.add(n);
                src = src.add(n);
                len -= n;
                partial_len += n;
                if partial_len < BLOCK_SIZE {
                    ctx.partial_len = partial_len as u32;
                    return;
                }
                aes_encrypt(aes, mac, mac);
            }

            if len >= BLOCK_SIZE {
                let n = whole_blocks(len);
                let nblocks = len / BLOCK_SIZE;

                if ENC {
                    cbcmac_blocks(mac, aes, src, nblocks, false, true);
                }
                aes_ctr(dst, src, n, ctr, aes);
                if !ENC {
                    cbcmac_blocks(mac, aes, dst, nblocks, false, true);
                }
                dst = dst.add(n);
                src = src.add(n);
                len -= n;
            }

            if len != 0 {
                // Ending on a non-block aligned data_len.  Generate the next
                // keystream block, use the needed portion of it, and leave it
                // cached in ctx->keystream in case this isn't the final call.
                aes_encrypt(aes, ks, ctr);
                inc_be128_ctr(ctr);
                if ENC {
                    xor_bytes(mac, mac, src, len);
                }
                xor_bytes(dst, src, ks, len);
                if !ENC {
                    xor_bytes(mac, mac, dst, len);
                }
            }
        }
        ctx.partial_len = len as u32;
    }

    /// Encrypt a part of the message.
    ///
    /// # Safety
    /// `ctx` is an initialized context. `dst` and `src` have `len` bytes each and
    /// may be the same.
    #[no_mangle]
    pub unsafe extern "C" fn aes_ccm_encrypt_update(
        ctx: *mut CcmCtx,
        dst: *mut u8,
        src: *const u8,
        len: usize,
    ) {
        // SAFETY: Guaranteed by the caller.
        unsafe { crypt_update::<true>(&mut *ctx, dst, src, len) };
    }

    /// Decrypt a part of the message.
    ///
    /// # Safety
    /// As for [`aes_ccm_encrypt_update`].
    #[no_mangle]
    pub unsafe extern "C" fn aes_ccm_decrypt_update(
        ctx: *mut CcmCtx,
        dst: *mut u8,
        src: *const u8,
        len: usize,
    ) {
        // SAFETY: Guaranteed by the caller.
        unsafe { crypt_update::<false>(&mut *ctx, dst, src, len) };
    }

    /// Finish the MAC. The full tag is then in `ctx.mac`.
    ///
    /// # Safety
    /// The key of the context is valid.
    unsafe fn finish(ctx: &mut CcmCtx) {
        let mac = ctx.mac.0.as_mut_ptr();

        // SAFETY: Guaranteed by the caller.
        unsafe {
            if ctx.partial_len != 0 {
                aes_encrypt(&raw const (*ctx.key).aes, mac, mac);
            }
            xor_block(mac, mac, ctx.s0.0.as_ptr());
        }
    }

    /// Finish encryption: write the tag and clear the context.
    ///
    /// # Safety
    /// `ctx` is an initialized context and `authtag` has room for the tag.
    #[no_mangle]
    pub unsafe extern "C" fn aes_ccm_encrypt_final(ctx: *mut CcmCtx, authtag: *mut u8) {
        // SAFETY: Guaranteed by the caller. A tag has no more than 16 bytes.
        unsafe {
            warn_on_once!((*ctx).ad_remaining != 0);
            warn_on_once!((*ctx).data_remaining != 0);

            finish(&mut *ctx);
            let tag = (&raw const (*ctx).mac).cast::<u8>();
            authtag.copy_from_nonoverlapping(tag, (*(*ctx).key).authtag_len);
            memzero_explicit(ctx);
        }
    }

    /// Finish decryption: check the tag and clear the context.
    ///
    /// # Safety
    /// `ctx` is an initialized context and `authtag` has the tag.
    #[no_mangle]
    pub unsafe extern "C" fn aes_ccm_decrypt_final(ctx: *mut CcmCtx, authtag: *const u8) -> c_int {
        // SAFETY: Guaranteed by the caller. A tag has no more than 16 bytes.
        unsafe {
            let err = if warn_on_once!((*ctx).ad_remaining != 0)
                || warn_on_once!((*ctx).data_remaining != 0)
            {
                -EBADMSG
            } else {
                finish(&mut *ctx);
                let tag = (&raw const (*ctx).mac).cast();
                check_tag(tag, authtag, (*(*ctx).key).authtag_len)
            };

            memzero_explicit(ctx);
            err
        }
    }

    /// Encrypt a message with AES-CCM.
    ///
    /// # Safety
    /// `dst` and `src` have `data_len` bytes each and may be the same, `authtag`
    /// has room for the tag, `ad` has `ad_len` bytes, `nonce` has `nonce_len`
    /// bytes and `key` is a prepared key.
    #[no_mangle]
    pub unsafe extern "C" fn aes_ccm_encrypt(
        dst: *mut u8,
        src: *const u8,
        data_len: usize,
        authtag: *mut u8,
        ad: *const u8,
        ad_len: usize,
        nonce: *const u8,
        nonce_len: usize,
        key: *const CcmKey,
    ) -> c_int {
        let mut ctx = MaybeUninit::uninit();
        let ctx = ctx.as_mut_ptr();

        // SAFETY: Guaranteed by the caller.
        unsafe {
            let err = aes_ccm_init(ctx, data_len as u64, ad_len as u64, nonce, nonce_len, key);
            if err != 0 {
                return err;
            }
            aes_ccm_auth_update(ctx, ad, ad_len);
            aes_ccm_encrypt_update(ctx, dst, src, data_len);
            aes_ccm_encrypt_final(ctx, authtag);
        }
        0
    }

    /// Decrypt a message with AES-CCM and check it.
    ///
    /// # Safety
    /// As for [`aes_ccm_encrypt`].
    #[no_mangle]
    pub unsafe extern "C" fn aes_ccm_decrypt(
        dst: *mut u8,
        src: *const u8,
        data_len: usize,
        authtag: *const u8,
        ad: *const u8,
        ad_len: usize,
        nonce: *const u8,
        nonce_len: usize,
        key: *const CcmKey,
    ) -> c_int {
        let mut ctx = MaybeUninit::uninit();
        let ctx = ctx.as_mut_ptr();

        // SAFETY: Guaranteed by the caller.
        unsafe {
            let err = aes_ccm_init(ctx, data_len as u64, ad_len as u64, nonce, nonce_len, key);
            if err != 0 {
                return err;
            }
            aes_ccm_auth_update(ctx, ad, ad_len);
            aes_ccm_decrypt_update(ctx, dst, src, data_len);
            let err = aes_ccm_decrypt_final(ctx, authtag);
            if err != 0 && data_len != 0 {
                // Clear the inauthentic decrypted data so that callers won't
                // receive it even if they fail to correctly handle errors.
                dst.write_bytes(0, data_len);
            }
            err
        }
    }
}

/// The FIPS cryptographic algorithm self-tests. The test vectors are those of
/// fips-aes.h.
#[cfg(CONFIG_CRYPTO_FIPS)]
mod fips {
    use super::*;
    use crate::memzero::memzero_explicit;
    use core::ffi::{c_char, CStr};
    use core::mem::MaybeUninit;

    #[link_section = ".init.rodata"]
    static TEST_DATA: [u8; 16] = [
        0x66, 0x69, 0x70, 0x73, 0x20, 0x74, 0x65, 0x73, 0x74, 0x20, 0x64, 0x61, 0x74, 0x61, 0x00,
        0x00,
    ];
    #[cfg(any(CONFIG_CRYPTO_LIB_AES_GCM, CONFIG_CRYPTO_LIB_AES_CCM))]
    #[link_section = ".init.rodata"]
    static TEST_AD: [u8; 16] = [
        0x66, 0x69, 0x70, 0x73, 0x20, 0x74, 0x65, 0x73, 0x74, 0x20, 0x61, 0x64, 0x00, 0x00, 0x00,
        0x00,
    ];
    #[link_section = ".init.rodata"]
    static TEST_IV: [u8; 16] = [
        0x66, 0x69, 0x70, 0x73, 0x20, 0x74, 0x65, 0x73, 0x74, 0x20, 0x69, 0x76, 0x00, 0x00, 0x00,
        0x00,
    ];
    #[link_section = ".init.rodata"]
    static TEST_KEY: [u8; 16] = [
        0x66, 0x69, 0x70, 0x73, 0x20, 0x74, 0x65, 0x73, 0x74, 0x20, 0x6b, 0x65, 0x79, 0x00, 0x00,
        0x00,
    ];
    #[cfg(CONFIG_CRYPTO_LIB_AES_XTS)]
    #[link_section = ".init.rodata"]
    static XTS_KEY: [u8; 32] = [
        0x6b, 0x65, 0x79, 0x31, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x6b, 0x65, 0x79, 0x32, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00,
    ];
    #[cfg(CONFIG_CRYPTO_LIB_AES_CBC_MACS)]
    #[link_section = ".init.rodata"]
    static CMAC_VALUE: [u8; 16] = [
        0xc5, 0x88, 0x28, 0x55, 0xd7, 0x2c, 0x00, 0xb6, 0x6a, 0xa7, 0xfc, 0x82, 0x90, 0x81, 0xcf,
        0x18,
    ];
    #[link_section = ".init.rodata"]
    static ECB_CTEXT: [u8; 16] = [
        0x47, 0x76, 0x48, 0xaf, 0x1b, 0xd8, 0x4c, 0xe6, 0xb5, 0xa7, 0x20, 0x8d, 0x64, 0x88, 0xbc,
        0x3f,
    ];
    #[cfg(CONFIG_CRYPTO_LIB_AES_CBC)]
    #[link_section = ".init.rodata"]
    static CBC_CTEXT: [u8; 16] = [
        0xc8, 0x7d, 0x7c, 0x25, 0xba, 0x15, 0xf7, 0xe1, 0x08, 0xa0, 0xd0, 0x7a, 0x20, 0x37, 0xaf,
        0x5e,
    ];
    #[cfg(CONFIG_CRYPTO_LIB_AES_CBC)]
    #[link_section = ".init.rodata"]
    static CBC_CTS_CTEXT: [u8; 32] = [
        0x36, 0x8e, 0x37, 0xb4, 0x78, 0xe2, 0x88, 0x59, 0xd5, 0xe8, 0x17, 0x65, 0x5c, 0xa1, 0x25,
        0xe6, 0xc8, 0x7d, 0x7c, 0x25, 0xba, 0x15, 0xf7, 0xe1, 0x08, 0xa0, 0xd0, 0x7a, 0x20, 0x37,
        0xaf, 0x5e,
    ];
    #[cfg(CONFIG_CRYPTO_LIB_AES_CTR)]
    #[link_section = ".init.rodata"]
    static CTR_CTEXT: [u8; 16] = [
        0x95, 0xf4, 0xf4, 0x7a, 0xc8, 0xa2, 0x53, 0x73, 0x53, 0x8f, 0x95, 0xfc, 0x18, 0xfe, 0x58,
        0x2f,
    ];
    #[cfg(CONFIG_CRYPTO_LIB_AES_XTS)]
    #[link_section = ".init.rodata"]
    static XTS_CTEXT: [u8; 16] = [
        0xd4, 0x51, 0x7f, 0x01, 0x14, 0x91, 0x16, 0x29, 0x26, 0xbe, 0xec, 0x9b, 0x90, 0xed, 0x59,
        0x30,
    ];
    #[cfg(CONFIG_CRYPTO_LIB_AES_GCM)]
    #[link_section = ".init.rodata"]
    static GCM_CTEXT_AND_TAG: [u8; 32] = [
        0x12, 0x0c, 0x5d, 0x03, 0x32, 0x93, 0x13, 0x44, 0x06, 0x35, 0x26, 0x9d, 0xe0, 0xea, 0xbc,
        0xe2, 0x30, 0xa9, 0xa4, 0x15, 0xc5, 0x3d, 0xb3, 0xf9, 0x30, 0x82, 0xdf, 0x9c, 0xd8, 0xc4,
        0x3f, 0x2f,
    ];
    #[cfg(CONFIG_CRYPTO_LIB_AES_CCM)]
    #[link_section = ".init.rodata"]
    static CCM_CTEXT_AND_TAG: [u8; 32] = [
        0x11, 0x8e, 0x01, 0xcb, 0xb5, 0x22, 0x6d, 0xb4, 0x66, 0x98, 0x97, 0x1d, 0x35, 0x53, 0x78,
        0xdd, 0xd1, 0xc5, 0xff, 0xb6, 0x90, 0xcf, 0xb1, 0xf2, 0x87, 0x99, 0xd6, 0x1e, 0xd5, 0xd1,
        0xed, 0x63,
    ];

    /// Stop the system unless `ok`.
    #[link_section = ".init.text"]
    fn check(ok: bool, what: &'static CStr) {
        extern "C" {
            fn panic(fmt: *const c_char, ...) -> !;
        }

        if !ok {
            // SAFETY: Both strings end with a NUL.
            unsafe { panic(c"aes: %s\n".as_ptr(), what.as_ptr()) };
        }
    }

    /// Prepare the key for the tests.
    #[link_section = ".init.text"]
    fn prepare(key: &mut MaybeUninit<Key>, what: &'static CStr) -> *mut Key {
        let key = key.as_mut_ptr();

        // SAFETY: `key` is valid for writes.
        let err = unsafe { aes_preparekey(key, TEST_KEY.as_ptr(), TEST_KEY.len()) };
        check(err == 0, what);
        key
    }

    /// Test one mode: `encrypt` and `decrypt` get the buffer and a copy of the IV.
    /// Encryption starts from the second pointer, decryption is in-place.
    #[allow(dead_code)] // Not every configuration has a mode that uses it.
    #[link_section = ".init.text"]
    fn crypt_test<const N: usize>(
        ptext: &[u8; N],
        ctext: &[u8; N],
        encrypt: impl FnOnce(*mut u8, *const u8, *mut u8),
        decrypt: impl FnOnce(*mut u8, *mut u8),
        wrong_ctext: &'static CStr,
        wrong_ptext: &'static CStr,
    ) {
        let mut data = [0u8; N];
        let mut iv = TEST_IV;

        encrypt(data.as_mut_ptr(), ptext.as_ptr(), iv.as_mut_ptr());
        check(data == *ctext, wrong_ctext);
        iv = TEST_IV;
        decrypt(data.as_mut_ptr(), iv.as_mut_ptr());
        check(data == *ptext, wrong_ptext);
    }

    #[inline(never)]
    #[link_section = ".init.text"]
    fn aes_test() {
        let mut key = MaybeUninit::uninit();
        let key = prepare(&mut key, c"FIPS self-test failed (preparekey)");

        // SAFETY: The key is prepared and all areas have a block.
        crypt_test(
            &TEST_DATA,
            &ECB_CTEXT,
            |dst, src, _| unsafe { aes_encrypt(key.cast(), dst, src) },
            |data, _| unsafe { aes_decrypt(key, data, data) },
            c"FIPS self-test failed (wrong ciphertext)",
            c"FIPS self-test failed (wrong plaintext)",
        );
        // SAFETY: `key` is valid for writes.
        unsafe { memzero_explicit(key) };
    }

    #[cfg(CONFIG_CRYPTO_LIB_AES_CBC_MACS)]
    #[inline(never)]
    #[link_section = ".init.text"]
    fn cmac_test() {
        let mut key = MaybeUninit::uninit();
        let key = key.as_mut_ptr();
        // `aes_cmac_init()`.
        let mut ctx = MaybeUninit::<MacCtx<CmacKey>>::zeroed();
        let ctx = ctx.as_mut_ptr();
        let mut mac = [0; BLOCK_SIZE];

        // SAFETY: All areas have the size that is given, and `key` is the first
        // field of the context.
        unsafe {
            let err = aes_cmac_preparekey(key, TEST_KEY.as_ptr(), TEST_KEY.len());

            check(err == 0, c"CMAC FIPS self-test failed (preparekey)");
            ctx.cast::<*const CmacKey>().write(key);
            aes_cmac_update(ctx, TEST_DATA.as_ptr(), TEST_DATA.len());
            aes_cmac_final(ctx, mac.as_mut_ptr());
            check(mac == CMAC_VALUE, c"CMAC FIPS self-test failed (wrong MAC)");
            memzero_explicit(key);
        }
    }

    #[cfg(CONFIG_CRYPTO_LIB_AES_ECB)]
    #[inline(never)]
    #[link_section = ".init.text"]
    fn ecb_test() {
        let mut key = MaybeUninit::uninit();
        let key = prepare(&mut key, c"ECB FIPS self-test failed (preparekey)");

        // SAFETY: The key is prepared and all areas have a block.
        crypt_test(
            &TEST_DATA,
            &ECB_CTEXT,
            |dst, src, _| unsafe { aes_ecb_encrypt(dst, src, BLOCK_SIZE, key.cast()) },
            |data, _| unsafe { aes_ecb_decrypt(data, data, BLOCK_SIZE, key) },
            c"ECB FIPS self-test failed (wrong ciphertext)",
            c"ECB FIPS self-test failed (wrong plaintext)",
        );
        // SAFETY: `key` is valid for writes.
        unsafe { memzero_explicit(key) };
    }

    #[cfg(CONFIG_CRYPTO_LIB_AES_CBC)]
    #[inline(never)]
    #[link_section = ".init.text"]
    fn cbc_test() {
        let mut key = MaybeUninit::uninit();
        let key = prepare(&mut key, c"CBC FIPS self-test failed (preparekey)");
        let mut ptext = [0; 2 * BLOCK_SIZE];

        // SAFETY: The key is prepared and all areas have a block.
        crypt_test(
            &TEST_DATA,
            &CBC_CTEXT,
            |dst, src, iv| unsafe { aes_cbc_encrypt(dst, src, BLOCK_SIZE, iv, key.cast()) },
            |data, iv| unsafe { aes_cbc_decrypt(data, data, BLOCK_SIZE, iv, key) },
            c"CBC FIPS self-test failed (wrong ciphertext)",
            c"CBC FIPS self-test failed (wrong plaintext)",
        );

        ptext[..BLOCK_SIZE].copy_from_slice(&TEST_DATA);
        ptext[BLOCK_SIZE..].copy_from_slice(&TEST_DATA);
        // SAFETY: The key is prepared and all areas have two blocks.
        crypt_test(
            &ptext,
            &CBC_CTS_CTEXT,
            |dst, src, iv| unsafe { aes_cbc_cts_encrypt(dst, src, 2 * BLOCK_SIZE, iv, key.cast()) },
            |data, iv| unsafe { aes_cbc_cts_decrypt(data, data, 2 * BLOCK_SIZE, iv, key) },
            c"CBC-CTS FIPS self-test failed (wrong ciphertext)",
            c"CBC-CTS FIPS self-test failed (wrong plaintext)",
        );
        // SAFETY: `key` is valid for writes.
        unsafe { memzero_explicit(key) };
    }

    #[cfg(CONFIG_CRYPTO_LIB_AES_CTR)]
    #[inline(never)]
    #[link_section = ".init.text"]
    fn ctr_test() {
        let mut key = MaybeUninit::uninit();
        let key = prepare(&mut key, c"CTR FIPS self-test failed (preparekey)");

        // SAFETY: The key is prepared and all areas have a block.
        crypt_test(
            &TEST_DATA,
            &CTR_CTEXT,
            |dst, src, iv| unsafe { aes_ctr(dst, src, BLOCK_SIZE, iv, key.cast()) },
            |data, iv| unsafe { aes_ctr(data, data, BLOCK_SIZE, iv, key.cast()) },
            c"CTR FIPS self-test failed (wrong ciphertext)",
            c"CTR FIPS self-test failed (wrong plaintext)",
        );
        // SAFETY: `key` is valid for writes.
        unsafe { memzero_explicit(key) };
    }

    #[cfg(CONFIG_CRYPTO_LIB_AES_XTS)]
    #[inline(never)]
    #[link_section = ".init.text"]
    fn xts_test() {
        let mut key = MaybeUninit::uninit();
        let key = key.as_mut_ptr();

        // SAFETY: `key` is valid for writes.
        let err = unsafe { aes_xts_preparekey(key, XTS_KEY.as_ptr(), XTS_KEY.len(), 0) };
        check(err == 0, c"XTS FIPS self-test failed (preparekey)");
        // SAFETY: The key is prepared and all areas have a block.
        crypt_test(
            &TEST_DATA,
            &XTS_CTEXT,
            |dst, src, iv| unsafe { aes_xts_encrypt(dst, src, BLOCK_SIZE, iv, key, false) },
            |data, iv| unsafe { aes_xts_decrypt(data, data, BLOCK_SIZE, iv, key, false) },
            c"XTS FIPS self-test failed (wrong ciphertext)",
            c"XTS FIPS self-test failed (wrong plaintext)",
        );
        // SAFETY: `key` is valid for writes.
        unsafe { memzero_explicit(key) };
    }

    /// Test an AEAD: `encrypt` writes the ciphertext and the tag, `decrypt` is
    /// in-place.
    #[cfg(any(CONFIG_CRYPTO_LIB_AES_GCM, CONFIG_CRYPTO_LIB_AES_CCM))]
    #[link_section = ".init.text"]
    fn aead_test(
        ctext_and_tag: &[u8; 2 * BLOCK_SIZE],
        encrypt: impl FnOnce(*mut u8, *mut u8) -> c_int,
        decrypt: impl FnOnce(*mut u8, *const u8) -> c_int,
        what: [&'static CStr; 4],
    ) {
        let mut buf = [0u8; 2 * BLOCK_SIZE];
        let (data, tag) = buf.split_at_mut(BLOCK_SIZE);

        let err = encrypt(data.as_mut_ptr(), tag.as_mut_ptr());
        check(err == 0, what[0]);
        check(buf == *ctext_and_tag, what[1]);
        let (data, tag) = buf.split_at_mut(BLOCK_SIZE);
        let err = decrypt(data.as_mut_ptr(), tag.as_ptr());
        check(err == 0, what[2]);
        check(*data == TEST_DATA, what[3]);
    }

    #[cfg(CONFIG_CRYPTO_LIB_AES_GCM)]
    #[inline(never)]
    #[link_section = ".init.text"]
    fn gcm_test() {
        let mut key = MaybeUninit::uninit();
        let key = key.as_mut_ptr();
        let (src, ad, iv) = (TEST_DATA.as_ptr(), TEST_AD.as_ptr(), TEST_IV.as_ptr());

        // SAFETY: `key` is valid for writes.
        let err = unsafe { aes_gcm_preparekey(key, TEST_KEY.as_ptr(), TEST_KEY.len(), BLOCK_SIZE) };
        check(err == 0, c"GCM FIPS self-test failed (preparekey)");
        // SAFETY: The key is prepared. All areas have a block.
        aead_test(
            &GCM_CTEXT_AND_TAG,
            |dst, tag| unsafe {
                aes_gcm_encrypt(dst, src, BLOCK_SIZE, tag, ad, TEST_AD.len(), iv, key);
                0
            },
            |data, tag| unsafe {
                aes_gcm_decrypt(data, data, BLOCK_SIZE, tag, ad, TEST_AD.len(), iv, key)
            },
            [
                c"",
                c"GCM FIPS self-test failed (wrong ciphertext and/or tag)",
                c"GCM FIPS self-test failed (decryption failed)",
                c"GCM FIPS self-test failed (wrong plaintext)",
            ],
        );
        // SAFETY: `key` is valid for writes.
        unsafe { memzero_explicit(key) };
    }

    #[cfg(CONFIG_CRYPTO_LIB_AES_CCM)]
    #[inline(never)]
    #[link_section = ".init.text"]
    fn ccm_test() {
        const NONCE_LEN: usize = 13;
        let mut key = MaybeUninit::uninit();
        let key = key.as_mut_ptr();
        let (src, ad, iv) = (TEST_DATA.as_ptr(), TEST_AD.as_ptr(), TEST_IV.as_ptr());
        let ad_len = TEST_AD.len();

        // SAFETY: `key` is valid for writes.
        let err = unsafe { aes_ccm_preparekey(key, TEST_KEY.as_ptr(), TEST_KEY.len(), BLOCK_SIZE) };
        check(err == 0, c"CCM FIPS self-test failed (preparekey)");
        // SAFETY: The key is prepared. All areas have a block.
        aead_test(
            &CCM_CTEXT_AND_TAG,
            |dst, tag| unsafe {
                aes_ccm_encrypt(dst, src, BLOCK_SIZE, tag, ad, ad_len, iv, NONCE_LEN, key)
            },
            |data, tag| unsafe {
                aes_ccm_decrypt(data, data, BLOCK_SIZE, tag, ad, ad_len, iv, NONCE_LEN, key)
            },
            [
                c"CCM FIPS self-test failed (encryption failed)",
                c"CCM FIPS self-test failed (wrong ciphertext and/or tag)",
                c"CCM FIPS self-test failed (decryption failed)",
                c"CCM FIPS self-test failed (wrong plaintext)",
            ],
        );
        // SAFETY: `key` is valid for writes.
        unsafe { memzero_explicit(key) };
    }

    /// Run all tests. The system stops if one fails.
    #[no_mangle]
    #[link_section = ".init.text"]
    pub extern "C" fn lupos_aes_fips_test() {
        aes_test();
        #[cfg(CONFIG_CRYPTO_LIB_AES_CBC_MACS)]
        cmac_test();
        #[cfg(CONFIG_CRYPTO_LIB_AES_ECB)]
        ecb_test();
        #[cfg(CONFIG_CRYPTO_LIB_AES_CBC)]
        cbc_test();
        #[cfg(CONFIG_CRYPTO_LIB_AES_CTR)]
        ctr_test();
        #[cfg(CONFIG_CRYPTO_LIB_AES_XTS)]
        xts_test();
        #[cfg(CONFIG_CRYPTO_LIB_AES_GCM)]
        gcm_test();
        #[cfg(CONFIG_CRYPTO_LIB_AES_CCM)]
        ccm_test();
    }
}
