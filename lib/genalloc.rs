// SPDX-License-Identifier: GPL-2.0-only
/*
 * Basic general purpose allocator for managing special purpose
 * memory, for example, memory that is not managed by the regular
 * kmalloc/kfree interface.  Uses for this includes on-device special
 * memory, uncached memory etc.
 *
 * It is safe to use the allocator in NMI handlers and other special
 * unblockable contexts that could otherwise deadlock on locks.  This
 * is implemented by using atomic operations and retries on any
 * conflicts.  The disadvantage is that there may be livelocks in
 * extreme cases.  For better scalability, one allocator can be used
 * for each CPU.
 *
 * The lockless operation only works if there is enough memory
 * available.  If new memory is added to the pool a lock has to be
 * still taken.  So any user relying on locklessness has to ensure
 * that sufficient memory is preallocated.
 *
 * The basic atomic operation of this allocator is cmpxchg on long.
 * On architectures that don't have NMI-safe cmpxchg implementation,
 * the allocator can NOT be used in NMI handler.  So code uses the
 * allocator in NMI handler should depend on
 * CONFIG_ARCH_HAVE_NMI_SAFE_CMPXCHG.
 *
 * Copyright 2005 (C) Jes Sorensen <jes@trained-monkey.org>
 */

use core::ffi::{c_char, c_int, c_uint, c_void};
use core::hint::spin_loop;
use core::mem::size_of;
use core::ptr::{null, null_mut};
use core::sync::atomic::Ordering::{Relaxed, Release, SeqCst};
use core::sync::atomic::{AtomicPtr, AtomicUsize};

use crate::layout::{device, spinlock_t, GFP_KERNEL};
use crate::list::{list_del, ListHead};
use crate::warn::warn_on;

type Gfp = c_uint;

const EINVAL: c_int = 22;
const ENOMEM: c_int = 12;
const BITS: usize = usize::BITS as usize;

/// `genpool_algo_t`: returns the first bit of a free area, or at least the size.
type Algo = unsafe extern "C" fn(
    map: *mut usize,
    size: usize,
    start: usize,
    nr: c_uint,
    data: *mut c_void,
    pool: *mut Pool,
    start_addr: usize,
) -> usize;

/// `struct gen_pool`: general purpose special memory pool descriptor.
#[repr(C)]
pub struct Pool {
    lock: spinlock_t,
    /// list of chunks in this pool
    chunks: ListHead,
    /// minimum allocation order
    min_alloc_order: c_int,
    /// allocation function
    algo: Option<Algo>,
    data: *mut c_void,
    name: *const c_char,
}

/// `struct gen_pool_chunk`: general purpose special memory pool chunk descriptor.
#[repr(C)]
pub struct Chunk {
    /// next chunk in pool
    next_chunk: ListHead,
    avail: usize,
    /// physical starting address of memory chunk
    phys_addr: u64,
    /// private data to retrieve at alloc time
    owner: *mut c_void,
    /// start address of memory chunk
    start_addr: usize,
    /// end address of memory chunk (inclusive)
    end_addr: usize,
    /// bitmap for allocating memory chunk
    bits: [usize; 0],
}

/// `struct genpool_data_align`.
#[repr(C)]
struct DataAlign {
    /// alignment by bytes for starting address
    align: c_int,
}

/// `struct genpool_data_fixed`.
#[repr(C)]
struct DataFixed {
    /// The offset of the specific region
    offset: usize,
}

type ReleaseFn = unsafe extern "C" fn(dev: *mut device, res: *mut c_void);
type Match = unsafe extern "C" fn(dev: *mut device, res: *mut c_void, data: *mut c_void) -> c_int;

