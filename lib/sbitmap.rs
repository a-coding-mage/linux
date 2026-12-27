// SPDX-License-Identifier: GPL-2.0-only
/*
 * Copyright (C) 2016 Facebook
 * Copyright (C) 2013-2014 Jens Axboe
 */

use core::ffi::{c_char, c_int, c_uint, c_void};
use core::mem::{align_of, size_of};
use core::ptr::null_mut;
use core::sync::atomic::Ordering::{Acquire, Relaxed, SeqCst};
use core::sync::atomic::{compiler_fence, AtomicU32, AtomicUsize};

use crate::barrier::smp_mb;
use crate::layout::{
    sbitmap, sbitmap_queue, sbitmap_word, sbq_wait, sbq_wait_state, seq_file, wait_queue_entry,
    wait_queue_head,
};
use crate::list::{list_del_init, list_empty, ListHead};
use crate::percpu::{per_cpu_ptr, possible_cpus, raw_cpu_id, this_cpu_read, this_cpu_write};
use crate::warn::warn_on_once;

type Gfp = c_uint;

const ENOMEM: c_int = 12;
const EINVAL: c_int = 22;
const TASK_NORMAL: c_uint = 3;

const BITS: c_uint = usize::BITS;

/// `SBQ_WAIT_QUEUES`.
const WAIT_QUEUES: usize = 8;
/// `SBQ_WAKE_BATCH`.
const WAKE_BATCH: c_uint = 8;

/// "No bit is free" for a caller in C.
const NONE: c_uint = c_uint::MAX;

// The lockdep structures inside these types are empty without lockdep.
#[allow(improper_ctypes)]
extern "C" {
    fn free_percpu(p: *mut c_void);
    fn kvfree(p: *const c_void);

    fn __wake_up(head: *mut wait_queue_head, mode: c_uint, nr: c_int, key: *mut c_void) -> c_int;
    fn add_wait_queue(head: *mut wait_queue_head, entry: *mut wait_queue_entry);
    fn prepare_to_wait_exclusive(
        head: *mut wait_queue_head,
        entry: *mut wait_queue_entry,
        state: c_int,
    ) -> bool;
    fn finish_wait(head: *mut wait_queue_head, entry: *mut wait_queue_entry);

    fn seq_printf(m: *mut seq_file, fmt: *const c_char, ...);
    fn seq_putc(m: *mut seq_file, c: c_char);
    fn __seq_puts(m: *mut seq_file, s: *const c_char);

    // The allocators, which also initialise the locks and the wait queues, the lock of
    // a word and the random numbers, in sbitmap_helpers.c.
    fn lupos_sbitmap_alloc_hint(flags: Gfp) -> *mut c_uint;
    fn lupos_sbitmap_alloc_map(nr: c_uint, flags: Gfp, node: c_int) -> *mut sbitmap_word;
    fn lupos_sbitmap_alloc_ws(flags: Gfp, node: c_int) -> *mut sbq_wait_state;
    fn lupos_sbitmap_lock(map: *mut sbitmap_word) -> usize;
    fn lupos_sbitmap_unlock(map: *mut sbitmap_word, flags: usize);
    fn lupos_sbitmap_random_below(ceil: c_uint) -> c_uint;
}

/// `smp_mb__before_atomic()` and `smp_mb__after_atomic()`: the locked instructions of
/// x86 are full barriers, so only the compiler needs to be told.
#[inline(always)]
fn atomic_barrier() {
    compiler_fence(SeqCst);
}

/// An `atomic_t`.
///
/// # Safety
/// `v` points to a valid `atomic_t`.
#[inline(always)]
unsafe fn atomic<'a, T>(v: *mut T) -> &'a AtomicU32 {
    const { assert!(size_of::<T>() == 4 && align_of::<T>() == 4) };
    // SAFETY: Guaranteed by the caller.
    unsafe { AtomicU32::from_ptr(v.cast()) }
}

/// An `unsigned long` that is changed atomically.
///
/// # Safety
/// `v` is valid.
#[inline(always)]
unsafe fn atomic_long<'a>(v: *mut usize) -> &'a AtomicUsize {
    // SAFETY: Guaranteed by the caller.
    unsafe { AtomicUsize::from_ptr(v.cast()) }
}

/// A word with the lowest bits set. There is at least one, and at most `BITS`.
#[inline(always)]
fn low_bits(nr: c_uint) -> usize {
    (!0usize).wrapping_shr(BITS.wrapping_sub(nr))
}

/// The operations on a bitmap.
///
/// # Safety
/// For each function, `sb` is an initialised bitmap, and `index` is less than its
/// number of words.
trait Bitmap {
    unsafe fn word_of(self, index: c_uint) -> *mut sbitmap_word;
    unsafe fn index(self, nr: c_uint) -> c_uint;
    unsafe fn bit(self, nr: c_uint) -> c_uint;
    unsafe fn word_depth(self, index: c_uint) -> c_uint;
}

impl Bitmap for *mut sbitmap {
    #[inline(always)]
    unsafe fn word_of(self, index: c_uint) -> *mut sbitmap_word {
        // SAFETY: Guaranteed by the caller.
        unsafe { (*self).map.add(index as usize) }
    }

    /// `SB_NR_TO_INDEX()`.
    #[inline(always)]
    unsafe fn index(self, nr: c_uint) -> c_uint {
        // SAFETY: Guaranteed by the caller.
        nr.wrapping_shr(unsafe { (*self).shift })
    }

