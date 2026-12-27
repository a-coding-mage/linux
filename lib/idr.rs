// SPDX-License-Identifier: GPL-2.0-only

use core::ffi::{c_int, c_uint, c_ulong, c_void};
use core::mem::size_of;
use core::ptr::null_mut;

use crate::layout::{ida, idr, xarray, ___GFP_LAST_BIT};
use crate::slots::{Iter, Slots};
use crate::state::{is_value, mk_value, to_value, XaState, FREE_MARK, PRESENT, RESTART, RETRY};
use crate::tree::{deref, is_internal, Node, IDR_FREE, ROOT_IS_IDR};
use crate::warn::warn_on_once;

type Gfp = c_uint;
type Slot = *mut *mut c_void;

const ENOENT: c_int = 2;
const ENOMEM: c_int = 12;
const EINVAL: c_int = 22;
const ENOSPC: c_int = 28;

const INT_MAX: usize = c_int::MAX as usize;

/// `IDR_RT_MARKER`.
const IDR_RT_MARKER: Gfp = ROOT_IS_IDR | (1 << (___GFP_LAST_BIT + IDR_FREE));

/// `BITS_PER_XA_VALUE`.
const VALUE_BITS: usize = usize::BITS as usize - 1;
/// `IDA_BITMAP_LONGS`.
const BITMAP_LONGS: usize = 128 / size_of::<usize>();
/// `IDA_BITMAP_BITS`.
const BITMAP_BITS: usize = BITMAP_LONGS * usize::BITS as usize;

/// `struct ida_bitmap`.
type Bitmap = [usize; BITMAP_LONGS];

extern "C" {
    fn radix_tree_next_chunk(root: *const xarray, iter: *mut Iter, flags: c_uint) -> Slot;
    fn radix_tree_lookup(root: *const xarray, index: usize) -> *mut c_void;
    fn radix_tree_delete_item(root: *mut xarray, index: usize, item: *mut c_void) -> *mut c_void;
    fn __radix_tree_lookup(
        root: *const xarray,
        index: usize,
        nodep: *mut *mut Node,
        slotp: *mut Slot,
    ) -> *mut c_void;
    fn __radix_tree_replace(root: *mut xarray, node: *mut Node, slot: Slot, item: *mut c_void);
    fn radix_tree_iter_replace(root: *mut xarray, iter: *const Iter, slot: Slot, item: *mut c_void);
    fn radix_tree_iter_tag_clear(root: *mut xarray, iter: *const Iter, tag: c_uint);
    fn radix_tree_tag_get(root: *const xarray, index: usize, tag: c_uint) -> c_int;
    fn idr_get_free(root: *mut xarray, iter: *mut Iter, gfp: Gfp, max: usize) -> Slot;

    fn xas_load(xas: *mut XaState) -> *mut c_void;
    fn xas_store(xas: *mut XaState, entry: *mut c_void) -> *mut c_void;
    fn xas_find(xas: *mut XaState, max: usize) -> *mut c_void;
    fn xas_find_marked(xas: *mut XaState, max: usize, mark: c_uint) -> *mut c_void;
    fn xas_set_mark(xas: *const XaState, mark: c_uint);
    fn xas_clear_mark(xas: *const XaState, mark: c_uint);
    fn xas_nomem(xas: *mut XaState, gfp: Gfp) -> bool;
    fn xa_find(xa: *mut xarray, index: *mut usize, max: usize, filter: c_uint) -> *mut c_void;

    fn kfree(object: *const c_void);

    // The lock, the allocator and the message, in idr_helpers.c.
    fn lupos_ida_lock(xa: *mut xarray) -> c_ulong;
    fn lupos_ida_unlock(xa: *mut xarray, flags: c_ulong);
    fn lupos_ida_bitmap_alloc(gfp: Gfp) -> *mut Bitmap;
    fn lupos_ida_bitmap_alloc_nowait() -> *mut Bitmap;
    fn lupos_ida_warn_free(id: c_uint);
}