// The lockdep structures inside these types are empty without lockdep.
#[allow(improper_ctypes)]
extern "C" {
    fn bitmap_find_next_zero_area_off(
        map: *mut usize,
        size: usize,
        start: usize,
        nr: c_uint,
        align_mask: usize,
        align_offset: usize,
    ) -> usize;
    fn _find_first_bit(addr: *const usize, size: usize) -> usize;
    fn _find_next_bit(addr: *const usize, size: usize, offset: usize) -> usize;

    fn vfree(addr: *const c_void);
    fn kfree(p: *const c_void);
    fn kfree_const(p: *const c_void);
    fn kstrdup_const(s: *const c_char, gfp: Gfp) -> *const c_char;
    fn strcmp(a: *const c_char, b: *const c_char) -> c_int;

    fn __devres_alloc_node(
        release: ReleaseFn,
        size: usize,
        gfp: Gfp,
        node: c_int,
        name: *const c_char,
    ) -> *mut c_void;
    fn devres_free(res: *mut c_void);
    fn devres_add(dev: *mut device, res: *mut c_void);
    fn devres_find(
        dev: *mut device,
        release: ReleaseFn,
        matches: Match,
        data: *mut c_void,
    ) -> *mut c_void;

    // The allocators, the lock, RCU and BUG_ON(), in genalloc_helpers.c.
    fn lupos_gen_pool_alloc(node: c_int) -> *mut Pool;
    fn lupos_gen_pool_alloc_chunk(size: usize, node: c_int) -> *mut Chunk;
    fn lupos_gen_pool_lock(pool: *mut Pool);
    fn lupos_gen_pool_unlock(pool: *mut Pool);
    fn lupos_gen_pool_rcu_read_lock();
    fn lupos_gen_pool_rcu_read_unlock();
    fn lupos_gen_pool_bug_on(condition: bool);
}

/// The chunks of a pool, as with `list_for_each_entry_rcu()`.
struct Chunks {
    head: *const ListHead,
    entry: *const ListHead,
}

impl Chunks {
    /// # Safety
    /// `pool` is valid while the iterator is in use, and the caller is in an RCU read
    /// side section or the only user of the pool.
    unsafe fn new(pool: *mut Pool) -> Self {
        // SAFETY: Guaranteed by the caller.
        let head = unsafe { &raw const (*pool).chunks };
        Self { head, entry: head }
    }
}

impl Iterator for Chunks {
    type Item = *mut Chunk;

    fn next(&mut self) -> Option<*mut Chunk> {
        // SAFETY: Guaranteed by the caller of `new()`.
        self.entry = unsafe { (&raw const (*self.entry).next).read_volatile() };
        // The list is the first field.
        (self.entry != self.head).then_some(self.entry.cast_mut().cast())
    }
}

impl Chunk {
    /// `chunk_size()`.
    fn size(&self) -> usize {
        self.end_addr.wrapping_sub(self.start_addr).wrapping_add(1)
    }

    fn contains(&self, addr: usize) -> bool {
        (self.start_addr..=self.end_addr).contains(&addr)
    }
}

/// The amount that is free in a chunk.
///
/// # Safety
/// `chunk` is valid.
unsafe fn avail<'a>(chunk: *mut Chunk) -> &'a AtomicUsize {
    // SAFETY: Guaranteed by the caller.
    unsafe { AtomicUsize::from_ptr(&raw mut (*chunk).avail) }
}

/// `set_bits_ll()` and `clear_bits_ll()`: returns false if a bit was not as expected.
///
/// # Safety
/// `addr` is valid.
unsafe fn change_bits(addr: *mut usize, mask: usize, set: bool) -> bool {
    // SAFETY: Guaranteed by the caller.
    let word = unsafe { AtomicUsize::from_ptr(addr) };
    let mut old = word.load(Relaxed);

    loop {
        let new = if set {
            if old & mask != 0 {
                return false;
            }
            old | mask
        } else {
            if old & mask != mask {
                return false;
            }
            old & !mask
        };
        spin_loop();
        match word.compare_exchange(old, new, SeqCst, Relaxed) {
            Ok(_) => return true,
            Err(found) => old = found,
        }
    }
}