    /// `SB_NR_TO_BIT()`.
    #[inline(always)]
    unsafe fn bit(self, nr: c_uint) -> c_uint {
        // SAFETY: Guaranteed by the caller.
        nr & 1u32.wrapping_shl(unsafe { (*self).shift }).wrapping_sub(1)
    }

    /// `__map_depth()`.
    #[inline(always)]
    unsafe fn word_depth(self, index: c_uint) -> c_uint {
        // SAFETY: Guaranteed by the caller.
        let sb = unsafe { &*self };
        if index == sb.map_nr.wrapping_sub(1) {
            return sb.depth.wrapping_sub(index.wrapping_shl(sb.shift));
        }
        1u32.wrapping_shl(sb.shift)
    }
}

/// `sbitmap_calculate_shift()`.
fn calculate_shift(depth: c_uint) -> c_uint {
    let mut shift = BITS.ilog2();

    // If the bitmap is small, shrink the number of bits per word so
    // we spread over a few cachelines, at least. If less than 4
    // bits, just forget about it, it's not going to work optimally
    // anyway.
    if depth >= 4 {
        while 4 << shift > depth {
            shift -= 1;
        }
    }
    shift
}

/// `init_alloc_hint()`.
///
/// # Safety
/// `sb` is valid.
unsafe fn init_alloc_hint(sb: *mut sbitmap, flags: Gfp) -> bool {
    // SAFETY: Guaranteed by the caller. The hints are only used here so far.
    unsafe {
        let depth = (*sb).depth;

        (*sb).alloc_hint = lupos_sbitmap_alloc_hint(flags);
        if (*sb).alloc_hint.is_null() {
            return false;
        }

        if depth != 0 && !(*sb).round_robin {
            for cpu in possible_cpus() {
                *per_cpu_ptr((*sb).alloc_hint, cpu) = lupos_sbitmap_random_below(depth);
            }
        }
        true
    }
}

/// `update_alloc_hint_before_get()`.
///
/// # Safety
/// `sb` is valid and has hints.
#[inline(always)]
unsafe fn hint_before_get(sb: *mut sbitmap, depth: c_uint) -> c_uint {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let var = (*sb).alloc_hint.cast::<i32>();
        let mut hint = this_cpu_read(var) as c_uint;

        if hint >= depth {
            hint = if depth != 0 {
                lupos_sbitmap_random_below(depth)
            } else {
                0
            };
            this_cpu_write(var, hint as i32);
        }
        hint
    }
}

/// `update_alloc_hint_after_get()`.
///
/// # Safety
/// `sb` is valid and has hints.
#[inline(always)]
unsafe fn hint_after_get(sb: *mut sbitmap, depth: c_uint, hint: c_uint, nr: c_uint) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let var = (*sb).alloc_hint.cast::<i32>();

        if nr == NONE {
            // If the map is full, a hint won't do us much good.
            this_cpu_write(var, 0);
        } else if nr == hint || (*sb).round_robin {
            // Only update the hint if we used it.
            let mut hint = nr.wrapping_add(1);
            if hint >= depth.wrapping_sub(1) {
                hint = 0;
            }
            this_cpu_write(var, hint as i32);
        }
    }
}

/// `sbitmap_deferred_clear()`: see if we have deferred clears that we can batch move.
///
/// # Safety
/// `map` is a word of a bitmap, and `depth` at most its number of bits.
unsafe fn deferred_clear(
    map: *mut sbitmap_word,
    depth: c_uint,
    alloc_hint: c_uint,
    wrap: bool,
) -> bool {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let flags = lupos_sbitmap_lock(map);
        let word = atomic_long(&raw mut (*map).word);
        let cleared = atomic_long(&raw mut (*map).cleared);

        let again = if cleared.load(Relaxed) != 0 {
            // First get a stable cleared mask, setting the old mask to 0.
            let mask = cleared.swap(0, SeqCst);

            // Now clear the masked bits in our free word
            word.fetch_and(!mask, Relaxed);
            true
        } else if depth == 0 {
            false
        } else {
            let mut mask = low_bits(depth);

            // The current behavior is to always retry after moving
            // ->cleared to word, and we change it to retry in case
            // of any free bits. To avoid an infinite loop, we need
            // to take wrap & alloc_hint into account, otherwise a
            // soft lockup may occur.
            if !wrap && alloc_hint != 0 {
                mask &= (!0usize).wrapping_shl(alloc_hint);
            }
            word.load(Relaxed) & mask != mask
        };

        lupos_sbitmap_unlock(map, flags);
        again
    }
}

/// `__sbitmap_get_word()`: take a free bit of the word, from `hint`.
///
/// # Safety
/// `word` is valid and has `depth` bits.
#[inline]
unsafe fn get_word(word: *mut usize, depth: c_uint, mut hint: c_uint, wrap: bool) -> c_uint {
    // SAFETY: Guaranteed by the caller.
    let word = unsafe { atomic_long(word) };
    // don't wrap if starting from 0
    let wrap = wrap && hint != 0;

    loop {
        let free = if hint < depth {
            !word.load(Relaxed) & low_bits(depth) & (!0usize).wrapping_shl(hint)
        } else {
            0
        };
        if free == 0 {
            // We started with an offset, and we didn't reset the
            // offset to 0 in a failure case, so start from 0 to
            // exhaust the map.
            if hint != 0 && wrap {
                hint = 0;
                continue;
            }
            return NONE;
        }

        let nr = free.trailing_zeros();
        let bit = 1usize.wrapping_shl(nr);
        if word.fetch_or(bit, Acquire) & bit == 0 {
            return nr;
        }

        hint = nr + 1;
        if hint >= depth - 1 {
            hint = 0;
        }
    }
}