/// `radix_tree_next_chunk()`, for the iterator.
///
/// # Safety
/// The caller is in an RCU read side section or excludes writers.
pub(crate) unsafe fn next_chunk(root: *const xarray, iter: &mut Iter, flags: c_uint) -> Slot {
    // SAFETY: Guaranteed by the caller.
    unsafe { radix_tree_next_chunk(root, iter, flags) }
}

/// Allocate an ID.
///
/// Allocates an unused ID in the range specified by `nextid` and `max`.
/// Note that `max` is inclusive whereas the `end` parameter to idr_alloc()
/// is exclusive. The new ID is assigned to `nextid` before the pointer
/// is inserted into the IDR, so if `nextid` points into the object pointed
/// to by `ptr`, a concurrent lookup will not find an uninitialised ID.
///
/// The caller should provide their own locking to ensure that two
/// concurrent modifications to the IDR are not possible. Read-only
/// accesses to the IDR may be done under the RCU read lock or may
/// exclude simultaneous writers.
///
/// Return: 0 if an ID was allocated, -ENOMEM if memory allocation failed,
/// or -ENOSPC if no free IDs could be found. If an error occurred,
/// `nextid` is unchanged.
///
/// # Safety
/// `idr` and `nextid` are valid and the caller excludes writers.
#[no_mangle]
pub unsafe extern "C" fn idr_alloc_u32(
    idr: *mut idr,
    ptr: *mut c_void,
    nextid: *mut u32,
    max: usize,
    gfp: Gfp,
) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let root = &raw mut (*idr).idr_rt;
        let base = (*idr).idr_base;

        if warn_on_once!((*root).xa_flags & ROOT_IS_IDR == 0) {
            (*root).xa_flags |= IDR_RT_MARKER;
        }
        if max < base as usize {
            return -ENOSPC;
        }

        let mut iter = Iter::new((*nextid).saturating_sub(base) as usize);
        let slot = idr_get_free(root, &mut iter, gfp, max - base as usize);
        // IS_ERR()
        if slot as usize >= -4095isize as usize {
            return slot as isize as c_int;
        }

        *nextid = (iter.index as u32).wrapping_add(base);
        // there is a memory barrier inside radix_tree_iter_replace()
        radix_tree_iter_replace(root, &iter, slot, ptr);
        radix_tree_iter_tag_clear(root, &iter, IDR_FREE);
    }
    0
}

/// The inclusive maximum for an exclusive `end`, where <= 0 is one larger than
/// INT_MAX.
fn inclusive(end: c_int) -> usize {
    if end > 0 {
        end as usize - 1
    } else {
        INT_MAX
    }
}

/// Allocate an ID.
///
/// Allocates an unused ID in the range specified by `start` and `end`. If
/// `end` is <= 0, it is treated as one larger than INT_MAX. This allows
/// callers to use `start` + N as `end` as long as N is within integer range.
///
/// The caller should provide their own locking to ensure that two
/// concurrent modifications to the IDR are not possible. Read-only
/// accesses to the IDR may be done under the RCU read lock or may
/// exclude simultaneous writers.
///
/// Return: The newly allocated ID, -ENOMEM if memory allocation failed,
/// or -ENOSPC if no free IDs could be found.
///
/// # Safety
/// `idr` is valid and the caller excludes writers.
#[no_mangle]
pub unsafe extern "C" fn idr_alloc(
    idr: *mut idr,
    ptr: *mut c_void,
    start: c_int,
    end: c_int,
    gfp: Gfp,
) -> c_int {
    let mut id = start as u32;

    if warn_on_once!(start < 0) {
        return -EINVAL;
    }

    // SAFETY: Guaranteed by the caller.
    let ret = unsafe { idr_alloc_u32(idr, ptr, &mut id, inclusive(end), gfp) };
    if ret != 0 {
        return ret;
    }
    id as c_int
}

