// SPDX-License-Identifier: GPL-2.0-or-later
/*
 * A generic kernel FIFO implementation
 *
 * Copyright (C) 2009/2010 Stefani Seibold <stefani@seibold.net>
 */

use core::ffi::{c_int, c_uint, c_ulong, c_void};
use core::ptr::null_mut;
use core::sync::atomic::{fence, Ordering};

const ENOMEM: c_int = 12;
const EFAULT: c_int = 14;
const EINVAL: c_int = 22;

/// `struct __kfifo`.
///
/// One reader and one writer may work at the same time without a lock. The writer
/// changes `in` and reads `out`; the reader does the opposite.
#[repr(C)]
pub struct Kfifo {
    in_: c_uint,
    out: c_uint,
    mask: c_uint,
    esize: c_uint,
    data: *mut c_void,
}

/// `struct scatterlist`.
#[repr(C)]
pub struct Scatterlist {
    _opaque: [u8; 0],
}

extern "C" {
    fn kfree(p: *const c_void);

    // Native leaves, in kfifo_helpers.c.
    fn lupos_kfifo_alloc(n: usize, esize: usize, gfp: c_uint, node: c_int) -> *mut c_void;
    fn lupos_kfifo_from_user(to: *mut u8, from: *const u8, n: c_ulong) -> c_ulong;
    fn lupos_kfifo_to_user(to: *mut u8, from: *const u8, n: c_ulong) -> c_ulong;
    fn lupos_kfifo_set_sg(
        sgl: *mut Scatterlist,
        index: c_uint,
        buf: *const u8,
        offset: c_uint,
        len: c_uint,
        dma: u64,
    );
}

/// Make sure that the data in the fifo is up to date before incrementing an index
/// counter. This is `smp_wmb()`.
#[inline(always)]
fn smp_wmb() {
    fence(Ordering::Release);
}

/// A part of the fifo in bytes: from `off` on, and the rest from the start on.
struct Span {
    off: c_uint,
    /// The number of bytes before the end of the buffer.
    first: c_uint,
    /// The number of all bytes.
    len: c_uint,
}

impl Kfifo {
    /// # Safety
    /// `fifo` is initialised.
    #[inline(always)]
    unsafe fn read_in(fifo: *const Self) -> c_uint {
        // SAFETY: Guaranteed by the caller.
        unsafe { (&raw const (*fifo).in_).read_volatile() }
    }

    /// # Safety
    /// `fifo` is initialised.
    #[inline(always)]
    unsafe fn read_out(fifo: *const Self) -> c_uint {
        // SAFETY: Guaranteed by the caller.
        unsafe { (&raw const (*fifo).out).read_volatile() }
    }

    /// Add `n` to the `in` index.
    ///
    /// # Safety
    /// The caller is the only writer.
    #[inline(always)]
    unsafe fn advance_in(fifo: *mut Self, n: c_uint) {
        // SAFETY: Guaranteed by the caller.
        unsafe { (&raw mut (*fifo).in_).write_volatile(Self::read_in(fifo).wrapping_add(n)) }
    }

    /// Add `n` to the `out` index.
    ///
    /// # Safety
    /// The caller is the only reader.
    #[inline(always)]
    unsafe fn advance_out(fifo: *mut Self, n: c_uint) {
        // SAFETY: Guaranteed by the caller.
        unsafe { (&raw mut (*fifo).out).write_volatile(Self::read_out(fifo).wrapping_add(n)) }
    }

    /// The number of used elements.
    ///
    /// # Safety
    /// `fifo` is initialised.
    #[inline(always)]
    unsafe fn used(fifo: *const Self) -> c_uint {
        // SAFETY: Guaranteed by the caller.
        unsafe { Self::read_in(fifo).wrapping_sub(Self::read_out(fifo)) }
    }

    /// The number of unused elements.
    ///
    /// # Safety
    /// `fifo` is initialised.
    #[inline(always)]
    unsafe fn unused(fifo: *const Self) -> c_uint {
        // SAFETY: Guaranteed by the caller.
        unsafe { (*fifo).mask.wrapping_add(1).wrapping_sub(Self::used(fifo)) }
    }

