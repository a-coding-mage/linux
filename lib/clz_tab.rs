// SPDX-License-Identifier: GPL-2.0
//! The number of significant bits of each byte value.

const fn table() -> [u8; 256] {
    let mut t = [0; 256];
    let mut i = 0;

    while i < t.len() {
        t[i] = (usize::BITS - i.leading_zeros()) as u8;
        i += 1;
    }
    t
}

/// The number of significant bits of each byte value.
#[allow(non_upper_case_globals)]
#[no_mangle]
pub static __clz_tab: [u8; 256] = table();