/// `bitmap_set_ll()` and `bitmap_clear_ll()`: set or clear the specified number of bits at
/// the specified position.
///
/// Set `nr` bits starting from `start` in `map` lock-lessly. Several users
/// can set or clear the same bitmap simultaneously without lock. If two users
/// set or clear the same bit, one user will return remain bits, otherwise
/// return 0.
///
/// # Safety
/// `map` has the bits.
unsafe fn change_range(map: *mut usize, start: usize, mut nr: usize, set: bool) -> usize {
    let mut index = start / BITS;
    let mut bits = BITS - start % BITS;
    let mut mask = !0 << (start % BITS);

    while nr > 0 {
        if nr < bits {
            // BITMAP_LAST_WORD_MASK()
            mask &= !0 >> (bits - nr);
            bits = nr;
        }
        // SAFETY: Guaranteed by the caller.
        if !unsafe { change_bits(map.add(index), mask, set) } {
            return nr;
        }
        nr -= bits;
        bits = BITS;
        mask = !0;
        index += 1;
    }
    0
}

/// The number of units for `size` bytes, rounded up.
fn units(size: usize, order: c_uint) -> usize {
    size.wrapping_add(1usize.wrapping_shl(order).wrapping_sub(1))
        .wrapping_shr(order)
}

/// Create a new special memory pool that can be used to manage special purpose
/// memory not managed by the regular kmalloc/kfree interface.
///
/// `min_alloc_order` is the log base 2 of the number of bytes each bitmap bit
/// represents, and `nid` the node id of the node the pool structure should be allocated
/// on, or -1.
///
/// # Safety
/// `nid` is a node or -1.
#[no_mangle]
pub unsafe extern "C" fn gen_pool_create(min_alloc_order: c_int, nid: c_int) -> *mut Pool {
    // SAFETY: The pool is new, and its lock is initialised.
    unsafe {
        let pool = lupos_gen_pool_alloc(nid);
        if !pool.is_null() {
            let chunks = &raw mut (*pool).chunks;
            (*chunks).next = chunks;
            (*chunks).prev = chunks;
            (*pool).min_alloc_order = min_alloc_order;
            (*pool).algo = Some(gen_pool_first_fit);
            (*pool).data = null_mut();
            (*pool).name = null();
        }
        pool
    }
}

/// Add a new chunk of special memory to the pool.
///
/// `virt` is the virtual starting address of the chunk and `phys` the physical one,
/// `size` its size in bytes, `nid` the node id of the node the chunk structure and
/// bitmap should be allocated on, or -1, and `owner` private data that the publisher
/// would like to recall at alloc time.
///
/// Returns 0 on success or a -ve errno on failure.
///
/// # Safety
/// `pool` is a pool.
#[no_mangle]
pub unsafe extern "C" fn gen_pool_add_owner(
    pool: *mut Pool,
    virt: usize,
    phys: u64,
    size: usize,
    nid: c_int,
    owner: *mut c_void,
) -> c_int {
    // SAFETY: Guaranteed by the caller. The chunk is new.
    unsafe {
        let nbits = size.wrapping_shr((*pool).min_alloc_order as c_uint);
        let nbytes = size_of::<Chunk>() + nbits.div_ceil(BITS) * size_of::<usize>();

        let chunk = lupos_gen_pool_alloc_chunk(nbytes, nid);
        if chunk.is_null() {
            return -ENOMEM;
        }

        (*chunk).phys_addr = phys;
        (*chunk).start_addr = virt;
        (*chunk).end_addr = virt.wrapping_add(size).wrapping_sub(1);
        (*chunk).owner = owner;
        avail(chunk).store(size, Relaxed);

        lupos_gen_pool_lock(pool);
        // list_add_rcu()
        let new = &raw mut (*chunk).next_chunk;
        let head = &raw mut (*pool).chunks;
        let next = (*head).next;
        (*new).next = next;
        (*new).prev = head;
        AtomicPtr::from_ptr(&raw mut (*head).next).store(new, Release);
        (*next).prev = new;
        lupos_gen_pool_unlock(pool);
    }
    0
}

/// Return the physical address of memory.
///
/// Returns the physical address on success, or -1 on error.
///
/// # Safety
/// `pool` is a pool.
#[no_mangle]
pub unsafe extern "C" fn gen_pool_virt_to_phys(pool: *mut Pool, addr: usize) -> u64 {
    let mut paddr = u64::MAX;

    // SAFETY: Guaranteed by the caller.
    unsafe {
        lupos_gen_pool_rcu_read_lock();
        for chunk in Chunks::new(pool) {
            if (*chunk).contains(addr) {
                let offset = addr - (*chunk).start_addr;
                paddr = (*chunk).phys_addr.wrapping_add(offset as u64);
                break;
            }
        }
        lupos_gen_pool_rcu_read_unlock();
    }
    paddr
}