    /// The bytes of `len` elements at the index `off`.
    ///
    /// # Safety
    /// `fifo` is initialised.
    #[inline(always)]
    unsafe fn span(fifo: *const Self, len: c_uint, off: c_uint) -> Span {
        // SAFETY: Guaranteed by the caller.
        let (mask, esize) = unsafe { ((*fifo).mask, (*fifo).esize) };
        let off = (off & mask).wrapping_mul(esize);
        let size = mask.wrapping_add(1).wrapping_mul(esize);
        let len = len.wrapping_mul(esize);

        Span {
            off,
            first: len.min(size.wrapping_sub(off)),
            len,
        }
    }

    /// The byte at an index of a fifo of bytes.
    ///
    /// # Safety
    /// `fifo` is initialised and has a buffer.
    #[inline(always)]
    unsafe fn byte(fifo: *const Self, index: c_uint) -> *mut u8 {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            (*fifo)
                .data
                .cast::<u8>()
                .add((index & (*fifo).mask) as usize)
        }
    }

    /// # Safety
    /// The caller has the only access to `fifo`.
    unsafe fn setup(fifo: *mut Self, data: *mut c_void, mask: c_uint, esize: c_uint) {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            (*fifo).in_ = 0;
            (*fifo).out = 0;
            (*fifo).esize = esize;
            (*fifo).data = data;
            (*fifo).mask = mask;
        }
    }
}

/// Allocate a buffer of `size` elements, rounded up to a power of 2.
///
/// # Safety
/// The caller has the only access to `fifo`.
#[no_mangle]
pub unsafe extern "C" fn __kfifo_alloc_node(
    fifo: *mut Kfifo,
    size: c_uint,
    esize: usize,
    gfp_mask: c_uint,
    node: c_int,
) -> c_int {
    // Round up to the next power of 2, since our 'let the indices wrap'
    // technique works only in this case. 2^32 is too large and becomes 0.
    let size = size.checked_next_power_of_two().unwrap_or(0);

    // SAFETY: Guaranteed by the caller.
    unsafe {
        Kfifo::setup(fifo, null_mut(), 0, esize as c_uint);
        if size < 2 {
            return -EINVAL;
        }

        let data = lupos_kfifo_alloc(size as usize, esize, gfp_mask, node);
        if data.is_null() {
            return -ENOMEM;
        }
        (*fifo).data = data;
        (*fifo).mask = size - 1;
    }
    0
}

/// # Safety
/// `fifo` comes from __kfifo_alloc_node() and the caller has the only access.
#[no_mangle]
pub unsafe extern "C" fn __kfifo_free(fifo: *mut Kfifo) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        kfree((*fifo).data);
        Kfifo::setup(fifo, null_mut(), 0, 0);
    }
}

/// Use a buffer of `size` bytes.
///
/// # Safety
/// `buffer` has `size` bytes, `esize` is not 0 and the caller has the only access.
#[no_mangle]
pub unsafe extern "C" fn __kfifo_init(
    fifo: *mut Kfifo,
    buffer: *mut c_void,
    size: c_uint,
    esize: usize,
) -> c_int {
    let size = (size as usize / esize) as c_uint;

    // SAFETY: Guaranteed by the caller.
    unsafe {
        if size < 2 {
            Kfifo::setup(fifo, buffer, 0, esize as c_uint);
            return -EINVAL;
        }
        // Round down to a power of 2.
        Kfifo::setup(fifo, buffer, (1 << size.ilog2()) - 1, esize as c_uint);
    }
    0
}

/// # Safety
/// `src` has `len` elements, which are free in the fifo from `off` on.
#[inline(always)]
unsafe fn copy_in(fifo: *mut Kfifo, src: *const u8, len: c_uint, off: c_uint) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let Span { off, first, len } = Kfifo::span(fifo, len, off);
        let data = (*fifo).data.cast::<u8>();
        let first = first as usize;

        data.add(off as usize).copy_from_nonoverlapping(src, first);
        data.copy_from_nonoverlapping(src.add(first), len as usize - first);
    }
    smp_wmb();
}

