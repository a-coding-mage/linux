// SPDX-License-Identifier: GPL-2.0-or-later
/* ASN.1 Object identifier (OID) registry
 *
 * Copyright (C) 2012 Red Hat, Inc. All Rights Reserved.
 * Written by David Howells (dhowells@redhat.com)
 */

use core::ffi::{c_char, c_int, c_uint, c_ulong, c_void};

const ASN1_OID: u8 = 6;
const EBADMSG: c_int = 74;
const ENOBUFS: c_int = 105;

/// The tables that lib/build_OID_registry generates, from
/// oid_registry_helpers.c.
#[repr(C)]
struct OidTables {
    /// The start of each OID in `data`; one more than there are OIDs.
    index: *const u16,
    data: *const u8,
    search: *const OidSearch,
    /// `OID__NR`.
    nr: c_uint,
}

// SAFETY: The tables are constant.
unsafe impl Sync for OidTables {}

/// An entry of `oid_search_table`. The `enum OID` bit-field aligns it to 4 bytes.
#[repr(C, align(4))]
#[derive(Clone, Copy)]
struct OidSearch {
    hash: u8,
    oid: u8,
}

extern "C" {
    static lupos_oid_tables: OidTables;

    fn snprintf(buf: *mut c_char, size: usize, fmt: *const c_char, ...) -> c_int;
}

/// Find an OID registration for the specified data; returns an `enum OID`.
///
/// # Safety
/// `data` has `datasize` bytes.
#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn look_up_OID(data: *const c_void, datasize: usize) -> c_uint {
    let octets = data.cast::<u8>();
    // SAFETY: The tables are constant.
    let tables = unsafe { &lupos_oid_tables };

    // Hash the OID data.
    let mut hash = (datasize as c_uint).wrapping_sub(1);
    for i in 0..datasize {
        // SAFETY: Guaranteed by the caller.
        hash = hash.wrapping_add(c_uint::from(unsafe { *octets.add(i) }) * 33);
    }
    let hash = ((hash >> 24) ^ (hash >> 16) ^ (hash >> 8) ^ hash) as u8;

    // Binary search the OID registry.  OIDs are stored in ascending order
    // of hash value then ascending order of size and then in ascending
    // order of reverse value.
    let mut i = 0;
    let mut k = tables.nr as usize;
    while i < k {
        let j = (i + k) / 2;
        // SAFETY: j < nr, and the index has an entry after each OID.
        let (entry, start, end) = unsafe {
            let entry = *tables.search.add(j);
            let index = tables.index.add(entry.oid.into());
            (entry, usize::from(*index), usize::from(*index.add(1)))
        };
        let mut len = end - start;

        let mut order = entry.hash.cmp(&hash).then(len.cmp(&datasize));
        // Variation is most likely to be at the tail end of the
        // OID, so do the comparison in reverse.
        while order.is_eq() && len > 0 {
            len -= 1;
            // SAFETY: Both have the same length.
            order = unsafe { (*tables.data.add(start + len)).cmp(&*octets.add(len)) };
        }

        if order.is_gt() {
            k = j;
        } else if order.is_lt() {
            i = j + 1;
        } else {
            return entry.oid.into();
        }
    }

    tables.nr
}

/// Parse an OID from a bytestream that holds the OID in the format
/// ASN1_OID | length | oid. The length indicator must equal to datasize - 2.
/// -EBADMSG is returned if the bytestream is too short.
///
/// # Safety
/// `data` has `datasize` bytes and `oid` is valid for writes.
#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn parse_OID(
    data: *const c_void,
    datasize: usize,
    oid: *mut c_uint,
) -> c_int {
    let v = data.cast::<u8>();

    // SAFETY: Guaranteed by the caller.
    unsafe {
        // We need 2 bytes of header and at least 1 byte for oid.
        if datasize < 3 || *v != ASN1_OID || usize::from(*v.add(1)) != datasize - 2 {
            return -EBADMSG;
        }

        *oid = look_up_OID(v.add(2).cast(), datasize - 2);
    }
    0
}

/// Print an Object Identifier into a buffer.
///
/// The OID is rendered into the buffer in "a.b.c.d" format and the number of
/// bytes is returned.  -EBADMSG is returned if the data could not be interpreted
/// and -ENOBUFS if the buffer was too small.
///
/// # Safety
/// `data` has `datasize` bytes and `buffer` has `bufsize` bytes.
#[no_mangle]
pub unsafe extern "C" fn sprint_oid(
    data: *const c_void,
    datasize: usize,
    mut buffer: *mut c_char,
    mut bufsize: usize,
) -> c_int {
    // SAFETY: Guaranteed by the caller; snprintf() returns less than bufsize if
    // all of its output fits.
    unsafe {
        let bad = |buffer, bufsize| {
            snprintf(buffer, bufsize, c"(bad)".as_ptr());
            -EBADMSG
        };
        if datasize == 0 {
            return bad(buffer, bufsize);
        }

        let mut octets = core::slice::from_raw_parts(data.cast::<u8>(), datasize).iter();
        let n = c_uint::from(octets.next().copied().unwrap_or(0));
        let mut count = snprintf(buffer, bufsize, c"%u.%u".as_ptr(), n / 40, n % 40);
        let mut ret = count;

        loop {
            if count as usize >= bufsize {
                return -ENOBUFS;
            }
            buffer = buffer.add(count as usize);
            bufsize -= count as usize;

            let Some(&first) = octets.next() else {
                return ret;
            };
            let mut n = first;
            let mut num = c_ulong::from(n & 0x7f);
            while n & 0x80 != 0 {
                let Some(&next) = octets.next() else {
                    return bad(buffer, bufsize);
                };
                n = next;
                num = num << 7 | c_ulong::from(n & 0x7f);
            }
            count = snprintf(buffer, bufsize, c".%lu".as_ptr(), num);
            ret = ret.wrapping_add(count);
        }
    }
}
