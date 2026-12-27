// SPDX-License-Identifier: GPL-2.0-only
/*
 * Access kernel or user memory without faulting.
 */

// Every access that may fault is made by a leaf in mm/maccess_helpers.c, which
// has the exception table entry and reports the fault. Nothing here may
// dereference an address that a caller passed as unsafe.

use core::ffi::{c_char, c_int, c_long, c_ulong, c_void};
use core::mem::size_of;
use kernel::bindings::{EFAULT, ERANGE};

extern "C" {
    fn copy_from_kernel_nofault_allowed(unsafe_src: *const c_void, size: usize) -> bool;
    fn lupos_maccess_pagefault_disable();
    fn lupos_maccess_pagefault_enable();
    fn lupos_maccess_get_u64(dst: *mut c_void, src: *const c_void) -> bool;
    fn lupos_maccess_get_u32(dst: *mut c_void, src: *const c_void) -> bool;
    fn lupos_maccess_get_u16(dst: *mut c_void, src: *const c_void) -> bool;
    fn lupos_maccess_get_u8(dst: *mut c_void, src: *const c_void) -> bool;
    fn lupos_maccess_put_u64(dst: *mut c_void, src: *const c_void) -> bool;
    fn lupos_maccess_put_u32(dst: *mut c_void, src: *const c_void) -> bool;
    fn lupos_maccess_put_u16(dst: *mut c_void, src: *const c_void) -> bool;
    fn lupos_maccess_put_u8(dst: *mut c_void, src: *const c_void) -> bool;
    fn lupos_maccess_check_memory(src: *const c_void, size: usize);
    fn lupos_maccess_instrument_write(dst: *const c_void, size: usize);
    fn lupos_maccess_user_readable(src: *const c_void, size: usize) -> bool;
    fn lupos_maccess_nmi_uaccess_okay() -> bool;
    fn lupos_maccess_access_ok(dst: *const c_void, size: usize) -> bool;
    fn lupos_maccess_copy_from_user(dst: *mut c_void, src: *const c_void, n: c_ulong) -> c_ulong;
    fn lupos_maccess_copy_to_user(dst: *mut c_void, src: *const c_void, n: c_ulong) -> c_ulong;
    fn lupos_maccess_strncpy_from_user(
        dst: *mut c_char,
        src: *const c_void,
        count: c_long,
    ) -> c_long;
    fn lupos_maccess_strnlen_user(src: *const c_void, count: c_long) -> c_long;
    fn lupos_maccess_warn_overflow(size: c_int, count: c_ulong);
}

type Access = unsafe extern "C" fn(*mut c_void, *const c_void) -> bool;

/// The rest of one copy.
struct Copy {
    dst: *mut u8,
    src: *const u8,
    len: usize,
}

impl Copy {
    /// Copies as many `T` as fit. Returns false at the first fault.
    ///
    /// # Safety
    /// `access` copies one `T`, and `done` accepts the addresses of that copy.
    #[inline(always)]
    unsafe fn run<T>(&mut self, access: Access, done: impl Fn(*mut u8, *const u8, usize)) -> bool {
        let step = size_of::<T>();
        while self.len >= step {
            // SAFETY: the leaf handles a fault on the unsafe side. The caller of
            // the public function vouches for the other side.
            if !unsafe { access(self.dst.cast(), self.src.cast()) } {
                return false;
            }
            done(self.dst, self.src, step);
            self.dst = self.dst.wrapping_add(step);
            self.src = self.src.wrapping_add(step);
            self.len -= step;
        }
        true
    }
}

#[inline(always)]
fn alignment(dst: *mut c_void, src: *const c_void) -> usize {
    if cfg!(CONFIG_HAVE_EFFICIENT_UNALIGNED_ACCESS) {
        0
    } else {
        dst as usize | src as usize
    }
}