/// # Safety
/// `dst` has space for `len` elements, which the fifo has from `off` on.
#[inline(always)]
unsafe fn copy_out(fifo: *const Kfifo, dst: *mut u8, len: c_uint, off: c_uint) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let Span { off, first, len } = Kfifo::span(fifo, len, off);
        let data = (*fifo).data.cast::<u8>().cast_const();
        let first = first as usize;

        dst.copy_from_nonoverlapping(data.add(off as usize), first);
        dst.add(first)
            .copy_from_nonoverlapping(data, len as usize - first);
    }
    smp_wmb();
}

/// # Safety
/// `buf` has `len` elements and the caller is the only writer.
#[no_mangle]
pub unsafe extern "C" fn __kfifo_in(fifo: *mut Kfifo, buf: *const c_void, len: c_uint) -> c_uint {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let len = len.min(Kfifo::unused(fifo));

        copy_in(fifo, buf.cast(), len, Kfifo::read_in(fifo));
        Kfifo::advance_in(fifo, len);
        len
    }
}

/// # Safety
/// `buf` has space for `len` elements and the caller is the only reader.
#[no_mangle]
pub unsafe extern "C" fn __kfifo_out_peek(
    fifo: *mut Kfifo,
    buf: *mut c_void,
    len: c_uint,
) -> c_uint {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let len = len.min(Kfifo::used(fifo));

        copy_out(fifo, buf.cast(), len, Kfifo::read_out(fifo));
        len
    }
}

/// # Safety
/// `tail` is null or valid for writes and the caller is the only reader.
#[no_mangle]
pub unsafe extern "C" fn __kfifo_out_linear(
    fifo: *mut Kfifo,
    tail: *mut c_uint,
    n: c_uint,
) -> c_uint {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let mask = (*fifo).mask;
        let off = Kfifo::read_out(fifo) & mask;

        if !tail.is_null() {
            *tail = off;
        }
        n.min(Kfifo::used(fifo))
            .min(mask.wrapping_add(1).wrapping_sub(off))
    }
}

/// # Safety
/// As for __kfifo_out_peek().
#[no_mangle]
pub unsafe extern "C" fn __kfifo_out(fifo: *mut Kfifo, buf: *mut c_void, len: c_uint) -> c_uint {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let len = __kfifo_out_peek(fifo, buf, len);

        Kfifo::advance_out(fifo, len);
        len
    }
}

/// Copy a span in two parts with a function that returns the number of bytes that
/// it did not copy. Returns the number of elements which are not copied, and
/// stores the number of copied bytes.
///
/// # Safety
/// `copied` is valid for writes and `esize` is not 0.
#[inline(always)]
unsafe fn copy_user(
    span: &Span,
    esize: c_uint,
    copied: *mut c_uint,
    copy: impl Fn(c_uint, usize, c_ulong) -> c_ulong,
) -> c_ulong {
    let rest = span.len - span.first;
    let mut ret = copy(span.off, 0, span.first.into());

    if ret != 0 {
        ret = (ret + c_ulong::from(rest)).div_ceil(esize.into());
    } else {
        ret = copy(0, span.first as usize, rest.into()).div_ceil(esize.into());
    }
    smp_wmb();
    // SAFETY: Guaranteed by the caller.
    unsafe { *copied = span.len.wrapping_sub((ret as c_uint).wrapping_mul(esize)) };
    ret
}

/// # Safety
/// The fifo has `len` free elements from `off` on and `copied` is valid for writes.
unsafe fn copy_from_user(
    fifo: *mut Kfifo,
    from: *const c_void,
    len: c_uint,
    off: c_uint,
    copied: *mut c_uint,
) -> c_ulong {
    // SAFETY: Guaranteed by the caller. The leaf checks the user address.
    unsafe {
        let span = Kfifo::span(fifo, len, off);
        let data = (*fifo).data.cast::<u8>();

        copy_user(&span, (*fifo).esize, copied, |at, done, n| {
            lupos_kfifo_from_user(
                data.add(at as usize),
                from.cast::<u8>().wrapping_add(done),
                n,
            )
        })
    }
}