/// Destroy a special memory pool.
///
/// Destroy the specified special memory pool. Verifies that there are no
/// outstanding allocations.
///
/// # Safety
/// `pool` is a pool without other users.
#[no_mangle]
pub unsafe extern "C" fn gen_pool_destroy(pool: *mut Pool) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let order = (*pool).min_alloc_order as c_uint;
        let head = &raw mut (*pool).chunks;
        let mut entry = (*head).next;

        while entry != head {
            let next = (*entry).next;
            let chunk = entry.cast::<Chunk>();
            list_del(entry);

            let end_bit = (*chunk).size().wrapping_shr(order);
            let bit = _find_first_bit((&raw const (*chunk).bits).cast(), end_bit);
            lupos_gen_pool_bug_on(bit < end_bit);

            vfree(chunk.cast());
            entry = next;
        }
        kfree_const((*pool).name.cast());
        kfree(pool.cast());
    }
}

/// Allocate special memory from the pool.
///
/// Allocate the requested number of bytes from the specified pool.
/// Uses the pool allocation function (with first-fit algorithm by default).
/// Can not be used in NMI handler on architectures without
/// NMI-safe cmpxchg implementation. `owner` receives the private data of the chunk,
/// if it is not null.
///
/// # Safety
/// `pool` is a pool, `algo` works with `data`, and `owner` is null or valid.
#[no_mangle]
pub unsafe extern "C" fn gen_pool_alloc_algo_owner(
    pool: *mut Pool,
    size: usize,
    algo: Algo,
    data: *mut c_void,
    owner: *mut *mut c_void,
) -> usize {
    let mut addr = 0;

    // SAFETY: Guaranteed by the caller.
    unsafe {
        let order = (*pool).min_alloc_order as c_uint;

        if !owner.is_null() {
            *owner = null_mut();
        }

        if size == 0 {
            return 0;
        }

        let nbits = units(size, order);
        lupos_gen_pool_rcu_read_lock();
        'found: for chunk in Chunks::new(pool) {
            if size > avail(chunk).load(Relaxed) {
                continue;
            }

            let bits = (&raw mut (*chunk).bits).cast::<usize>();
            let end_bit = (*chunk).size().wrapping_shr(order);
            let mut start_bit = 0;
            loop {
                let start_addr = (*chunk).start_addr;
                start_bit = algo(
                    bits,
                    end_bit,
                    start_bit,
                    nbits as c_uint,
                    data,
                    pool,
                    start_addr,
                );
                if start_bit >= end_bit {
                    break;
                }
                let remain = change_range(bits, start_bit, nbits, true);
                if remain != 0 {
                    let remain = change_range(bits, start_bit, nbits - remain, false);
                    lupos_gen_pool_bug_on(remain != 0);
                    continue;
                }

                addr = start_addr.wrapping_add(start_bit.wrapping_shl(order));
                avail(chunk).fetch_sub(nbits.wrapping_shl(order), Relaxed);
                if !owner.is_null() {
                    *owner = (*chunk).owner;
                }
                break 'found;
            }
        }
        lupos_gen_pool_rcu_read_unlock();
    }
    addr
}

/// Allocate special memory from the pool for DMA usage.
///
/// Allocate the requested number of bytes from the specified pool.
/// Uses the pool allocation function (with first-fit algorithm by default).
/// `dma` receives the physical address, if it is not null.
///
/// Return: virtual address of the allocated memory, or NULL on failure
///
/// # Safety
/// `pool` is a pool and `dma` is null or valid.
#[no_mangle]
pub unsafe extern "C" fn gen_pool_dma_alloc(
    pool: *mut Pool,
    size: usize,
    dma: *mut u64,
) -> *mut c_void {
    // SAFETY: Guaranteed by the caller.
    unsafe { gen_pool_dma_alloc_algo(pool, size, dma, (*pool).algo, (*pool).data) }
}