/// Allocate an ID cyclically.
///
/// Allocates an unused ID in the range specified by `start` and `end`. If
/// `end` is <= 0, it is treated as one larger than INT_MAX. This allows
/// callers to use `start` + N as `end` as long as N is within integer range.
/// The search for an unused ID will start at the last ID allocated and will
/// wrap around to `start` if no free IDs are found before reaching `end`.
///
/// The caller should provide their own locking to ensure that two
/// concurrent modifications to the IDR are not possible. Read-only
/// accesses to the IDR may be done under the RCU read lock or may
/// exclude simultaneous writers.
///
/// Return: The newly allocated ID, -ENOMEM if memory allocation failed,
/// or -ENOSPC if no free IDs could be found.
///
/// # Safety
/// `idr` is valid and the caller excludes writers.
#[no_mangle]
pub unsafe extern "C" fn idr_alloc_cyclic(
    idr: *mut idr,
    ptr: *mut c_void,
    start: c_int,
    end: c_int,
    gfp: Gfp,
) -> c_int {
    let max = inclusive(end);

    // SAFETY: Guaranteed by the caller.
    unsafe {
        let mut id = (*idr).idr_next;
        if (id as c_int) < start {
            id = start as u32;
        }

        let mut err = idr_alloc_u32(idr, ptr, &mut id, max, gfp);
        if err == -ENOSPC && id > start as u32 {
            id = start as u32;
            err = idr_alloc_u32(idr, ptr, &mut id, max, gfp);
        }
        if err != 0 {
            return err;
        }

        (*idr).idr_next = id.wrapping_add(1);
        id as c_int
    }
}

/// Remove an ID from the IDR.
///
/// Removes this ID from the IDR. If the ID was not previously in the IDR,
/// this function returns NULL.
///
/// Since this function modifies the IDR, the caller should provide their
/// own locking to ensure that concurrent modification of the same IDR is
/// not possible.
///
/// Return: The pointer formerly associated with this ID.
///
/// # Safety
/// `idr` is valid and the caller excludes writers.
#[no_mangle]
pub unsafe extern "C" fn idr_remove(idr: *mut idr, id: usize) -> *mut c_void {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let index = id.wrapping_sub((*idr).idr_base as usize);
        radix_tree_delete_item(&raw mut (*idr).idr_rt, index, null_mut())
    }
}

/// Return pointer for given ID.
///
/// Looks up the pointer associated with this ID. A NULL pointer may
/// indicate that `id` is not allocated or that the NULL pointer was
/// associated with this ID.
///
/// This function can be called under rcu_read_lock(), given that the leaf
/// pointers lifetimes are correctly managed.
///
/// Return: The pointer associated with this ID.
///
/// # Safety
/// `idr` is valid. The caller is in an RCU read side section or excludes writers.
#[no_mangle]
pub unsafe extern "C" fn idr_find(idr: *const idr, id: usize) -> *mut c_void {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let index = id.wrapping_sub((*idr).idr_base as usize);
        radix_tree_lookup(&raw const (*idr).idr_rt, index)
    }
}

/// Iterate through all stored pointers.
///
/// The callback function will be called for each entry in `idr`, passing
/// the ID, the entry and `data`.
///
/// If `func` returns anything other than 0, the iteration stops and that
/// value is returned from this function.
///
/// idr_for_each() can be called concurrently with idr_alloc() and
/// idr_remove() if protected by RCU. Newly added entries may not be
/// seen and deleted entries may be seen, but adding and removing entries
/// will not cause other entries to be skipped, nor spurious ones to be seen.
///
/// # Safety
/// `idr` is valid and `func` can be called. The caller is in an RCU read side section
/// or excludes writers.
#[no_mangle]
pub unsafe extern "C" fn idr_for_each(
    idr: *const idr,
    func: unsafe extern "C" fn(c_int, *mut c_void, *mut c_void) -> c_int,
    data: *mut c_void,
) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        // As in C, a large base is negative here.
        let base = (*idr).idr_base as c_int as usize;
        let mut slots = Slots::new(&raw const (*idr).idr_rt, 0, 0);

        loop {
            let slot = slots.next();
            if slot.is_null() {
                break;
            }
            let id = slots.iter.index.wrapping_add(base);
            if warn_on_once!(id > INT_MAX) {
                break;
            }
            let ret = func(id as c_int, deref(slot), data);
            if ret != 0 {
                return ret;
            }
        }
    }
    0
}