/// `sbitmap_find_bit_in_word()`.
///
/// # Safety
/// `map` is a word of a bitmap, and `depth` at most its number of bits.
#[inline]
unsafe fn find_bit_in_word(
    map: *mut sbitmap_word,
    depth: c_uint,
    alloc_hint: c_uint,
    wrap: bool,
) -> c_uint {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        loop {
            let nr = get_word(&raw mut (*map).word, depth, alloc_hint, wrap);
            if nr != NONE || !deferred_clear(map, depth, alloc_hint, wrap) {
                return nr;
            }
        }
    }
}

/// `__map_depth_with_shallow()`.
///
/// # Safety
/// As for `Bitmap`.
#[inline]
unsafe fn word_depth_with_shallow(sb: *mut sbitmap, index: c_uint, shallow: c_uint) -> c_uint {
    // SAFETY: Guaranteed by the caller.
    let (word_depth, depth) = unsafe { (sb.word_depth(index), (*sb).depth) };
    if shallow >= depth {
        return word_depth;
    }

    let product = word_depth.wrapping_mul(shallow);
    let remainder = product % depth;
    product / depth + c_uint::from(remainder >= index.wrapping_add(1).wrapping_mul(word_depth))
}

/// `sbitmap_find_bit()`.
///
/// # Safety
/// As for `Bitmap`.
#[inline]
unsafe fn find_bit(
    sb: *mut sbitmap,
    shallow_depth: c_uint,
    mut index: c_uint,
    mut alloc_hint: c_uint,
    wrap: bool,
) -> c_uint {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let mut i = 0;
        while i < (*sb).map_nr {
            let depth = word_depth_with_shallow(sb, index, shallow_depth);

            if depth != 0 {
                let nr = find_bit_in_word(sb.word_of(index), depth, alloc_hint, wrap);
                if nr != NONE {
                    return nr.wrapping_add(index.wrapping_shl((*sb).shift));
                }
            }

            // Jump to next index.
            alloc_hint = 0;
            index = index.wrapping_add(1);
            if index >= (*sb).map_nr {
                index = 0;
            }
            i += 1;
        }
    }
    NONE
}

/// `sbitmap_get()` and `sbitmap_get_shallow()`: without a shallow depth, all bits may be
/// used.
///
/// # Safety
/// `sb` is an initialised bitmap.
#[inline(always)]
unsafe fn get(sb: *mut sbitmap, shallow_depth: Option<c_uint>) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if warn_on_once!((*sb).alloc_hint.is_null()) {
            return -1;
        }

        let depth = (&raw const (*sb).depth).read_volatile();
        let hint = hint_before_get(sb, depth);
        let index = sb.index(hint);
        let nr = match shallow_depth {
            Some(shallow_depth) => find_bit(sb, shallow_depth, index, sb.bit(hint), true),
            // Unless we're doing round robin tag allocation, just use the
            // alloc_hint to find the right word index. No point in looping
            // twice in find_next_zero_bit() for that case.
            None if (*sb).round_robin => find_bit(sb, c_uint::MAX, index, sb.bit(hint), false),
            None => find_bit(sb, c_uint::MAX, index, 0, true),
        };
        hint_after_get(sb, depth, hint, nr);
        nr as c_int
    }
}

/// Initialize a bitmap on a specific memory node.
///
/// `depth` is the number of bits to allocate, and `shift` the number of bits per word
/// as a power of two, or negative to choose one. If `round_robin` is true, bits are
/// allocated in strict round-robin order. If `alloc_hint` is true, a hint is kept for
/// each CPU.
///
/// Return: Zero on success or negative errno on failure.
///
/// # Safety
/// `sb` is valid.
#[no_mangle]
pub unsafe extern "C" fn sbitmap_init_node(
    sb: *mut sbitmap,
    depth: c_uint,
    shift: c_int,
    flags: Gfp,
    node: c_int,
    round_robin: bool,
    alloc_hint: bool,
) -> c_int {
    let shift = if shift < 0 {
        calculate_shift(depth)
    } else {
        shift as c_uint
    };
    let bits_per_word = 1u32.wrapping_shl(shift);
    if bits_per_word > BITS {
        return -EINVAL;
    }

    // SAFETY: Guaranteed by the caller.
    unsafe {
        (*sb).shift = shift;
        (*sb).depth = depth;
        (*sb).map_nr = map_nr(depth, shift);
        (*sb).round_robin = round_robin;

        if depth == 0 {
            (*sb).map = null_mut();
            return 0;
        }

        if !alloc_hint {
            (*sb).alloc_hint = null_mut();
        } else if !init_alloc_hint(sb, flags) {
            return -ENOMEM;
        }

        (*sb).map = lupos_sbitmap_alloc_map((*sb).map_nr, flags, node);
        if (*sb).map.is_null() {
            free_percpu((*sb).alloc_hint.cast());
            return -ENOMEM;
        }
    }
    0
}