/// Allocate special memory from the pool for DMA usage with the given pool algorithm.
///
/// Return: virtual address of the allocated memory, or NULL on failure
///
/// # Safety
/// `pool` is null or a pool, `dma` is null or valid, and `algo` works with `data`.
#[no_mangle]
pub unsafe extern "C" fn gen_pool_dma_alloc_algo(
    pool: *mut Pool,
    size: usize,
    dma: *mut u64,
    algo: Option<Algo>,
    data: *mut c_void,
) -> *mut c_void {
    let Some(algo) = algo else { return null_mut() };
    if pool.is_null() {
        return null_mut();
    }

    // SAFETY: Guaranteed by the caller.
    unsafe {
        let vaddr = gen_pool_alloc_algo_owner(pool, size, algo, data, null_mut());
        if vaddr != 0 && !dma.is_null() {
            *dma = gen_pool_virt_to_phys(pool, vaddr);
        }
        vaddr as *mut c_void
    }
}

/// Allocate special memory from the pool for DMA usage with the given alignment.
///
/// Return: virtual address of the allocated memory, or NULL on failure
///
/// # Safety
/// `pool` is null or a pool and `dma` is null or valid.
#[no_mangle]
pub unsafe extern "C" fn gen_pool_dma_alloc_align(
    pool: *mut Pool,
    size: usize,
    dma: *mut u64,
    align: c_int,
) -> *mut c_void {
    let mut data = DataAlign { align };
    let data = (&raw mut data).cast();

    // SAFETY: Guaranteed by the caller.
    unsafe { gen_pool_dma_alloc_algo(pool, size, dma, Some(gen_pool_first_fit_align), data) }
}

/// Allocate special zeroed memory from the pool for DMA usage.
///
/// Return: virtual address of the allocated zeroed memory, or NULL on failure
///
/// # Safety
/// `pool` is a pool and `dma` is null or valid.
#[no_mangle]
pub unsafe extern "C" fn gen_pool_dma_zalloc(
    pool: *mut Pool,
    size: usize,
    dma: *mut u64,
) -> *mut c_void {
    // SAFETY: Guaranteed by the caller.
    unsafe { gen_pool_dma_zalloc_algo(pool, size, dma, (*pool).algo, (*pool).data) }
}

/// Allocate special zeroed memory from the pool for DMA usage with the given pool
/// algorithm.
///
/// Return: virtual address of the allocated zeroed memory, or NULL on failure
///
/// # Safety
/// `pool` is null or a pool, `dma` is null or valid, and `algo` works with `data`.
#[no_mangle]
pub unsafe extern "C" fn gen_pool_dma_zalloc_algo(
    pool: *mut Pool,
    size: usize,
    dma: *mut u64,
    algo: Option<Algo>,
    data: *mut c_void,
) -> *mut c_void {
    // SAFETY: Guaranteed by the caller. The memory is only used here.
    unsafe {
        let vaddr = gen_pool_dma_alloc_algo(pool, size, dma, algo, data);
        if !vaddr.is_null() {
            vaddr.cast::<u8>().write_bytes(0, size);
        }
        vaddr
    }
}

/// Allocate special zeroed memory from the pool for DMA usage with the given alignment.
///
/// Return: virtual address of the allocated zeroed memory, or NULL on failure
///
/// # Safety
/// `pool` is null or a pool and `dma` is null or valid.
#[no_mangle]
pub unsafe extern "C" fn gen_pool_dma_zalloc_align(
    pool: *mut Pool,
    size: usize,
    dma: *mut u64,
    align: c_int,
) -> *mut c_void {
    let mut data = DataAlign { align };
    let data = (&raw mut data).cast();

    // SAFETY: Guaranteed by the caller.
    unsafe { gen_pool_dma_zalloc_algo(pool, size, dma, Some(gen_pool_first_fit_align), data) }
}