/// Find next populated entry.
///
/// Returns the next populated entry in the tree with an ID greater than
/// or equal to the value pointed to by `nextid`. On exit, `nextid` is updated
/// to the ID of the found value. To use in a loop, the value pointed to by
/// nextid must be incremented by the user.
///
/// # Safety
/// `idr` and `nextid` are valid. The caller is in an RCU read side section or
/// excludes writers.
#[no_mangle]
pub unsafe extern "C" fn idr_get_next_ul(idr: *mut idr, nextid: *mut usize) -> *mut c_void {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let base = (*idr).idr_base as usize;
        let head = &raw mut (*idr).idr_rt.xa_head;
        let mut slots = Slots::new(&raw const (*idr).idr_rt, (*nextid).saturating_sub(base), 0);

        loop {
            let slot = slots.next();
            if slot.is_null() {
                return null_mut();
            }
            let entry = deref(slot);
            if entry.is_null() {
                continue;
            }
            if !is_internal(entry) || (slot != head && entry != RETRY) {
                *nextid = slots.iter.index.wrapping_add(base);
                return entry;
            }
            slots.retry();
        }
    }
}

/// Find next populated entry.
///
/// Returns the next populated entry in the tree with an ID greater than
/// or equal to the value pointed to by `nextid`. On exit, `nextid` is updated
/// to the ID of the found value. To use in a loop, the value pointed to by
/// nextid must be incremented by the user.
///
/// # Safety
/// `idr` and `nextid` are valid. The caller is in an RCU read side section or
/// excludes writers.
#[no_mangle]
pub unsafe extern "C" fn idr_get_next(idr: *mut idr, nextid: *mut c_int) -> *mut c_void {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let mut id = *nextid as usize;
        let entry = idr_get_next_ul(idr, &mut id);

        if warn_on_once!(id > INT_MAX) {
            return null_mut();
        }
        *nextid = id as c_int;
        entry
    }
}

/// Replace pointer for given ID.
///
/// Replace the pointer registered with an ID and return the old value.
/// This function can be called under the RCU read lock concurrently with
/// idr_alloc() and idr_remove() (as long as the ID being removed is not
/// the one being replaced!).
///
/// Returns: the old value on success. -ENOENT indicates that `id` was not
/// found. -EINVAL indicates that `ptr` was not valid.
///
/// # Safety
/// `idr` is valid, and nothing removes this ID.
#[no_mangle]
pub unsafe extern "C" fn idr_replace(idr: *mut idr, ptr: *mut c_void, id: usize) -> *mut c_void {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let root = &raw mut (*idr).idr_rt;
        let index = id.wrapping_sub((*idr).idr_base as usize);
        let mut node = null_mut();
        let mut slot = null_mut();

        let entry = __radix_tree_lookup(root, index, &mut node, &mut slot);
        if slot.is_null() || radix_tree_tag_get(root, index, IDR_FREE) != 0 {
            // ERR_PTR()
            return -ENOENT as isize as *mut c_void;
        }

        __radix_tree_replace(root, node, slot, ptr);
        entry
    }
}

