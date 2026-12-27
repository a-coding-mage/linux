// SPDX-License-Identifier: GPL-2.0-or-later
/*
 *  fw_tables.c - Parsing support for ACPI and ACPI-like tables provided by
 *                platform or device firmware
 *
 *  Copyright (C) 2001 Paul Diefenbaugh <paul.s.diefenbaugh@intel.com>
 *  Copyright (C) 2023 Intel Corp.
 */

use core::ffi::{c_char, c_int, c_uint, c_ulong, c_void};

const EINVAL: c_int = 22;

type Handler = Option<unsafe extern "C" fn(*mut c_void, c_ulong) -> c_int>;
type HandlerArg = Option<unsafe extern "C" fn(*mut c_void, *mut c_void, c_ulong) -> c_int>;

/// `struct acpi_subtable_proc`.
#[repr(C)]
pub struct Proc {
    id: c_int,
    handler: Handler,
    handler_arg: HandlerArg,
    arg: *mut c_void,
    count: c_int,
}

extern "C" {
    // The messages, in fw_table_helpers.c.
    fn lupos_fw_table_err_length(id: *const c_char, proc_id: c_int);
    fn lupos_fw_table_warn_ignored(
        id: *const c_char,
        proc_id: c_int,
        ignored: c_uint,
        count: c_int,
    );
}

/// `enum acpi_subtable_type`: the format of the subtables' headers.
#[derive(Clone, Copy, PartialEq)]
enum Format {
    Common,
    Hmat,
    Prmt,
    Cedt,
    Cdat,
}

impl Format {
    /// The format in the table with the signature `id`.
    fn new(id: [u8; 4]) -> Self {
        match &id {
            b"HMAT" => Self::Hmat,
            b"PRMT" => Self::Prmt,
            b"CEDT" => Self::Cedt,
            b"CDAT" => Self::Cdat,
            _ => Self::Common,
        }
    }

    fn header_length(self) -> usize {
        match self {
            Self::Common => 2,
            Self::Hmat => 8,
            Self::Prmt | Self::Cedt | Self::Cdat => 4,
        }
    }

    /// The type of the subtable `hdr`.
    ///
    /// # Safety
    /// `hdr` points to a header of this format.
    unsafe fn entry_type(self, hdr: usize) -> u64 {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            match self {
                Self::Hmat => u64::from((hdr as *const u16).read_unaligned()),
                Self::Prmt => 0,
                Self::Common | Self::Cedt | Self::Cdat => u64::from(*(hdr as *const u8)),
            }
        }
    }

    /// The length of the subtable `hdr`.
    ///
    /// # Safety
    /// `hdr` points to a header of this format.
    unsafe fn entry_length(self, hdr: usize) -> usize {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            match self {
                Self::Common => usize::from(*((hdr + 1) as *const u8)),
                Self::Hmat => ((hdr + 4) as *const u32).read_unaligned() as usize,
                Self::Prmt | Self::Cedt | Self::Cdat => {
                    usize::from(((hdr + 2) as *const u16).read_unaligned())
                }
            }
        }
    }
}

/// Copy the first four bytes of `id`, or fewer if it ends before.
///
/// # Safety
/// `id` is a string.
unsafe fn signature(id: *const c_char) -> [u8; 4] {
    let mut signature = [0; 4];

    for (i, byte) in signature.iter_mut().enumerate() {
        // SAFETY: Guaranteed by the caller.
        *byte = unsafe { *id.cast::<u8>().add(i) };
        if *byte == 0 {
            break;
        }
    }
    signature
}

/// # Safety
/// `hdr` is a subtable that ends before `end`, and the handler can be called.
unsafe fn call_handler(proc: &Proc, hdr: usize, end: usize) -> c_int {
    let hdr = hdr as *mut c_void;

    // SAFETY: Guaranteed by the caller.
    unsafe {
        if let Some(handler) = proc.handler {
            return handler(hdr, end as c_ulong);
        }
        if let Some(handler_arg) = proc.handler_arg {
            return handler_arg(hdr, proc.arg, end as c_ulong);
        }
    }
    -EINVAL
}

/// For each `proc_num` find a suitable subtable, and call its handler.
///
/// `id` is the table's signature, `table_size` the size of the root table,
/// `max_length` the maximum size of the table (ignore if 0), and `max_entries` how
/// many entries we can process.
///
/// The table has to include `proc_num` entries. A subtable is parsed when its type
/// is the id of an entry, whose count then grows.
///
/// On success returns sum of all matching entries for all proc handlers. Otherwise,
/// -ENODEV or -EINVAL is returned.
///
/// # Safety
/// The table is mapped, `id` is a string, and `proc` has `proc_num` entries.
#[no_mangle]
pub unsafe extern "C" fn acpi_parse_entries_array(
    id: *mut c_char,
    table_size: c_ulong,
    table_header: *mut c_void,
    max_length: c_ulong,
    proc: *mut Proc,
    proc_num: c_int,
    max_entries: c_uint,
) -> c_int {
    let (table_size, max_length) = (table_size as usize, max_length as usize);
    let table = table_header as usize;

    // SAFETY: Guaranteed by the caller.
    unsafe {
        let format = Format::new(signature(id));
        // The length is behind the signature, but the CDAT has none.
        let length = table + if format == Format::Cdat { 0 } else { 4 };
        let mut table_len = (length as *const u32).read_unaligned() as usize;
        if max_length != 0 && max_length < table_len {
            table_len = max_length;
        }
        let table_end = table.wrapping_add(table_len);
        let mut count: c_int = 0;

        // Parse all entries looking for a match.
        let mut hdr = table.wrapping_add(table_size);

        while hdr.wrapping_add(format.header_length()) < table_end {
            for i in 0..proc_num.max(0) as usize {
                let proc = &mut *proc.add(i);

                // A negative id is no type.
                if format.entry_type(hdr) != i64::from(proc.id) as u64 {
                    continue;
                }

                if (max_entries == 0 || (count as c_uint) < max_entries)
                    && call_handler(proc, hdr, table_end) != 0
                {
                    return -EINVAL;
                }

                proc.count = proc.count.wrapping_add(1);
                count = count.wrapping_add(1);
                break;
            }

            // If entry->length is 0, break from this loop to avoid
            // infinite loop.
            let entry_len = format.entry_length(hdr);
            if entry_len == 0 {
                lupos_fw_table_err_length(id, (*proc).id);
                return -EINVAL;
            }

            hdr = hdr.wrapping_add(entry_len);
        }

        if max_entries != 0 && count as c_uint > max_entries {
            let ignored = (count as c_uint).wrapping_sub(max_entries);
            lupos_fw_table_warn_ignored(id, (*proc).id, ignored, count);
        }

        count
    }
}

/// # Safety
/// `table_header` is null or a mapped CDAT, and the handler can be called.
#[no_mangle]
pub unsafe extern "C" fn cdat_table_parse(
    type_: c_uint,
    handler_arg: HandlerArg,
    arg: *mut c_void,
    table_header: *mut c_void,
    length: c_ulong,
) -> c_int {
    /// `sizeof(struct acpi_table_cdat)`.
    const HEADER: c_ulong = 16;

    let mut proc = Proc {
        id: type_ as c_int,
        handler: None,
        handler_arg,
        arg,
        count: 0,
    };

    if table_header.is_null() {
        return -EINVAL;
    }

    // SAFETY: Guaranteed by the caller.
    unsafe {
        let id = c"CDAT".as_ptr().cast_mut();
        acpi_parse_entries_array(id, HEADER, table_header, length, &mut proc, 1, 0)
    }
}