/// Free allocated special memory back to the pool.
///
/// Free previously allocated special memory back to the specified
/// pool. Can not be used in NMI handler on architectures without
/// NMI-safe cmpxchg implementation. `owner` receives the private data of the chunk,
/// if it is not null.
///
/// # Safety
/// `pool` is a pool from which the memory was allocated, and `owner` is null or valid.
#[no_mangle]
pub unsafe extern "C" fn gen_pool_free_owner(
    pool: *mut Pool,
    addr: usize,
    size: usize,
    owner: *mut *mut c_void,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let order = (*pool).min_alloc_order as c_uint;

        if !owner.is_null() {
            *owner = null_mut();
        }

        let nbits = units(size, order);
        lupos_gen_pool_rcu_read_lock();
        for chunk in Chunks::new(pool) {
            if (*chunk).contains(addr) {
                let end = addr.wrapping_add(size).wrapping_sub(1);
                lupos_gen_pool_bug_on(end > (*chunk).end_addr);
                let start_bit = (addr - (*chunk).start_addr).wrapping_shr(order);
                let bits = (&raw mut (*chunk).bits).cast::<usize>();
                let remain = change_range(bits, start_bit, nbits, false);
                lupos_gen_pool_bug_on(remain != 0);
                avail(chunk).fetch_add(nbits.wrapping_shl(order), Relaxed);
                if !owner.is_null() {
                    *owner = (*chunk).owner;
                }
                lupos_gen_pool_rcu_read_unlock();
                return;
            }
        }
        lupos_gen_pool_rcu_read_unlock();
        lupos_gen_pool_bug_on(true);
    }
}

/// Call `func` for every chunk of generic memory pool.
///
/// `func` is called with rcu_read_lock held.
///
/// # Safety
/// `pool` is a pool and `func` works with `data`.
#[no_mangle]
pub unsafe extern "C" fn gen_pool_for_each_chunk(
    pool: *mut Pool,
    func: unsafe extern "C" fn(*mut Pool, *mut Chunk, *mut c_void),
    data: *mut c_void,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        lupos_gen_pool_rcu_read_lock();
        for chunk in Chunks::new(pool) {
            func(pool, chunk, data);
        }
        lupos_gen_pool_rcu_read_unlock();
    }
}

/// Checks if an address falls within the range of a pool.
///
/// Check if the range of addresses falls within the specified pool. Returns
/// true if the entire range is contained in the pool and false otherwise.
///
/// # Safety
/// `pool` is a pool.
#[no_mangle]
pub unsafe extern "C" fn gen_pool_has_addr(pool: *mut Pool, start: usize, size: usize) -> bool {
    let end = start.wrapping_add(size).wrapping_sub(1);

    // SAFETY: Guaranteed by the caller.
    unsafe {
        lupos_gen_pool_rcu_read_lock();
        let found =
            Chunks::new(pool).any(|chunk| (*chunk).contains(start) && end <= (*chunk).end_addr);
        lupos_gen_pool_rcu_read_unlock();
        found
    }
}

/// Get available free space of the pool.
///
/// Return available free space of the specified pool.
///
/// # Safety
/// `pool` is a pool.
#[no_mangle]
pub unsafe extern "C" fn gen_pool_avail(pool: *mut Pool) -> usize {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        lupos_gen_pool_rcu_read_lock();
        let sum = Chunks::new(pool).fold(0usize, |sum, chunk| {
            sum.wrapping_add(avail(chunk).load(Relaxed))
        });
        lupos_gen_pool_rcu_read_unlock();
        sum
    }
}

/// Get size in bytes of memory managed by the pool.
///
/// # Safety
/// `pool` is a pool.
#[no_mangle]
pub unsafe extern "C" fn gen_pool_size(pool: *mut Pool) -> usize {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        lupos_gen_pool_rcu_read_lock();
        let sum = Chunks::new(pool).fold(0usize, |sum, chunk| sum.wrapping_add((*chunk).size()));
        lupos_gen_pool_rcu_read_unlock();
        sum
    }
}