/// The number of words for `depth` bits: `DIV_ROUND_UP()`, which wraps.
fn map_nr(depth: c_uint, shift: c_uint) -> c_uint {
    let bits_per_word = 1u32.wrapping_shl(shift);
    depth.wrapping_add(bits_per_word - 1).wrapping_shr(shift)
}

/// Resize a bitmap.
///
/// Doesn't reallocate anything. It's up to the caller to ensure that the new
/// depth doesn't exceed the depth that the bitmap was initialized with.
///
/// # Safety
/// `sb` is an initialised bitmap.
#[no_mangle]
pub unsafe extern "C" fn sbitmap_resize(sb: *mut sbitmap, depth: c_uint) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        for i in 0..(*sb).map_nr {
            deferred_clear(sb.word_of(i), 0, 0, false);
        }

        (*sb).depth = depth;
        (*sb).map_nr = map_nr(depth, (*sb).shift);
    }
}

/// Try to allocate a free bit from a bitmap.
///
/// This operation provides acquire barrier semantics if it succeeds.
///
/// Return: Non-negative allocated bit number if successful, -1 otherwise.
///
/// # Safety
/// `sb` is an initialised bitmap.
#[no_mangle]
pub unsafe extern "C" fn sbitmap_get(sb: *mut sbitmap) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe { get(sb, None) }
}

/// Check for a set bit in a bitmap.
///
/// Return: true if any bit in the bitmap is set, false otherwise.
///
/// # Safety
/// `sb` is an initialised bitmap.
#[no_mangle]
pub unsafe extern "C" fn sbitmap_any_bit_set(sb: *const sbitmap) -> bool {
    let sb = sb.cast_mut();

    // SAFETY: Guaranteed by the caller.
    unsafe {
        (0..(*sb).map_nr).any(|i| {
            let map = sb.word_of(i);
            atomic_long(&raw mut (*map).word).load(Relaxed)
                & !atomic_long(&raw mut (*map).cleared).load(Relaxed)
                != 0
        })
    }
}

/// `__sbitmap_weight()`: the number of bits set in the words, or in the deferred clears.
///
/// # Safety
/// `sb` is an initialised bitmap.
unsafe fn weight(sb: *mut sbitmap, cleared: bool) -> c_uint {
    let mut weight = 0;

    // SAFETY: Guaranteed by the caller.
    unsafe {
        for i in 0..(*sb).map_nr {
            let map = sb.word_of(i);
            let word = if cleared {
                &raw mut (*map).cleared
            } else {
                &raw mut (*map).word
            };
            let word = atomic_long(word).load(Relaxed);
            weight += (word & low_bits(sb.word_depth(i))).count_ones();
        }
    }
    weight
}

/// Return how many set and not cleared bits a bitmap has.
///
/// Return: How many set and not cleared bits set
///
/// # Safety
/// `sb` is an initialised bitmap.
#[no_mangle]
pub unsafe extern "C" fn sbitmap_weight(sb: *const sbitmap) -> c_uint {
    let sb = sb.cast_mut();

    // SAFETY: Guaranteed by the caller.
    unsafe { weight(sb, false).wrapping_sub(weight(sb, true)) }
}

/// Dump bitmap information to a seq_file.
///
/// This is intended for debugging. The format may change at any time.
///
/// # Safety
/// `sb` is an initialised bitmap and `m` is valid.
#[no_mangle]
pub unsafe extern "C" fn sbitmap_show(sb: *mut sbitmap, m: *mut seq_file) {
    // SAFETY: Guaranteed by the caller. The arguments match the formats.
    unsafe {
        seq_printf(m, c"depth=%u\n".as_ptr(), (*sb).depth);
        seq_printf(m, c"busy=%u\n".as_ptr(), sbitmap_weight(sb));
        seq_printf(m, c"cleared=%u\n".as_ptr(), weight(sb, true));
        let bits_per_word = 1u32.wrapping_shl((*sb).shift);
        seq_printf(m, c"bits_per_word=%u\n".as_ptr(), bits_per_word);
        seq_printf(m, c"map_nr=%u\n".as_ptr(), (*sb).map_nr);
    }
}

/// `emit_byte()`.
///
/// # Safety
/// `m` is valid.
unsafe fn emit_byte(m: *mut seq_file, offset: c_uint, byte: u8) {
    // SAFETY: Guaranteed by the caller. The arguments match the formats.
    unsafe {
        if offset & 0xf == 0 {
            if offset != 0 {
                seq_putc(m, b'\n' as c_char);
            }
            seq_printf(m, c"%08x:".as_ptr(), offset);
        }
        if offset & 0x1 == 0 {
            seq_putc(m, b' ' as c_char);
        }
        seq_printf(m, c"%02x".as_ptr(), c_uint::from(byte));
    }
}