/// # Safety
/// The fifo has `len` elements from `off` on and `copied` is valid for writes.
unsafe fn copy_to_user(
    fifo: *mut Kfifo,
    to: *mut c_void,
    len: c_uint,
    off: c_uint,
    copied: *mut c_uint,
) -> c_ulong {
    // SAFETY: Guaranteed by the caller. The leaf checks the user address.
    unsafe {
        let span = Kfifo::span(fifo, len, off);
        let data = (*fifo).data.cast::<u8>();

        copy_user(&span, (*fifo).esize, copied, |at, done, n| {
            lupos_kfifo_to_user(to.cast::<u8>().wrapping_add(done), data.add(at as usize), n)
        })
    }
}

/// # Safety
/// `copied` is valid for writes and the caller is the only writer.
#[no_mangle]
pub unsafe extern "C" fn __kfifo_from_user(
    fifo: *mut Kfifo,
    from: *const c_void,
    len: c_ulong,
    copied: *mut c_uint,
) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let len = len / c_ulong::from((*fifo).esize);
        let len = len.min(Kfifo::unused(fifo).into()) as c_uint;
        let ret = copy_from_user(fifo, from, len, Kfifo::read_in(fifo), copied);

        Kfifo::advance_in(fifo, len.wrapping_sub(ret as c_uint));
        if ret != 0 {
            -EFAULT
        } else {
            0
        }
    }
}

/// # Safety
/// `copied` is valid for writes and the caller is the only reader.
#[no_mangle]
pub unsafe extern "C" fn __kfifo_to_user(
    fifo: *mut Kfifo,
    to: *mut c_void,
    len: c_ulong,
    copied: *mut c_uint,
) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let len = len / c_ulong::from((*fifo).esize);
        let len = len.min(Kfifo::used(fifo).into()) as c_uint;
        let ret = copy_to_user(fifo, to, len, Kfifo::read_out(fifo), copied);

        Kfifo::advance_out(fifo, len.wrapping_sub(ret as c_uint));
        if ret != 0 {
            -EFAULT
        } else {
            0
        }
    }
}

/// Describe a part of the fifo with at most `nents` entries of `sgl`, and return
/// the number of entries.
///
/// # Safety
/// `sgl` has `nents` entries and `fifo` has a buffer.
unsafe fn setup_sgl(
    fifo: *mut Kfifo,
    sgl: *mut Scatterlist,
    nents: c_int,
    len: c_uint,
    off: c_uint,
    dma: u64,
) -> c_uint {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let Span { off, first, len } = Kfifo::span(fifo, len, off);
        let mut n = 0;

        for (off, len) in [(off, first), (0, len - first)] {
            if nents != n as c_int && len != 0 {
                let buf = (*fifo).data.cast::<u8>().add(off as usize);
                lupos_kfifo_set_sg(sgl, n, buf, off, len, dma);
                n += 1;
            }
        }
        n
    }
}

/// # Safety
/// `sgl` has `nents` entries and the caller is the only writer.
#[no_mangle]
pub unsafe extern "C" fn __kfifo_dma_in_prepare(
    fifo: *mut Kfifo,
    sgl: *mut Scatterlist,
    nents: c_int,
    len: c_uint,
    dma: u64,
) -> c_uint {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let len = len.min(Kfifo::unused(fifo));
        setup_sgl(fifo, sgl, nents, len, Kfifo::read_in(fifo), dma)
    }
}

/// # Safety
/// `sgl` has `nents` entries and the caller is the only reader.
#[no_mangle]
pub unsafe extern "C" fn __kfifo_dma_out_prepare(
    fifo: *mut Kfifo,
    sgl: *mut Scatterlist,
    nents: c_int,
    len: c_uint,
    dma: u64,
) -> c_uint {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let len = len.min(Kfifo::used(fifo));
        setup_sgl(fifo, sgl, nents, len, Kfifo::read_out(fifo), dma)
    }
}

// The functions below are for a fifo of bytes that has records. Each one starts
// with its length, in `recsize` bytes (1 or 2).

/// The largest length up to `len` that a record can have.
#[no_mangle]
pub extern "C" fn __kfifo_max_r(len: c_uint, recsize: usize) -> c_uint {
    len.min(1u32.wrapping_shl((recsize << 3) as u32).wrapping_sub(1))
}