// Developer's notes:
//
// The IDA uses the functionality provided by the XArray to store bitmaps in
// each entry. The XA_FREE_MARK is only cleared when all bits in the bitmap
// have been set.
//
// I considered telling the XArray that each slot is an order-10 node
// and indexing by bit number, but the XArray can't allow a single multi-index
// entry in the head, which would significantly increase memory consumption
// for the IDA. So instead we divide the index by the number of bits in the
// leaf bitmap before doing a radix tree lookup.
//
// As an optimisation, if there are only a few low bits set in any given
// leaf, instead of allocating a 128-byte bitmap, we store the bits
// as a value entry. Value entries never have the XA_FREE_MARK cleared
// because we can always convert them into a bitmap entry.
//
// It would be possible to optimise further; once we've run out of a
// single 128-byte bitmap, we currently switch to a 576-byte node, put
// the 128-byte bitmap in the first entry and then start allocating extra
// 128-byte entries. We could instead use the 512 bytes of the node's
// data as a bitmap before moving to that scheme. I do not believe this
// is a worthwhile optimisation; Rasmus Villemoes surveyed the current
// users of the IDA and almost none of them use more than 1024 entries.
// Those that do use more than the 8192 IDs that the 512 bytes would
// provide.
//
// The IDA always uses a lock to alloc/free. If we add a 'test_bit'
// equivalent, it will still need locking. Going to RCU lookup would require
// using RCU to free bitmaps, and that's not trivial without embedding an
// RCU head in the bitmap, which adds a 2-pointer overhead to each 128-byte
// bitmap, which is excessive.

impl XaState {
    /// The ID for a bit of the current entry.
    fn id(&self, bit: usize) -> usize {
        self.index.wrapping_mul(BITMAP_BITS).wrapping_add(bit)
    }
}

/// `find_next_bit()`, or with `invert` `find_next_zero_bit()`: a bit from `bit`, or
/// `size` if there is none.
#[inline(always)]
fn next_bit(words: &[usize], size: usize, bit: usize, invert: bool) -> usize {
    const BITS: usize = usize::BITS as usize;
    let flip = if invert { !0 } else { 0 };
    let mut mask = !0 << (bit % BITS);
    let mut i = bit / BITS;

    while i < words.len() {
        let found = (words[i] ^ flip) & mask;
        if found != 0 {
            return (i * BITS + found.trailing_zeros() as usize).min(size);
        }
        mask = !0;
        i += 1;
    }
    size
}

/// What became of an attempt to allocate an ID with the lock held.
enum Attempt {
    /// This entry has the bit, unless the state has an error.
    Stored(*mut c_void, usize),
    /// A bitmap is needed, which must be allocated without the lock.
    NeedBitmap,
    /// There are no free IDs.
    Full,
}

/// Find and take a free ID.
///
/// # Safety
/// The array of `xas` is that of a valid IDA and locked. `alloc` is null or an unused
/// bitmap.
unsafe fn take_id(xas: &mut XaState, min: usize, max: usize, alloc: *mut Bitmap) -> Attempt {
    let new_bitmap = || {
        if !alloc.is_null() {
            return alloc;
        }
        // SAFETY: This can be called with the lock.
        unsafe { lupos_ida_bitmap_alloc_nowait() }
    };
    let mut bit = min % BITMAP_BITS;

    // SAFETY: Guaranteed by the caller. The entries of an IDA are values and bitmaps.
    unsafe {
        loop {
            let mut entry = xas_find_marked(xas, max / BITMAP_BITS, FREE_MARK);
            if xas.index > min / BITMAP_BITS {
                bit = 0;
            }
            if xas.id(bit) > max {
                return Attempt::Full;
            }

            if is_value(entry) {
                let value = to_value(entry);

                if bit < VALUE_BITS {
                    bit = next_bit(&[value], VALUE_BITS, bit, true);
                    if xas.id(bit) > max {
                        return Attempt::Full;
                    }
                    if bit < VALUE_BITS {
                        xas_store(xas, mk_value(value | 1 << bit));
                        return Attempt::Stored(entry, bit);
                    }
                }
                let bitmap = new_bitmap();
                if bitmap.is_null() {
                    return Attempt::NeedBitmap;
                }
                (*bitmap)[0] = value;
                entry = bitmap.cast();
                xas_store(xas, entry);
                if xas.error() != 0 {
                    (*bitmap)[0] = 0;
                    return Attempt::Stored(entry, bit);
                }
            }

            if !entry.is_null() {
                let bitmap = &mut *entry.cast::<Bitmap>();

                bit = next_bit(bitmap, BITMAP_BITS, bit, true);
                if xas.id(bit) > max {
                    return Attempt::Full;
                }
                if bit == BITMAP_BITS {
                    continue;
                }

                bitmap[bit / usize::BITS as usize] |= 1 << (bit % usize::BITS as usize);
                if next_bit(bitmap, BITMAP_BITS, 0, true) == BITMAP_BITS {
                    xas_clear_mark(xas, FREE_MARK);
                }
                return Attempt::Stored(entry, bit);
            }

            if bit < VALUE_BITS {
                entry = mk_value(1 << bit);
            } else {
                let bitmap = new_bitmap();
                if bitmap.is_null() {
                    return Attempt::NeedBitmap;
                }
                (*bitmap)[bit / usize::BITS as usize] |= 1 << (bit % usize::BITS as usize);
                entry = bitmap.cast();
            }
            xas_store(xas, entry);
            return Attempt::Stored(entry, bit);
        }
    }
}