/// Write a hex dump of a bitmap to a seq_file.
///
/// This is intended for debugging. The output isn't guaranteed to be internally
/// consistent.
///
/// # Safety
/// `sb` is an initialised bitmap and `m` is valid.
#[no_mangle]
pub unsafe extern "C" fn sbitmap_bitmap_show(sb: *mut sbitmap, m: *mut seq_file) {
    let mut byte = 0u8;
    let mut byte_bits = 0;
    let mut offset = 0;

    // SAFETY: Guaranteed by the caller.
    unsafe {
        for i in 0..(*sb).map_nr {
            let map = sb.word_of(i);
            let mut word = atomic_long(&raw mut (*map).word).load(Relaxed);
            word &= !atomic_long(&raw mut (*map).cleared).load(Relaxed);
            let mut word_bits = sb.word_depth(i);

            while word_bits > 0 {
                let bits = word_bits.min(8 - byte_bits);

                byte |= ((word & low_bits(bits)) << byte_bits) as u8;
                byte_bits += bits;
                if byte_bits == 8 {
                    emit_byte(m, offset, byte);
                    byte = 0;
                    byte_bits = 0;
                    offset += 1;
                }
                word >>= bits;
                word_bits -= bits;
            }
        }
        if byte_bits != 0 {
            emit_byte(m, offset, byte);
            offset += 1;
        }
        if offset != 0 {
            seq_putc(m, b'\n' as c_char);
        }
    }
}

/// `sbq_calc_wake_batch()`.
///
/// # Safety
/// `sbq` is valid.
unsafe fn calc_wake_batch(sbq: *mut sbitmap_queue, depth: c_uint) -> c_uint {
    // SAFETY: Guaranteed by the caller.
    let depth = depth.min(unsafe { (*sbq).min_shallow_depth });
    (depth / WAIT_QUEUES as c_uint).clamp(1, WAKE_BATCH)
}

/// Initialize a bitmap queue on a specific memory node.
///
/// The arguments are those of `sbitmap_init_node()`.
///
/// Return: Zero on success or negative errno on failure.
///
/// # Safety
/// `sbq` is valid.
#[no_mangle]
pub unsafe extern "C" fn sbitmap_queue_init_node(
    sbq: *mut sbitmap_queue,
    depth: c_uint,
    shift: c_int,
    round_robin: bool,
    flags: Gfp,
    node: c_int,
) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let sb = &raw mut (*sbq).sb;
        let ret = sbitmap_init_node(sb, depth, shift, flags, node, round_robin, true);
        if ret != 0 {
            return ret;
        }

        (*sbq).min_shallow_depth = c_uint::MAX;
        (*sbq).wake_batch = calc_wake_batch(sbq, depth);
        atomic(&raw mut (*sbq).wake_index).store(0, Relaxed);
        atomic(&raw mut (*sbq).ws_active).store(0, Relaxed);
        atomic(&raw mut (*sbq).completion_cnt).store(0, Relaxed);
        atomic(&raw mut (*sbq).wakeup_cnt).store(0, Relaxed);

        (*sbq).ws = lupos_sbitmap_alloc_ws(flags, node);
        if (*sbq).ws.is_null() {
            // sbitmap_free()
            free_percpu((*sb).alloc_hint.cast());
            kvfree((*sb).map.cast());
            (*sb).map = null_mut();
            return -ENOMEM;
        }
    }
    0
}

/// `sbitmap_queue_update_wake_batch()`.
///
/// # Safety
/// `sbq` is an initialised queue.
unsafe fn update_wake_batch(sbq: *mut sbitmap_queue, depth: c_uint) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let wake_batch = calc_wake_batch(sbq, depth);
        if (*sbq).wake_batch != wake_batch {
            (&raw mut (*sbq).wake_batch).write_volatile(wake_batch);
        }
    }
}

/// Recalculate wake batch.
///
/// Like sbitmap_queue_update_wake_batch(), this will calculate wake batch
/// by depth. This interface is for HCTX shared tags or queue shared tags, which
/// `users` share.
///
/// # Safety
/// `sbq` is an initialised queue.
#[no_mangle]
pub unsafe extern "C" fn sbitmap_queue_recalculate_wake_batch(
    sbq: *mut sbitmap_queue,
    users: c_uint,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let depth = (*sbq).sb.depth.wrapping_add(users).wrapping_sub(1) / users;
        let wake_batch = (depth / WAIT_QUEUES as c_uint).clamp(1, WAKE_BATCH);

        (&raw mut (*sbq).wake_batch).write_volatile(wake_batch);
    }
}

/// Resize a bitmap queue.
///
/// Like sbitmap_resize(), this doesn't reallocate anything. It has to do
/// some extra work on the queue, so it's not safe to just resize the
/// underlying bitmap.
///
/// # Safety
/// `sbq` is an initialised queue.
#[no_mangle]
pub unsafe extern "C" fn sbitmap_queue_resize(sbq: *mut sbitmap_queue, depth: c_uint) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        update_wake_batch(sbq, depth);
        sbitmap_resize(&raw mut (*sbq).sb, depth);
    }
}

/// Try to allocate a free bit from a bitmap queue with preemption already disabled.
///
/// Return: Non-negative allocated bit number if successful, -1 otherwise.
///
/// # Safety
/// `sbq` is an initialised queue.
#[no_mangle]
pub unsafe extern "C" fn __sbitmap_queue_get(sbq: *mut sbitmap_queue) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe { get(&raw mut (*sbq).sb, None) }
}

