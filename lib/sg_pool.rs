// SPDX-License-Identifier: GPL-2.0-only

use core::ffi::{c_char, c_int, c_uint, c_void, CStr};
use core::ptr::null_mut;

type Gfp = c_uint;
type AllocFn = unsafe extern "C" fn(c_uint, Gfp) -> *mut c_void;
type FreeFn = unsafe extern "C" fn(*mut c_void, c_uint);

const ENOMEM: c_int = 12;

/// `SG_CHUNK_SIZE`.
const CHUNK_SIZE: c_uint = 128;
const GFP_ATOMIC: Gfp = 0x820;

/// `struct sg_table`.
#[repr(C)]
pub struct Table {
    sgl: *mut c_void,
    nents: c_uint,
    orig_nents: c_uint,
}

struct Pool {
    size: c_uint,
    name: &'static CStr,
    slab: *mut c_void,
    pool: *mut c_void,
}

const fn pool(size: c_uint, name: &'static CStr) -> Pool {
    Pool {
        size,
        name,
        slab: null_mut(),
        pool: null_mut(),
    }
}

static mut POOLS: [Pool; 5] = [
    pool(8, c"sgpool-8"),
    pool(16, c"sgpool-16"),
    pool(32, c"sgpool-32"),
    pool(64, c"sgpool-64"),
    pool(CHUNK_SIZE, c"sgpool-128"),
];

extern "C" {
    fn mempool_free(element: *mut c_void, pool: *mut c_void);
    fn mempool_destroy(pool: *mut c_void);
    fn kmem_cache_destroy(slab: *mut c_void);
    fn sg_init_table(sgl: *mut c_void, nents: c_uint);
    fn __sg_alloc_table(
        table: *mut Table,
        nents: c_uint,
        max_ents: c_uint,
        first_chunk: *mut c_void,
        nents_first_chunk: c_uint,
        gfp: Gfp,
        alloc: AllocFn,
    ) -> c_int;
    fn __sg_free_table(
        table: *mut Table,
        max_ents: c_uint,
        nents_first_chunk: c_uint,
        free: FreeFn,
        num_ents: c_uint,
    );

    // The slab caches, the memory pools and the messages, in sg_pool_helpers.c.
    fn lupos_sg_pool_create_slab(name: *const c_char, nents: c_uint) -> *mut c_void;
    fn lupos_sg_pool_create_pool(slab: *mut c_void) -> *mut c_void;
    fn lupos_sg_pool_alloc(pool: *mut c_void, gfp: Gfp) -> *mut c_void;
    fn lupos_sg_pool_error(name: *const c_char, what: *const c_char);
}

/// The memory pool for this number of entries.
fn pool_of(nents: c_uint) -> *mut c_void {
    // The number is an `unsigned short` in C.
    let nents = c_uint::from(nents as u16);

    assert!(nents <= CHUNK_SIZE);

    let index = if nents <= 8 {
        0
    } else {
        nents.next_power_of_two().trailing_zeros() as usize - 3
    };
    // SAFETY: Nobody changes the pools after the start-up.
    unsafe { (*(&raw const POOLS))[index].pool }
}

/// # Safety
/// `sgl` comes from `pool_alloc()` with the same number of entries.
unsafe extern "C" fn pool_free(sgl: *mut c_void, nents: c_uint) {
    // SAFETY: Guaranteed by the caller.
    unsafe { mempool_free(sgl, pool_of(nents)) }
}

/// # Safety
/// The pools are initialized.
unsafe extern "C" fn pool_alloc(nents: c_uint, gfp: Gfp) -> *mut c_void {
    // SAFETY: Guaranteed by the caller.
    unsafe { lupos_sg_pool_alloc(pool_of(nents), gfp) }
}

/// Free a previously mapped sg table. `nents_first_chunk` is the number of entries
/// in the (preallocated) first scatterlist chunk, 0 means no such preallocated
/// first chunk.
///
/// Free an sg table previously allocated and setup with sg_alloc_table_chained().
///
/// `nents_first_chunk` has to be same with that same parameter passed to
/// sg_alloc_table_chained().
///
/// # Safety
/// `table` comes from sg_alloc_table_chained().
#[no_mangle]
pub unsafe extern "C" fn sg_free_table_chained(table: *mut Table, mut nents_first_chunk: c_uint) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let nents = (*table).orig_nents;

        if nents <= nents_first_chunk {
            return;
        }

        if nents_first_chunk == 1 {
            nents_first_chunk = 0;
        }

        __sg_free_table(table, CHUNK_SIZE, nents_first_chunk, pool_free, nents);
    }
}

/// Allocate and chain SGLs in an sg table. `first_chunk` is the first SGL, and
/// `nents_first_chunk` its number of entries: 0 means no such preallocated first
/// chunk provided by user.
///
/// Allocate and chain SGLs in an sg table. If `nents` is larger than
/// SG_CHUNK_SIZE a chained sg table will be setup. `first_chunk` is ignored if
/// `nents_first_chunk` <= 1 because user expects the SGL points non-chain SGL.
///
/// # Safety
/// `table` is valid; if there is a first chunk, it has this number of entries and
/// `table->sgl` points to it.
#[no_mangle]
pub unsafe extern "C" fn sg_alloc_table_chained(
    table: *mut Table,
    nents: c_int,
    mut first_chunk: *mut c_void,
    mut nents_first_chunk: c_uint,
) -> c_int {
    let nents = nents as c_uint;

    assert!(nents != 0);

    // SAFETY: Guaranteed by the caller.
    unsafe {
        if !first_chunk.is_null() && nents_first_chunk != 0 && nents <= nents_first_chunk {
            (*table).nents = nents;
            (*table).orig_nents = nents;
            sg_init_table((*table).sgl, nents);
            return 0;
        }

        // User supposes that the 1st SGL includes real entry
        if nents_first_chunk <= 1 {
            first_chunk = null_mut();
            nents_first_chunk = 0;
        }

        let ret = __sg_alloc_table(
            table,
            nents,
            CHUNK_SIZE,
            first_chunk,
            nents_first_chunk,
            GFP_ATOMIC,
            pool_alloc,
        );
        if ret != 0 {
            sg_free_table_chained(table, nents_first_chunk);
        }
        ret
    }
}

/// Create the pools at start-up.
#[no_mangle]
pub extern "C" fn lupos_sg_pool_init() -> c_int {
    // SAFETY: This runs once, before anyone uses the pools.
    let pools = unsafe { &mut *(&raw mut POOLS) };

    if pools.iter_mut().all(create) {
        return 0;
    }

    for sgp in pools {
        // SAFETY: Nobody uses the pools, and both accept null.
        unsafe {
            mempool_destroy(sgp.pool);
            kmem_cache_destroy(sgp.slab);
        }
    }
    -ENOMEM
}

/// Create one pool.
fn create(sgp: &mut Pool) -> bool {
    let name = sgp.name.as_ptr();

    // SAFETY: The name is static.
    unsafe {
        sgp.slab = lupos_sg_pool_create_slab(name, sgp.size);
        if sgp.slab.is_null() {
            lupos_sg_pool_error(name, c"slab".as_ptr());
            return false;
        }

        sgp.pool = lupos_sg_pool_create_pool(sgp.slab);
        if sgp.pool.is_null() {
            lupos_sg_pool_error(name, c"mempool".as_ptr());
            return false;
        }
    }
    true
}
