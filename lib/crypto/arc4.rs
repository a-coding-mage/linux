// SPDX-License-Identifier: GPL-2.0-or-later
/*
 * Cryptographic API
 *
 * ARC4 Cipher Algorithm
 *
 * Jon Oberheide <jon@oberheide.org>
 */

use core::ffi::{c_int, c_uint};

/// `struct arc4_ctx`. Every element of `s`, `x` and `y` is below 256.
#[repr(C)]
pub struct arc4_ctx {
    s: [u32; 256],
    x: u32,
    y: u32,
}

/// Sets the key.
///
/// # Safety
/// `ctx` is writable, and `in_key` is readable for `key_len` bytes, at least 1.
#[no_mangle]
pub unsafe extern "C" fn arc4_setkey(
    ctx: *mut arc4_ctx,
    in_key: *const u8,
    key_len: c_uint,
) -> c_int {
    // SAFETY: ctx is valid and owned by the caller. Its fields are plain
    // integers, so any previous contents are valid.
    let ctx = unsafe { &mut *ctx };
    let mut j = 0u32;
    let mut k = 0u32;

    ctx.x = 1;
    ctx.y = 0;

    for (i, s) in ctx.s.iter_mut().enumerate() {
        *s = i as u32;
    }

    for i in 0..256 {
        let a = ctx.s[i];

        // SAFETY: k < key_len, or k is 0.
        let key = u32::from(unsafe { *in_key.add(k as usize) });
        j = j.wrapping_add(key).wrapping_add(a) & 0xff;
        ctx.s[i] = ctx.s[j as usize];
        ctx.s[j as usize] = a;
        k += 1;
        if k >= key_len {
            k = 0;
        }
    }

    0
}

/// Encrypts or decrypts `len` bytes.
///
/// # Safety
/// `ctx` was set up by arc4_setkey(). `input` is readable and `out` writable for
/// `len` bytes; they may be the same buffer.
#[no_mangle]
pub unsafe extern "C" fn arc4_crypt(
    ctx: *mut arc4_ctx,
    mut out: *mut u8,
    mut input: *const u8,
    mut len: c_uint,
) {
    if len == 0 {
        return;
    }

    // SAFETY: ctx is valid and owned by the caller.
    let ctx = unsafe { &mut *ctx };
    let s = &mut ctx.s;
    // The masks only show the compiler that no index is out of range.
    let at = |i: u32| (i & 0xff) as usize;
    let mut x = ctx.x;
    let mut y = ctx.y;

    let mut a = s[at(x)];
    y = y.wrapping_add(a) & 0xff;
    let mut b = s[at(y)];

    loop {
        s[at(y)] = a;
        a = a.wrapping_add(b) & 0xff;
        s[at(x)] = b;
        x = x.wrapping_add(1) & 0xff;
        let ta = s[at(x)];
        let ty = y.wrapping_add(ta) & 0xff;
        let tb = s[at(ty)];
        // SAFETY: both buffers have `len` more bytes.
        unsafe {
            *out = *input ^ s[at(a)] as u8;
            out = out.add(1);
            input = input.add(1);
        }
        len -= 1;
        if len == 0 {
            break;
        }
        y = ty;
        a = ta;
        b = tb;
    }

    ctx.x = x;
    ctx.y = y;
}