/// Try to allocate a batch of free bits.
///
/// `nr_tags` is the number of tags requested, and `offset` receives the offset to add
/// to the returned bits.
///
/// Return: Mask of allocated tags, 0 if none are found. Each tag allocated is
/// a bit in the mask returned, and the caller must add `offset` to the value to
/// get the absolute tag value.
///
/// # Safety
/// `sbq` is an initialised queue and `offset` is valid.
#[no_mangle]
pub unsafe extern "C" fn __sbitmap_queue_get_batch(
    sbq: *mut sbitmap_queue,
    nr_tags: c_int,
    offset: *mut c_uint,
) -> usize {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let sb = &raw mut (*sbq).sb;
        if (*sb).round_robin {
            return 0;
        }

        let depth = (&raw const (*sb).depth).read_volatile();
        let hint = hint_before_get(sb, depth);
        let mut index = sb.index(hint);
        let tags = 1usize.wrapping_shl(nr_tags as c_uint).wrapping_sub(1);

        let mut i = 0;
        while i < (*sb).map_nr {
            let map = sb.word_of(index);
            let map_depth = sb.word_depth(index);

            deferred_clear(map, 0, 0, false);
            let word = atomic_long(&raw mut (*map).word);
            let mut val = word.load(Relaxed);
            if val != 1usize.wrapping_shl(map_depth.wrapping_sub(1)) - 1 {
                // find_first_zero_bit()
                let nr = (!val).trailing_zeros().min(map_depth);

                if (nr as usize).wrapping_add_signed(nr_tags as isize) <= map_depth as usize {
                    let mask = tags.wrapping_shl(nr);
                    while let Err(found) = word.compare_exchange(val, mask | val, SeqCst, Relaxed) {
                        val = found;
                    }
                    let mask = (mask & !val).wrapping_shr(nr);
                    if mask != 0 {
                        *offset = nr.wrapping_add(index.wrapping_shl((*sb).shift));
                        let last = (*offset).wrapping_add(nr_tags as c_uint).wrapping_sub(1);
                        hint_after_get(sb, depth, hint, last);
                        return mask;
                    }
                }
            }

            // Jump to next index.
            index = index.wrapping_add(1);
            if index >= (*sb).map_nr {
                index = 0;
            }
            i += 1;
        }
    }
    0
}

/// Try to allocate a free bit from a bitmap queue, limiting the depth used from each
/// word, with preemption already disabled.
///
/// This rather specific operation allows for having multiple users with
/// different allocation limits. E.g., there can be a high-priority class that
/// uses sbitmap_get() and a low-priority class that uses this function
/// with a `shallow_depth` of half the depth. Then, the low-priority
/// class can only allocate half of the total bits in the bitmap, preventing it
/// from starving out the high-priority class.
///
/// If you call this, make sure to call sbitmap_queue_min_shallow_depth() after
/// initializing the queue.
///
/// Return: Non-negative allocated bit number if successful, -1 otherwise.
///
/// # Safety
/// `sbq` is an initialised queue.
#[no_mangle]
pub unsafe extern "C" fn sbitmap_queue_get_shallow(
    sbq: *mut sbitmap_queue,
    shallow_depth: c_uint,
) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        warn_on_once!(shallow_depth < (*sbq).min_shallow_depth);

        get(&raw mut (*sbq).sb, Some(shallow_depth))
    }
}

/// Inform a bitmap queue of the minimum shallow depth that will be used.
///
/// sbitmap_queue_clear() batches wakeups as an optimization. The batch size
/// depends on the depth of the bitmap. Since the shallow allocation functions
/// effectively operate with a different depth, the shallow depth must be taken
/// into account when calculating the batch size. This function must be called
/// with the minimum shallow depth that will be used. Failure to do so can result
/// in missed wakeups.
///
/// # Safety
/// `sbq` is an initialised queue.
#[no_mangle]
pub unsafe extern "C" fn sbitmap_queue_min_shallow_depth(
    sbq: *mut sbitmap_queue,
    min_shallow_depth: c_uint,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        (*sbq).min_shallow_depth = min_shallow_depth;
        update_wake_batch(sbq, (*sbq).sb.depth);
    }
}

/// `waitqueue_active()`.
///
/// # Safety
/// `head` is an initialised wait queue.
#[inline(always)]
unsafe fn is_active(head: *mut wait_queue_head) -> bool {
    // SAFETY: Guaranteed by the caller.
    unsafe { !list_empty((&raw const (*head).head).cast::<ListHead>()) }
}

/// The wait queue at this index, which is less than `WAIT_QUEUES`.
///
/// # Safety
/// `sbq` is an initialised queue.
#[inline(always)]
unsafe fn wait_queue(sbq: *mut sbitmap_queue, index: c_uint) -> *mut wait_queue_head {
    // SAFETY: Guaranteed by the caller.
    unsafe { &raw mut (*(*sbq).ws.add(index as usize)).wait }
}

/// `sbq_index_inc()`.
fn index_inc(index: c_uint) -> c_uint {
    index.wrapping_add(1) & (WAIT_QUEUES as c_uint - 1)
}

/// `__sbitmap_queue_wake_up()`.
///
/// # Safety
/// `sbq` is an initialised queue.
unsafe fn wake_up(sbq: *mut sbitmap_queue, mut nr: c_int) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if atomic(&raw mut (*sbq).ws_active).load(Relaxed) == 0 {
            return;
        }

        let start = atomic(&raw mut (*sbq).wake_index);
        let mut wake_index = start.load(Relaxed);
        for _ in 0..WAIT_QUEUES {
            let wait = wait_queue(sbq, wake_index);

            // Advance the index before checking the current queue.
            // It improves fairness, by ensuring the queue doesn't
            // need to be fully emptied before trying to wake up
            // from the next one.
            wake_index = index_inc(wake_index);

            if is_active(wait) {
                let woken = __wake_up(wait, TASK_NORMAL, nr, null_mut());
                if woken == nr {
                    break;
                }
                nr -= woken;
            }
        }

        if wake_index != start.load(Relaxed) {
            start.store(wake_index, Relaxed);
        }
    }
}