/// Allocate an unused ID.
///
/// Allocate an ID between `min` and `max`, inclusive. The allocated ID will
/// not exceed INT_MAX, even if `max` is larger.
///
/// Context: Any context. It is safe to call this function without
/// locking in your code.
/// Return: The allocated ID, or -ENOMEM if memory could not be allocated,
/// or -ENOSPC if there are no free IDs.
///
/// # Safety
/// `ida` is valid.
#[no_mangle]
pub unsafe extern "C" fn ida_alloc_range(
    ida: *mut ida,
    min: c_uint,
    max: c_uint,
    gfp: Gfp,
) -> c_int {
    if (min as c_int) < 0 {
        return -ENOSPC;
    }
    let (min, max) = (min as usize, (max as usize).min(INT_MAX));

    // SAFETY: Guaranteed by the caller. The array is only used with its lock.
    unsafe {
        let xa = &raw mut (*ida).xa;
        let mut xas = XaState::new(xa, min / BITMAP_BITS);
        let mut alloc: *mut Bitmap = null_mut();

        loop {
            let flags = lupos_ida_lock(xa);
            let attempt = take_id(&mut xas, min, max, alloc);
            lupos_ida_unlock(xa, flags);

            match attempt {
                Attempt::Stored(entry, bit) => {
                    if xas_nomem(&mut xas, gfp) {
                        xas.index = min / BITMAP_BITS;
                        continue;
                    }
                    if entry != alloc.cast() {
                        kfree(alloc.cast());
                    }
                    let error = xas.error();
                    if error != 0 {
                        return error;
                    }
                    return xas.id(bit) as c_int;
                }
                Attempt::NeedBitmap => {
                    alloc = lupos_ida_bitmap_alloc(gfp);
                    if alloc.is_null() {
                        return -ENOMEM;
                    }
                    // xas_set()
                    xas.index = min / BITMAP_BITS;
                    xas.node = RESTART;
                }
                Attempt::Full => {
                    kfree(alloc.cast());
                    return -ENOSPC;
                }
            }
        }
    }
}