/// Set the allocation algorithm.
///
/// Call `algo` for each memory allocation in the pool.
/// If `algo` is NULL use gen_pool_first_fit as default
/// memory allocation function.
///
/// # Safety
/// `pool` is a pool, and `algo` works with `data`.
#[no_mangle]
pub unsafe extern "C" fn gen_pool_set_algo(pool: *mut Pool, algo: Option<Algo>, data: *mut c_void) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        lupos_gen_pool_rcu_read_lock();
        (*pool).algo = algo.or(Some(gen_pool_first_fit));
        (*pool).data = data;
        lupos_gen_pool_rcu_read_unlock();
    }
}

/// Find the first available region of memory matching the size requirement (no alignment
/// constraint).
///
/// `size` is the size of the bitmap in bits, `start` the bit number to start searching
/// at, and `nr` the number of zeroed bits we're looking for.
///
/// # Safety
/// `map` has `size` bits.
#[no_mangle]
pub unsafe extern "C" fn gen_pool_first_fit(
    map: *mut usize,
    size: usize,
    start: usize,
    nr: c_uint,
    _data: *mut c_void,
    _pool: *mut Pool,
    _start_addr: usize,
) -> usize {
    // SAFETY: Guaranteed by the caller.
    unsafe { bitmap_find_next_zero_area_off(map, size, start, nr, 0, 0) }
}

/// Find the first available region of memory matching the size requirement (alignment
/// constraint).
///
/// `data` is a `struct genpool_data_align`, and `start_addr` the start address of the
/// memory chunk.
///
/// # Safety
/// `map` has `size` bits, and `data` and `pool` are valid.
#[no_mangle]
pub unsafe extern "C" fn gen_pool_first_fit_align(
    map: *mut usize,
    size: usize,
    start: usize,
    nr: c_uint,
    data: *mut c_void,
    pool: *mut Pool,
    start_addr: usize,
) -> usize {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let align = (*data.cast::<DataAlign>()).align;
        let order = (*pool).min_alloc_order as c_uint;
        let align_mask = units(align as usize, order).wrapping_sub(1);
        let align_off = (start_addr & align.wrapping_sub(1) as usize).wrapping_shr(order);

        bitmap_find_next_zero_area_off(map, size, start, nr, align_mask, align_off)
    }
}

/// Reserve a specific region.
///
/// `data` is a `struct genpool_data_fixed`.
///
/// # Safety
/// `map` has `size` bits, and `data` and `pool` are valid.
#[no_mangle]
pub unsafe extern "C" fn gen_pool_fixed_alloc(
    map: *mut usize,
    size: usize,
    start: usize,
    nr: c_uint,
    data: *mut c_void,
    pool: *mut Pool,
    _start_addr: usize,
) -> usize {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let offset = (*data.cast::<DataFixed>()).offset;
        let order = (*pool).min_alloc_order as c_uint;
        let offset_bit = offset.wrapping_shr(order);
        if warn_on!(offset & 1usize.wrapping_shl(order).wrapping_sub(1) != 0) {
            return size;
        }

        let from = start.wrapping_add(offset_bit);
        let start_bit = bitmap_find_next_zero_area_off(map, size, from, nr, 0, 0);
        if start_bit != offset_bit {
            return size;
        }
        start_bit
    }
}

/// Find the first available region of memory matching the size requirement. The region
/// will be aligned to the order of the size specified.
///
/// # Safety
/// `map` has `size` bits.
#[no_mangle]
pub unsafe extern "C" fn gen_pool_first_fit_order_align(
    map: *mut usize,
    size: usize,
    start: usize,
    nr: c_uint,
    _data: *mut c_void,
    _pool: *mut Pool,
    _start_addr: usize,
) -> usize {
    let align_mask = (nr as usize).next_power_of_two() - 1;

    // SAFETY: Guaranteed by the caller.
    unsafe { bitmap_find_next_zero_area_off(map, size, start, nr, align_mask, 0) }
}