/// Wake up some of waiters in one waitqueue on a bitmap queue.
///
/// `nr` is the number of bits cleared.
///
/// # Safety
/// `sbq` is an initialised queue.
#[no_mangle]
pub unsafe extern "C" fn sbitmap_queue_wake_up(sbq: *mut sbitmap_queue, nr: c_int) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let wake_batch = (&raw const (*sbq).wake_batch).read_volatile();

        if atomic(&raw mut (*sbq).ws_active).load(Relaxed) == 0 {
            return;
        }

        let completions = atomic(&raw mut (*sbq).completion_cnt);
        let wakeups = atomic(&raw mut (*sbq).wakeup_cnt);
        completions.fetch_add(nr as u32, Relaxed);
        let mut old = wakeups.load(Relaxed);

        loop {
            if completions.load(Relaxed).wrapping_sub(old) < wake_batch {
                return;
            }
            match wakeups.compare_exchange(old, old.wrapping_add(wake_batch), SeqCst, Relaxed) {
                Ok(_) => break,
                Err(found) => old = found,
            }
        }

        wake_up(sbq, wake_batch as c_int);
    }
}

/// `sbitmap_update_cpu_hint()`.
///
/// # Safety
/// `sb` is valid and has hints, and `cpu` is a possible CPU.
#[inline(always)]
unsafe fn update_cpu_hint(sb: *mut sbitmap, cpu: c_uint, tag: c_uint) {
    // SAFETY: Guaranteed by the caller. It is only a hint, so races are fine.
    unsafe {
        if !(*sb).round_robin && tag < (*sb).depth {
            per_cpu_ptr((*sb).alloc_hint, cpu).write_volatile(tag);
        }
    }
}

/// Free a batch of allocated bits.
///
/// `offset` is subtracted from each of the `nr_tags` tags.
///
/// # Safety
/// `sbq` is an initialised queue, and the tags are bits of it.
#[no_mangle]
pub unsafe extern "C" fn sbitmap_queue_clear_batch(
    sbq: *mut sbitmap_queue,
    offset: c_int,
    tags: *mut c_int,
    nr_tags: c_int,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let sb = &raw mut (*sbq).sb;
        let mut addr: *mut usize = null_mut();
        let mut mask = 0usize;

        atomic_barrier();
        for i in 0..nr_tags {
            let tag = (*tags.offset(i as isize)).wrapping_sub(offset) as c_uint;

            // since we're clearing a batch, skip the deferred map
            let this_addr = &raw mut (*sb.word_of(sb.index(tag))).word;
            if addr.is_null() {
                addr = this_addr;
            } else if addr != this_addr {
                atomic_long(addr).fetch_and(!mask, Relaxed);
                mask = 0;
                addr = this_addr;
            }
            mask |= 1usize.wrapping_shl(sb.bit(tag));
        }

        if mask != 0 {
            atomic_long(addr).fetch_and(!mask, Relaxed);
        }

        atomic_barrier();
        sbitmap_queue_wake_up(sbq, nr_tags);
        let last = (*tags.offset(nr_tags as isize - 1)).wrapping_sub(offset);
        update_cpu_hint(sb, raw_cpu_id(), last as c_uint);
    }
}

/// Free an allocated bit and wake up waiters on a bitmap queue.
///
/// `cpu` is the CPU the bit was allocated on.
///
/// # Safety
/// `sbq` is an initialised queue, `nr` a bit of it and `cpu` a possible CPU.
#[no_mangle]
pub unsafe extern "C" fn sbitmap_queue_clear(sbq: *mut sbitmap_queue, nr: c_uint, cpu: c_uint) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let sb = &raw mut (*sbq).sb;

        // Once the clear bit is set, the bit may be allocated out.
        //
        // Orders READ/WRITE on the associated instance(such as request
        // of blk_mq) by this bit for avoiding race with re-allocation,
        // and its pair is the memory barrier implied in __sbitmap_get_word.
        //
        // One invariant is that the clear bit has to be zero when the bit
        // is in use.
        atomic_barrier();
        // sbitmap_deferred_clear_bit()
        atomic_long(&raw mut (*sb.word_of(sb.index(nr))).cleared)
            .fetch_or(1usize.wrapping_shl(sb.bit(nr)), Relaxed);

        // Pairs with the memory barrier in set_current_state() to ensure the
        // proper ordering of clear_bit_unlock()/waitqueue_active() in the waker
        // and test_and_set_bit_lock()/prepare_to_wait()/finish_wait() in the
        // waiter. See the comment on waitqueue_active().
        atomic_barrier();
        sbitmap_queue_wake_up(sbq, 1);
        update_cpu_hint(sb, cpu, nr);
    }
}

/// Wake up everything waiting on a bitmap queue.
///
/// # Safety
/// `sbq` is an initialised queue.
#[no_mangle]
pub unsafe extern "C" fn sbitmap_queue_wake_all(sbq: *mut sbitmap_queue) {
    // Pairs with the memory barrier in set_current_state() like in
    // sbitmap_queue_wake_up().
    smp_mb();

    // SAFETY: Guaranteed by the caller.
    unsafe {
        let mut wake_index = atomic(&raw mut (*sbq).wake_index).load(Relaxed);
        for _ in 0..WAIT_QUEUES {
            let wait = wait_queue(sbq, wake_index);

            if is_active(wait) {
                __wake_up(wait, TASK_NORMAL, 1, null_mut());
            }

            wake_index = index_inc(wake_index);
        }
    }
}