/// The length of the next record in the fifo.
///
/// # Safety
/// The fifo has a buffer.
#[inline(always)]
unsafe fn peek_n(fifo: *const Kfifo, recsize: usize) -> c_uint {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let out = Kfifo::read_out(fifo);
        let low = c_uint::from(*Kfifo::byte(fifo, out));

        if recsize == 1 {
            return low;
        }
        low | c_uint::from(*Kfifo::byte(fifo, out.wrapping_add(1))) << 8
    }
}

/// Store the length of a record into the fifo.
///
/// # Safety
/// The fifo has a buffer with space for the length.
#[inline(always)]
unsafe fn poke_n(fifo: *mut Kfifo, n: c_uint, recsize: usize) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let in_ = Kfifo::read_in(fifo);

        *Kfifo::byte(fifo, in_) = n as u8;
        if recsize > 1 {
            *Kfifo::byte(fifo, in_.wrapping_add(1)) = (n >> 8) as u8;
        }
    }
}

/// # Safety
/// The fifo is not empty.
#[no_mangle]
pub unsafe extern "C" fn __kfifo_len_r(fifo: *mut Kfifo, recsize: usize) -> c_uint {
    // SAFETY: Guaranteed by the caller.
    unsafe { peek_n(fifo, recsize) }
}

/// # Safety
/// `buf` has `len` bytes and the caller is the only writer.
#[no_mangle]
pub unsafe extern "C" fn __kfifo_in_r(
    fifo: *mut Kfifo,
    buf: *const c_void,
    len: c_uint,
    recsize: usize,
) -> c_uint {
    let rec = recsize as c_uint;

    // SAFETY: Guaranteed by the caller.
    unsafe {
        if len as usize + recsize > Kfifo::unused(fifo) as usize {
            return 0;
        }

        poke_n(fifo, len, recsize);
        copy_in(
            fifo,
            buf.cast(),
            len,
            Kfifo::read_in(fifo).wrapping_add(rec),
        );
        Kfifo::advance_in(fifo, len.wrapping_add(rec));
    }
    len
}

/// Copy at most `len` bytes of the next record. Returns the number of copied bytes
/// and the length of the record.
///
/// # Safety
/// The fifo is not empty and `buf` has space for `len` bytes.
#[inline(always)]
unsafe fn out_copy_r(
    fifo: *mut Kfifo,
    buf: *mut c_void,
    len: c_uint,
    recsize: usize,
) -> (c_uint, c_uint) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let n = peek_n(fifo, recsize);
        let len = len.min(n);

        let off = Kfifo::read_out(fifo).wrapping_add(recsize as c_uint);
        copy_out(fifo, buf.cast(), len, off);
        (len, n)
    }
}

/// # Safety
/// `buf` has space for `len` bytes and the caller is the only reader.
#[no_mangle]
pub unsafe extern "C" fn __kfifo_out_peek_r(
    fifo: *mut Kfifo,
    buf: *mut c_void,
    len: c_uint,
    recsize: usize,
) -> c_uint {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if Kfifo::used(fifo) == 0 {
            return 0;
        }
        out_copy_r(fifo, buf, len, recsize).0
    }
}

/// # Safety
/// `tail` is null or valid for writes and the caller is the only reader.
#[no_mangle]
pub unsafe extern "C" fn __kfifo_out_linear_r(
    fifo: *mut Kfifo,
    tail: *mut c_uint,
    n: c_uint,
    recsize: usize,
) -> c_uint {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if Kfifo::used(fifo) == 0 {
            return 0;
        }
        if !tail.is_null() {
            *tail = Kfifo::read_out(fifo).wrapping_add(recsize as c_uint);
        }
        n.min(peek_n(fifo, recsize))
    }
}

/// # Safety
/// As for __kfifo_out_peek_r().
#[no_mangle]
pub unsafe extern "C" fn __kfifo_out_r(
    fifo: *mut Kfifo,
    buf: *mut c_void,
    len: c_uint,
    recsize: usize,
) -> c_uint {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if Kfifo::used(fifo) == 0 {
            return 0;
        }
        let (len, n) = out_copy_r(fifo, buf, len, recsize);
        Kfifo::advance_out(fifo, n.wrapping_add(recsize as c_uint));
        len
    }
}

