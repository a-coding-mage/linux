// SPDX-License-Identifier: GPL-2.0

use core::ffi::{c_int, c_ulong};
use core::mem::size_of;

const E2BIG: isize = 7;

/// Return the number of unicode characters in `s`.
///
/// # Safety
/// `s` has `maxlength` characters or ends with a NUL character before that.
#[no_mangle]
pub unsafe extern "C" fn ucs2_strnlen(s: *const u16, maxlength: usize) -> c_ulong {
    let mut length = 0;

    // SAFETY: Guaranteed by the caller.
    while length < maxlength && unsafe { *s.add(length) } != 0 {
        length += 1;
    }
    length as c_ulong
}

/// # Safety
/// `s` ends with a NUL character.
#[no_mangle]
pub unsafe extern "C" fn ucs2_strlen(s: *const u16) -> c_ulong {
    // SAFETY: Guaranteed by the caller.
    unsafe { ucs2_strnlen(s, usize::MAX) }
}

/// Return the length of this string in bytes.
/// Note: this is NOT the same as the number of unicode characters.
///
/// # Safety
/// `data` has `maxlength` bytes or ends with a NUL character before that.
#[no_mangle]
pub unsafe extern "C" fn ucs2_strsize(data: *const u16, maxlength: c_ulong) -> c_ulong {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        ucs2_strnlen(data, maxlength as usize / size_of::<u16>()) * size_of::<u16>() as c_ulong
    }
}

/// Copy a UCS2 string into a buffer of `count` characters.
///
/// Like strscpy(), only for UCS2 strings. The destination buffer is always
/// NUL-terminated, unless it's zero-sized.
///
/// Returns the number of characters copied (excluding the trailing NUL) or
/// -E2BIG if `count` is 0 or `src` was truncated.
///
/// # Safety
/// `dst` has `count` characters, `src` too or it ends before that, and they do
/// not overlap.
#[no_mangle]
pub unsafe extern "C" fn ucs2_strscpy(dst: *mut u16, src: *const u16, count: usize) -> isize {
    // Ensure that we have a valid amount of space. We need to store at
    // least one NUL-character.
    if count == 0 || super::warn_on_once(count > c_int::MAX as usize / size_of::<u16>()) {
        return -E2BIG;
    }

    // Copy at most 'count' characters, return early if we find a
    // NUL-terminator.
    for res in 0..count {
        // SAFETY: Guaranteed by the caller.
        let c = unsafe {
            let c = *src.add(res);
            *dst.add(res) = c;
            c
        };
        if c == 0 {
            return res as isize;
        }
    }

    // The loop above terminated without finding a NUL-terminator, exceeding
    // the 'count': Enforce proper NUL-termination and return error.
    // SAFETY: count is not 0.
    unsafe { *dst.add(count - 1) = 0 };
    -E2BIG
}

/// # Safety
/// The strings have `len` characters or end with a NUL character before that.
#[no_mangle]
pub unsafe extern "C" fn ucs2_strncmp(a: *const u16, b: *const u16, len: usize) -> c_int {
    for i in 0..len {
        // SAFETY: Guaranteed by the caller.
        let (a, b) = unsafe { (*a.add(i), *b.add(i)) };
        if a != b {
            return if a < b { -1 } else { 1 };
        }
        if a == 0 {
            return 0;
        }
    }
    0
}

/// # Safety
/// `src` ends with a NUL character.
#[no_mangle]
pub unsafe extern "C" fn ucs2_utf8size(mut src: *const u16) -> c_ulong {
    let mut j = 0;

    loop {
        // SAFETY: Guaranteed by the caller.
        let c = unsafe { *src };
        j += match c {
            0 => return j,
            0x800.. => 3,
            0x80.. => 2,
            _ => 1,
        };
        // SAFETY: That was not the last character.
        src = unsafe { src.add(1) };
    }
}

/// Copy at most `maxlength` bytes of whole utf8 characters to `dest` from the
/// ucs2 string `src`.
///
/// The return value is the number of bytes copied, not including the final NUL
/// character.
///
/// # Safety
/// `dest` has `maxlength` bytes; `src` has as many characters or ends with a NUL
/// character before that.
#[no_mangle]
pub unsafe extern "C" fn ucs2_as_utf8(
    dest: *mut u8,
    src: *const u16,
    maxlength: c_ulong,
) -> c_ulong {
    let size = maxlength as usize;
    let mut j = 0;

    // SAFETY: Guaranteed by the caller; j stays below size for each byte.
    unsafe {
        let limit = ucs2_strnlen(src, size) as usize;

        for i in 0..limit {
            let c = *src.add(i);
            let mut utf8 = [0; 3];
            let n = match c {
                0x800.. => {
                    utf8 = [
                        0xe0 | (c >> 12) as u8,
                        0x80 | ((c >> 6) & 0x3f) as u8,
                        0x80 | (c & 0x3f) as u8,
                    ];
                    3
                }
                0x80.. => {
                    utf8[0] = 0xc0 | (c >> 6) as u8;
                    utf8[1] = 0x80 | (c & 0x3f) as u8;
                    2
                }
                _ => {
                    utf8[0] = c as u8;
                    1
                }
            };
            if size - j < n {
                break;
            }
            for byte in &utf8[..n] {
                *dest.add(j) = *byte;
                j += 1;
            }
        }
        if j < size {
            *dest.add(j) = 0;
        }
    }
    j as c_ulong
}