/// Dump bitmap queue information to a seq_file.
///
/// This is intended for debugging. The format may change at any time.
///
/// # Safety
/// `sbq` is an initialised queue and `m` is valid.
#[no_mangle]
pub unsafe extern "C" fn sbitmap_queue_show(sbq: *mut sbitmap_queue, m: *mut seq_file) {
    // SAFETY: Guaranteed by the caller. The arguments match the formats.
    unsafe {
        let sb = &raw mut (*sbq).sb;
        sbitmap_show(sb, m);

        __seq_puts(m, c"alloc_hint={".as_ptr());
        let mut first = true;
        for cpu in possible_cpus() {
            if !first {
                __seq_puts(m, c", ".as_ptr());
            }
            first = false;
            let hint = per_cpu_ptr((*sb).alloc_hint, cpu).read_volatile();
            seq_printf(m, c"%u".as_ptr(), hint);
        }
        __seq_puts(m, c"}\n".as_ptr());

        let wake_index = atomic(&raw mut (*sbq).wake_index).load(Relaxed);
        let ws_active = atomic(&raw mut (*sbq).ws_active).load(Relaxed);
        seq_printf(m, c"wake_batch=%u\n".as_ptr(), (*sbq).wake_batch);
        seq_printf(m, c"wake_index=%d\n".as_ptr(), wake_index);
        seq_printf(m, c"ws_active=%d\n".as_ptr(), ws_active);

        __seq_puts(m, c"ws={\n".as_ptr());
        for i in 0..WAIT_QUEUES as c_uint {
            let state = if is_active(wait_queue(sbq, i)) {
                c"active"
            } else {
                c"inactive"
            };
            seq_printf(m, c"\t{.wait=%s},\n".as_ptr(), state.as_ptr());
        }
        __seq_puts(m, c"}\n".as_ptr());

        let round_robin = c_uint::from((*sb).round_robin);
        seq_printf(m, c"round_robin=%d\n".as_ptr(), round_robin);
        let min_shallow_depth = (*sbq).min_shallow_depth;
        seq_printf(m, c"min_shallow_depth=%u\n".as_ptr(), min_shallow_depth);
    }
}

/// Wrapper of add_wait_queue(), which maintains some internal state.
///
/// # Safety
/// The arguments are initialised, and `ws` is of `sbq`.
#[no_mangle]
pub unsafe extern "C" fn sbitmap_add_wait_queue(
    sbq: *mut sbitmap_queue,
    ws: *mut sbq_wait_state,
    sbq_wait: *mut sbq_wait,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if (*sbq_wait).sbq.is_null() {
            (*sbq_wait).sbq = sbq;
            atomic(&raw mut (*sbq).ws_active).fetch_add(1, Relaxed);
            add_wait_queue(&raw mut (*ws).wait, &raw mut (*sbq_wait).wait);
        }
    }
}

/// Must be paired with sbitmap_add_wait_queue().
///
/// # Safety
/// `sbq_wait` is initialised.
#[no_mangle]
pub unsafe extern "C" fn sbitmap_del_wait_queue(sbq_wait: *mut sbq_wait) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        list_del_init((&raw mut (*sbq_wait).wait.entry).cast::<ListHead>());
        leave(sbq_wait, (*sbq_wait).sbq);
    }
}

/// The waiter no longer counts as active, if it did.
///
/// # Safety
/// `sbq_wait` is initialised and, if it has a queue, `sbq` is that queue.
unsafe fn leave(sbq_wait: *mut sbq_wait, sbq: *mut sbitmap_queue) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if !(*sbq_wait).sbq.is_null() {
            atomic(&raw mut (*sbq).ws_active).fetch_sub(1, Relaxed);
            (*sbq_wait).sbq = null_mut();
        }
    }
}

/// Wrapper of prepare_to_wait_exclusive(), which maintains some internal state.
///
/// # Safety
/// The arguments are initialised, and `ws` is of `sbq`.
#[no_mangle]
pub unsafe extern "C" fn sbitmap_prepare_to_wait(
    sbq: *mut sbitmap_queue,
    ws: *mut sbq_wait_state,
    sbq_wait: *mut sbq_wait,
    state: c_int,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if (*sbq_wait).sbq.is_null() {
            atomic(&raw mut (*sbq).ws_active).fetch_add(1, Relaxed);
            (*sbq_wait).sbq = sbq;
        }
        prepare_to_wait_exclusive(&raw mut (*ws).wait, &raw mut (*sbq_wait).wait, state);
    }
}

/// Must be paired with sbitmap_prepare_to_wait().
///
/// # Safety
/// The arguments are initialised, and `ws` is of `sbq`.
#[no_mangle]
pub unsafe extern "C" fn sbitmap_finish_wait(
    sbq: *mut sbitmap_queue,
    ws: *mut sbq_wait_state,
    sbq_wait: *mut sbq_wait,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        finish_wait(&raw mut (*ws).wait, &raw mut (*sbq_wait).wait);
        leave(sbq_wait, sbq);
    }
}