/// # Safety
/// The fifo is not empty and the caller is the only reader.
#[no_mangle]
pub unsafe extern "C" fn __kfifo_skip_r(fifo: *mut Kfifo, recsize: usize) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let n = peek_n(fifo, recsize);
        Kfifo::advance_out(fifo, n.wrapping_add(recsize as c_uint));
    }
}

/// # Safety
/// `copied` is valid for writes and the caller is the only writer.
#[no_mangle]
pub unsafe extern "C" fn __kfifo_from_user_r(
    fifo: *mut Kfifo,
    from: *const c_void,
    len: c_ulong,
    copied: *mut c_uint,
    recsize: usize,
) -> c_int {
    let len = __kfifo_max_r(len as c_uint, recsize);
    let rec = recsize as c_uint;

    // SAFETY: Guaranteed by the caller.
    unsafe {
        if len as usize + recsize > Kfifo::unused(fifo) as usize {
            *copied = 0;
            return 0;
        }

        poke_n(fifo, len, recsize);

        let off = Kfifo::read_in(fifo).wrapping_add(rec);
        if copy_from_user(fifo, from, len, off, copied) != 0 {
            *copied = 0;
            return -EFAULT;
        }
        Kfifo::advance_in(fifo, len.wrapping_add(rec));
    }
    0
}

/// # Safety
/// `copied` is valid for writes and the caller is the only reader.
#[no_mangle]
pub unsafe extern "C" fn __kfifo_to_user_r(
    fifo: *mut Kfifo,
    to: *mut c_void,
    len: c_ulong,
    copied: *mut c_uint,
    recsize: usize,
) -> c_int {
    let rec = recsize as c_uint;

    // SAFETY: Guaranteed by the caller.
    unsafe {
        if Kfifo::used(fifo) == 0 {
            *copied = 0;
            return 0;
        }

        let n = peek_n(fifo, recsize);
        let len = len.min(n.into()) as c_uint;
        let off = Kfifo::read_out(fifo).wrapping_add(rec);
        if copy_to_user(fifo, to, len, off, copied) != 0 {
            *copied = 0;
            return -EFAULT;
        }
        Kfifo::advance_out(fifo, n.wrapping_add(rec));
    }
    0
}

/// # Safety
/// `sgl` has `nents` entries and the caller is the only writer.
#[no_mangle]
pub unsafe extern "C" fn __kfifo_dma_in_prepare_r(
    fifo: *mut Kfifo,
    sgl: *mut Scatterlist,
    nents: c_int,
    len: c_uint,
    recsize: usize,
    dma: u64,
) -> c_uint {
    assert!(nents != 0);

    let len = __kfifo_max_r(len, recsize);

    // SAFETY: Guaranteed by the caller.
    unsafe {
        if len as usize + recsize > Kfifo::unused(fifo) as usize {
            return 0;
        }
        let off = Kfifo::read_in(fifo).wrapping_add(recsize as c_uint);
        setup_sgl(fifo, sgl, nents, len, off, dma)
    }
}

/// # Safety
/// The fifo has space for the record and the caller is the only writer.
#[no_mangle]
pub unsafe extern "C" fn __kfifo_dma_in_finish_r(fifo: *mut Kfifo, len: c_uint, recsize: usize) {
    let len = __kfifo_max_r(len, recsize);

    // SAFETY: Guaranteed by the caller.
    unsafe {
        poke_n(fifo, len, recsize);
        Kfifo::advance_in(fifo, len.wrapping_add(recsize as c_uint));
    }
}

/// # Safety
/// `sgl` has `nents` entries and the caller is the only reader.
#[no_mangle]
pub unsafe extern "C" fn __kfifo_dma_out_prepare_r(
    fifo: *mut Kfifo,
    sgl: *mut Scatterlist,
    nents: c_int,
    len: c_uint,
    recsize: usize,
    dma: u64,
) -> c_uint {
    assert!(nents != 0);

    let len = __kfifo_max_r(len, recsize);

    // SAFETY: Guaranteed by the caller.
    unsafe {
        if len as usize + recsize > Kfifo::used(fifo) as usize {
            return 0;
        }
        let off = Kfifo::read_out(fifo).wrapping_add(recsize as c_uint);
        setup_sgl(fifo, sgl, nents, len, off, dma)
    }
}