/// Reads kernel memory at an address that may be invalid.
///
/// # Safety
/// `dst` is writable for `size` bytes. `src` may be any address.
#[no_mangle]
pub unsafe extern "C" fn copy_from_kernel_nofault(
    dst: *mut c_void,
    src: *const c_void,
    size: usize,
) -> c_long {
    let align = alignment(dst, src);

    // SAFETY: `src` is only passed on as an address, and page faults stay
    // disabled for exactly the accesses below.
    unsafe {
        if !copy_from_kernel_nofault_allowed(src, size) {
            return -(ERANGE as c_long);
        }

        let mut copy = Copy {
            dst: dst.cast(),
            src: src.cast(),
            len: size,
        };
        // Ensure uninitialized kernel memory isn't leaked.
        let check = |_: *mut u8, src: *const u8, n| lupos_maccess_check_memory(src.cast(), n);
        lupos_maccess_pagefault_disable();
        let ok = (align & 7 != 0 || copy.run::<u64>(lupos_maccess_get_u64, check))
            && (align & 3 != 0 || copy.run::<u32>(lupos_maccess_get_u32, check))
            && (align & 1 != 0 || copy.run::<u16>(lupos_maccess_get_u16, check))
            && copy.run::<u8>(lupos_maccess_get_u8, check);
        lupos_maccess_pagefault_enable();
        if ok {
            0
        } else {
            -(EFAULT as c_long)
        }
    }
}

/// Writes kernel memory at an address that may be invalid.
///
/// # Safety
/// `src` is readable for `size` bytes. `dst` may be unmapped, but whatever is
/// mapped there may be overwritten.
#[no_mangle]
pub unsafe extern "C" fn copy_to_kernel_nofault(
    dst: *mut c_void,
    src: *const c_void,
    size: usize,
) -> c_long {
    let align = alignment(dst, src);

    // SAFETY: as in copy_from_kernel_nofault(), with the unsafe side in `dst`.
    unsafe {
        let mut copy = Copy {
            dst: dst.cast(),
            src: src.cast(),
            len: size,
        };
        let mark = |dst: *mut u8, _: *const u8, n| lupos_maccess_instrument_write(dst.cast(), n);
        lupos_maccess_pagefault_disable();
        let ok = (align & 7 != 0 || copy.run::<u64>(lupos_maccess_put_u64, mark))
            && (align & 3 != 0 || copy.run::<u32>(lupos_maccess_put_u32, mark))
            && (align & 1 != 0 || copy.run::<u16>(lupos_maccess_put_u16, mark))
            && copy.run::<u8>(lupos_maccess_put_u8, mark);
        lupos_maccess_pagefault_enable();
        if ok {
            0
        } else {
            -(EFAULT as c_long)
        }
    }
}

/// Copies a string from kernel memory at an address that may be invalid.
///
/// # Safety
/// `dst` is writable for `count` bytes, and for one byte if `count` is positive.
#[no_mangle]
pub unsafe extern "C" fn strncpy_from_kernel_nofault(
    dst: *mut c_char,
    unsafe_addr: *const c_void,
    count: c_long,
) -> c_long {
    if count <= 0 {
        return 0;
    }

    // SAFETY: at most `count` bytes of `dst` are written, and `unsafe_addr` is
    // only read by the leaf.
    unsafe {
        if !copy_from_kernel_nofault_allowed(unsafe_addr, count as usize) {
            return -(ERANGE as c_long);
        }

        let out = dst.cast::<u8>();
        let src = unsafe_addr.cast::<u8>();
        let mut done = 0usize;
        lupos_maccess_pagefault_disable();
        loop {
            let to = out.wrapping_add(done);
            if !lupos_maccess_get_u8(to.cast(), src.wrapping_add(done).cast()) {
                lupos_maccess_pagefault_enable();
                // Terminates what was copied before the fault.
                *to = 0;
                return -(EFAULT as c_long);
            }
            done += 1;
            if *to == 0 || done >= count as usize {
                break;
            }
        }
        lupos_maccess_pagefault_enable();

        *out.wrapping_add(done - 1) = 0;
        done as c_long
    }
}

/// copy_from_user_nofault(): safely attempt to read from a user-space location
/// @dst: pointer to the buffer that shall take the data
/// @src: address to read from. This must be a user address.
/// @size: size of the data chunk
///
/// Safely read from user address @src to the buffer at @dst. If a kernel fault
/// happens, handle that and return -EFAULT.
///
/// # Safety
/// `dst` is writable for `size` bytes.
#[no_mangle]
pub unsafe extern "C" fn copy_from_user_nofault(
    dst: *mut c_void,
    src: *const c_void,
    size: usize,
) -> c_long {
    // SAFETY: the range is checked first, and the copy handles faults.
    unsafe {
        if !lupos_maccess_user_readable(src, size) || !lupos_maccess_nmi_uaccess_okay() {
            return -(EFAULT as c_long);
        }

        lupos_maccess_pagefault_disable();
        let left = lupos_maccess_copy_from_user(dst, src, size as c_ulong);
        lupos_maccess_pagefault_enable();

        if left != 0 {
            -(EFAULT as c_long)
        } else {
            0
        }
    }
}