/// Find the best fitting region of memory matching the size requirement (no alignment
/// constraint).
///
/// Iterate over the bitmap to find the smallest free region
/// which we can allocate the memory.
///
/// # Safety
/// `map` has `size` bits.
#[no_mangle]
pub unsafe extern "C" fn gen_pool_best_fit(
    map: *mut usize,
    size: usize,
    start: usize,
    nr: c_uint,
    _data: *mut c_void,
    _pool: *mut Pool,
    _start_addr: usize,
) -> usize {
    let mut start_bit = size;
    let mut len = size.wrapping_add(1);

    // SAFETY: Guaranteed by the caller.
    unsafe {
        let mut index = bitmap_find_next_zero_area_off(map, size, start, nr, 0, 0);

        while index < size {
            let next_bit = _find_next_bit(map, size, index + nr as usize);
            if next_bit - index < len {
                len = next_bit - index;
                start_bit = index;
                if len == nr as usize {
                    return start_bit;
                }
            }
            index = bitmap_find_next_zero_area_off(map, size, next_bit + 1, nr, 0, 0);
        }
    }
    start_bit
}

/// Frees the pool of a device.
unsafe extern "C" fn devm_gen_pool_release(_dev: *mut device, res: *mut c_void) {
    // SAFETY: The resource is the pointer that devm_gen_pool_create() stored.
    unsafe { gen_pool_destroy(*res.cast::<*mut Pool>()) };
}

/// Whether the pool of a device has the name `data`.
unsafe extern "C" fn devm_gen_pool_match(
    _dev: *mut device,
    res: *mut c_void,
    data: *mut c_void,
) -> c_int {
    // SAFETY: The resource is the pointer that devm_gen_pool_create() stored, and `data`
    // null or a name.
    unsafe {
        let name = (**res.cast::<*mut Pool>()).name;

        // NULL data matches only a pool without an assigned name
        if data.is_null() || name.is_null() {
            return c_int::from(data.is_null() && name.is_null());
        }
        c_int::from(strcmp(name, data.cast()) == 0)
    }
}

/// Obtain the gen_pool (if any) for a device.
///
/// `name` is the name of a gen_pool or NULL, identifies a particular gen_pool on
/// device.
///
/// Returns the gen_pool for the device if one is present, or NULL.
///
/// # Safety
/// `dev` is valid and `name` is null or a string.
#[no_mangle]
pub unsafe extern "C" fn gen_pool_get(dev: *mut device, name: *const c_char) -> *mut Pool {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let name = name.cast_mut().cast();
        let p = devres_find(dev, devm_gen_pool_release, devm_gen_pool_match, name);
        if p.is_null() {
            return null_mut();
        }
        *p.cast::<*mut Pool>()
    }
}

/// `ERR_PTR()`.
fn err_ptr(error: c_int) -> *mut Pool {
    error as isize as *mut Pool
}

/// Managed gen_pool_create().
///
/// Create a new special memory pool that can be used to manage special purpose
/// memory not managed by the regular kmalloc/kfree interface. The pool will be
/// automatically destroyed by the device management code.
///
/// # Safety
/// `dev` is valid and `name` is null or a string.
#[no_mangle]
pub unsafe extern "C" fn devm_gen_pool_create(
    dev: *mut device,
    min_alloc_order: c_int,
    nid: c_int,
    name: *const c_char,
) -> *mut Pool {
    /// `NUMA_NO_NODE`.
    const NO_NODE: c_int = -1;

    // SAFETY: Guaranteed by the caller.
    unsafe {
        let mut pool_name = null();

        // Check that genpool to be created is uniquely addressed on device
        if !gen_pool_get(dev, name).is_null() {
            return err_ptr(-EINVAL);
        }

        if !name.is_null() {
            pool_name = kstrdup_const(name, GFP_KERNEL);
            if pool_name.is_null() {
                return err_ptr(-ENOMEM);
            }
        }

        let ptr = __devres_alloc_node(
            devm_gen_pool_release,
            size_of::<*mut Pool>(),
            GFP_KERNEL,
            NO_NODE,
            c"devm_gen_pool_release".as_ptr(),
        )
        .cast::<*mut Pool>();
        if !ptr.is_null() {
            let pool = gen_pool_create(min_alloc_order, nid);
            if !pool.is_null() {
                *ptr = pool;
                (*pool).name = pool_name;
                devres_add(dev, ptr.cast());

                return pool;
            }
            devres_free(ptr.cast());
        }
        kfree_const(pool_name.cast());
    }
    err_ptr(-ENOMEM)
}