/// Get the lowest used ID.
///
/// Get the lowest used ID between `min` and `max`, inclusive. The returned
/// ID will not exceed INT_MAX, even if `max` is larger.
///
/// Context: Any context. Takes and releases the xa_lock.
/// Return: The lowest used ID, or errno if no used ID is found.
///
/// # Safety
/// `ida` is valid.
#[no_mangle]
pub unsafe extern "C" fn ida_find_first_range(ida: *mut ida, min: c_uint, max: c_uint) -> c_int {
    if (min as c_int) < 0 {
        return -EINVAL;
    }
    let (min, max) = (min as usize, (max as usize).min(INT_MAX));

    let mut index = min / BITMAP_BITS;
    let mut bit = min % BITMAP_BITS;

    // SAFETY: Guaranteed by the caller. The array is only used with its lock.
    unsafe {
        let xa = &raw mut (*ida).xa;
        let flags = lupos_ida_lock(xa);

        let entry = xa_find(xa, &mut index, max / BITMAP_BITS, PRESENT);
        if index > min / BITMAP_BITS {
            bit = 0;
        }
        if entry.is_null() || index * BITMAP_BITS + bit > max {
            lupos_ida_unlock(xa, flags);
            return -ENOENT;
        }

        let size;
        if is_value(entry) {
            size = VALUE_BITS;
            bit = next_bit(&[to_value(entry)], size, bit, false);
        } else {
            size = BITMAP_BITS;
            bit = next_bit(&*entry.cast::<Bitmap>(), size, bit, false);
        }

        lupos_ida_unlock(xa, flags);

        let id = index * BITMAP_BITS + bit;
        if bit == size || id > max {
            return -ENOENT;
        }
        id as c_int
    }
}

/// Clear the bit of an ID, and tell whether it was set.
///
/// # Safety
/// The array of `xas` is that of a valid IDA and locked.
unsafe fn release_id(xas: &mut XaState, bit: usize) -> bool {
    // SAFETY: Guaranteed by the caller. The entries of an IDA are values and bitmaps.
    unsafe {
        let entry = xas_load(xas);

        if is_value(entry) {
            let value = to_value(entry);
            if bit >= VALUE_BITS || value & 1 << bit == 0 {
                return false;
            }
            let value = value & !(1 << bit);
            xas_store(
                xas,
                if value == 0 {
                    null_mut()
                } else {
                    mk_value(value)
                },
            );
            return true;
        }

        if entry.is_null() {
            return false;
        }
        let bitmap = &mut *entry.cast::<Bitmap>();
        let word = &mut bitmap[bit / usize::BITS as usize];
        let mask = 1 << (bit % usize::BITS as usize);
        if *word & mask == 0 {
            return false;
        }
        *word &= !mask;
        xas_set_mark(xas, FREE_MARK);
        if next_bit(bitmap, BITMAP_BITS, 0, false) == BITMAP_BITS {
            kfree(entry);
            xas_store(xas, null_mut());
        }
    }
    true
}

/// Release an allocated ID.
///
/// Context: Any context. It is safe to call this function without
/// locking in your code.
///
/// # Safety
/// `ida` is valid.
#[no_mangle]
pub unsafe extern "C" fn ida_free(ida: *mut ida, id: c_uint) {
    if (id as c_int) < 0 {
        return;
    }

    // SAFETY: Guaranteed by the caller. The array is only used with its lock.
    unsafe {
        let xa = &raw mut (*ida).xa;
        let mut xas = XaState::new(xa, id as usize / BITMAP_BITS);

        let flags = lupos_ida_lock(xa);
        let released = release_id(&mut xas, id as usize % BITMAP_BITS);
        lupos_ida_unlock(xa, flags);
        if !released {
            lupos_ida_warn_free(id);
        }
    }
}

/// Free all IDs.
///
/// Calling this function frees all IDs and releases all resources used
/// by an IDA. When this call returns, the IDA is empty and can be reused
/// or freed. If the IDA is already empty, there is no need to call this
/// function.
///
/// Context: Any context. It is safe to call this function without
/// locking in your code.
///
/// # Safety
/// `ida` is valid.
#[no_mangle]
pub unsafe extern "C" fn ida_destroy(ida: *mut ida) {
    // SAFETY: Guaranteed by the caller. The array is only used with its lock, and its
    // entries are values and bitmaps.
    unsafe {
        let xa = &raw mut (*ida).xa;
        let mut xas = XaState::new(xa, 0);

        let flags = lupos_ida_lock(xa);
        loop {
            let entry = xas_find(&mut xas, usize::MAX);
            if entry.is_null() {
                break;
            }
            if !is_value(entry) {
                kfree(entry);
            }
            xas_store(&mut xas, null_mut());
        }
        lupos_ida_unlock(xa, flags);
    }
}