/// copy_to_user_nofault(): safely attempt to write to a user-space location
/// @dst: address to write to
/// @src: pointer to the data that shall be written
/// @size: size of the data chunk
///
/// Safely write to address @dst from the buffer at @src.  If a kernel fault
/// happens, handle that and return -EFAULT.
///
/// # Safety
/// `src` is readable for `size` bytes.
#[no_mangle]
pub unsafe extern "C" fn copy_to_user_nofault(
    dst: *mut c_void,
    src: *const c_void,
    size: usize,
) -> c_long {
    // SAFETY: the range is checked first, and the copy handles faults.
    unsafe {
        if !lupos_maccess_access_ok(dst, size) {
            return -(EFAULT as c_long);
        }

        lupos_maccess_pagefault_disable();
        let left = lupos_maccess_copy_to_user(dst, src, size as c_ulong);
        lupos_maccess_pagefault_enable();

        if left != 0 {
            -(EFAULT as c_long)
        } else {
            0
        }
    }
}

/// strncpy_from_user_nofault: - Copy a NUL terminated string from unsafe user
///                              address.
/// @dst:   Destination address, in kernel space.  This buffer must be at
///         least @count bytes long.
/// @unsafe_addr: Unsafe user address.
/// @count: Maximum number of bytes to copy, including the trailing NUL.
///
/// On success, returns the length of the string INCLUDING the trailing NUL.
///
/// If access fails, returns -EFAULT (some data may have been copied
/// and the trailing NUL added).
///
/// If @count is smaller than the length of the string, copies @count-1 bytes,
/// sets the last byte of @dst buffer to NUL and returns @count.
///
/// # Safety
/// `dst` is writable for `count` bytes.
#[no_mangle]
pub unsafe extern "C" fn strncpy_from_user_nofault(
    dst: *mut c_char,
    unsafe_addr: *const c_void,
    count: c_long,
) -> c_long {
    if count <= 0 {
        return 0;
    }

    // SAFETY: strncpy_from_user() writes at most `count` bytes and handles
    // faults; index count - 1 is within `dst`.
    unsafe {
        lupos_maccess_pagefault_disable();
        let ret = lupos_maccess_strncpy_from_user(dst, unsafe_addr, count);
        lupos_maccess_pagefault_enable();

        if ret >= count {
            *dst.wrapping_add(count as usize - 1) = 0;
            count
        } else if ret >= 0 {
            ret + 1
        } else {
            ret
        }
    }
}

/// strnlen_user_nofault: - Get the size of a user string INCLUDING final NUL.
/// @unsafe_addr: The string to measure.
/// @count: Maximum count (including NUL)
///
/// Returns the size of the string INCLUDING the terminating NUL.
///
/// If the string is too long, returns a number larger than @count. User
/// has to check the return value against "> count".
/// On exception (or invalid count), returns 0.
///
/// Unlike strnlen_user, this can be used from IRQ handler etc. because
/// it disables pagefaults.
///
/// # Safety
/// The caller may access its user address space.
#[no_mangle]
pub unsafe extern "C" fn strnlen_user_nofault(unsafe_addr: *const c_void, count: c_long) -> c_long {
    // SAFETY: strnlen_user() handles faults.
    unsafe {
        lupos_maccess_pagefault_disable();
        // The original keeps the result in an int.
        let ret = lupos_maccess_strnlen_user(unsafe_addr, count) as c_int;
        lupos_maccess_pagefault_enable();
        ret as c_long
    }
}

/// Reports a copy that is larger than its buffer.
#[no_mangle]
pub extern "C" fn __copy_overflow(size: c_int, count: c_ulong) {
    // SAFETY: the leaf only prints its arguments.
    unsafe { lupos_maccess_warn_overflow(size, count) }
}
