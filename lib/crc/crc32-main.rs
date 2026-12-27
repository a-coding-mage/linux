// SPDX-License-Identifier: GPL-2.0-only
/*
 * Aug 8, 2011 Bob Pearson with help from Joakim Tjernlund and George Spelvin
 * cleaned up code to current version of sparse and added the slicing-by-8
 * algorithm to the closely similar existing slicing-by-4 algorithm.
 *
 * Oct 15, 2000 Matt Domsch <Matt_Domsch@dell.com>
 * Nicer crc32 functions/docs submitted by linux@horizon.com.  Thanks!
 * Code was from the public domain, copyright abandoned.  Code was
 * subsequently included in the kernel, thus was re-licensed under the
 * GNU GPL v2.
 *
 * Oct 12, 2000 Matt Domsch <Matt_Domsch@dell.com>
 * Same crc32 function was used in 5 other places in the kernel.
 * I made one version, and deleted the others.
 * There are various incantations of crc32().  Some use a seed of 0 or ~0.
 * Some xor at the end with ~0.  The generic crc32() function takes
 * seed as an argument, and doesn't xor at the end.  Then individual
 * users can do whatever they need.
 *   drivers/net/smc9194.c uses seed ~0, doesn't xor with ~0.
 *   fs/jffs2 uses seed 0, doesn't xor with ~0.
 *   fs/partitions/efi.c uses seed ~0, xor's with ~0.
 */

/* see: Documentation/staging/crc32.rst for a description of algorithms */

// see: Documentation/staging/crc32.rst for a description of algorithms

use core::ffi::c_void;

const CRC32_POLY_LE: u32 = 0xedb8_8320;
const CRC32_POLY_BE: u32 = 0x04c1_1db7;
const CRC32C_POLY_LE: u32 = 0x82f6_3b78;

const fn table_le(poly: u32) -> [u32; 256] {
    let mut t = [0; 256];
    let mut i = 0;

    while i < 256 {
        let mut crc = i as u32;
        let mut bit = 0;
        while bit < 8 {
            crc = (crc >> 1) ^ if crc & 1 != 0 { poly } else { 0 };
            bit += 1;
        }
        t[i] = crc;
        i += 1;
    }
    t
}

const fn table_be(poly: u32) -> [u32; 256] {
    let mut t = [0; 256];
    let mut i = 0;

    while i < 256 {
        let mut crc = (i as u32) << 24;
        let mut bit = 0;
        while bit < 8 {
            crc = (crc << 1) ^ if crc >> 31 != 0 { poly } else { 0 };
            bit += 1;
        }
        t[i] = crc;
        i += 1;
    }
    t
}

static CRC32_TABLE_LE: [u32; 256] = table_le(CRC32_POLY_LE);
static CRC32_TABLE_BE: [u32; 256] = table_be(CRC32_POLY_BE);
static CRC32C_TABLE_LE: [u32; 256] = table_le(CRC32C_POLY_LE);

extern "C" {
    // The functions for this processor, in crc32_helpers.c.
    fn lupos_crc32_le(crc: u32, p: *const u8, len: usize) -> u32;
    fn lupos_crc32_be(crc: u32, p: *const u8, len: usize) -> u32;
    fn lupos_crc32c(crc: u32, p: *const u8, len: usize) -> u32;
}

/// # Safety
/// `p` has `len` bytes.
#[inline(always)]
unsafe fn update_le(table: &[u32; 256], mut crc: u32, mut p: *const u8, mut len: usize) -> u32 {
    while len != 0 {
        // SAFETY: Guaranteed by the caller; `len` bytes are left at p.
        let byte = u32::from(unsafe { *p });
        // SAFETY: As above.
        p = unsafe { p.add(1) };
        len -= 1;
        crc = (crc >> 8) ^ table[((crc & 255) ^ byte) as usize];
    }
    crc
}

/// # Safety
/// `p` has `len` bytes.
#[no_mangle]
pub unsafe extern "C" fn lupos_crc32_le_base(crc: u32, p: *const u8, len: usize) -> u32 {
    // SAFETY: Guaranteed by the caller.
    unsafe { update_le(&CRC32_TABLE_LE, crc, p, len) }
}

/// # Safety
/// `p` has `len` bytes.
#[no_mangle]
pub unsafe extern "C" fn lupos_crc32_be_base(
    mut crc: u32,
    mut p: *const u8,
    mut len: usize,
) -> u32 {
    while len != 0 {
        // SAFETY: Guaranteed by the caller; `len` bytes are left at p.
        let byte = u32::from(unsafe { *p });
        // SAFETY: As above.
        p = unsafe { p.add(1) };
        len -= 1;
        crc = (crc << 8) ^ CRC32_TABLE_BE[((crc >> 24) ^ byte) as usize];
    }
    crc
}

/// # Safety
/// `p` has `len` bytes.
#[no_mangle]
pub unsafe extern "C" fn lupos_crc32c_base(crc: u32, p: *const u8, len: usize) -> u32 {
    // SAFETY: Guaranteed by the caller.
    unsafe { update_le(&CRC32C_TABLE_LE, crc, p, len) }
}

/// # Safety
/// `p` has `len` bytes.
#[no_mangle]
pub unsafe extern "C" fn crc32_le(crc: u32, p: *const c_void, len: usize) -> u32 {
    // SAFETY: Guaranteed by the caller.
    unsafe { lupos_crc32_le(crc, p.cast(), len) }
}

/// # Safety
/// `p` has `len` bytes.
#[no_mangle]
pub unsafe extern "C" fn crc32_be(crc: u32, p: *const c_void, len: usize) -> u32 {
    // SAFETY: Guaranteed by the caller.
    unsafe { lupos_crc32_be(crc, p.cast(), len) }
}

/// # Safety
/// `p` has `len` bytes.
#[no_mangle]
pub unsafe extern "C" fn crc32c(crc: u32, p: *const c_void, len: usize) -> u32 {
    // SAFETY: Guaranteed by the caller.
    unsafe { lupos_crc32c(crc, p.cast(), len) }
}
