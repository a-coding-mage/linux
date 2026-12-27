// SPDX-License-Identifier: GPL-2.0-or-later
/*
 * Hash Info: Hash algorithms information
 *
 * Copyright (c) 2013 Dmitry Kasatkin <d.kasatkin@samsung.com>
 */

// The order is that of enum hash_algo in include/uapi/linux/hash_info.h.

use core::ffi::{c_char, c_int, CStr};

const HASH_ALGO_LAST: usize = 23;

/// A pointer to a constant string, which any CPU may read.
#[repr(transparent)]
pub struct Name(*const c_char);

// SAFETY: The strings are constant.
unsafe impl Sync for Name {}

const fn name(s: &'static CStr) -> Name {
    Name(s.as_ptr())
}

/// The name of each hash algorithm.
#[allow(non_upper_case_globals)]
#[no_mangle]
pub static hash_algo_name: [Name; HASH_ALGO_LAST] = [
    name(c"md4"),
    name(c"md5"),
    name(c"sha1"),
    name(c"rmd160"),
    name(c"sha256"),
    name(c"sha384"),
    name(c"sha512"),
    name(c"sha224"),
    name(c"rmd128"),
    name(c"rmd256"),
    name(c"rmd320"),
    name(c"wp256"),
    name(c"wp384"),
    name(c"wp512"),
    name(c"tgr128"),
    name(c"tgr160"),
    name(c"tgr192"),
    name(c"sm3"),
    name(c"streebog256"),
    name(c"streebog512"),
    name(c"sha3-256"),
    name(c"sha3-384"),
    name(c"sha3-512"),
];

/// The digest size of each hash algorithm in bytes.
#[allow(non_upper_case_globals)]
#[no_mangle]
pub static hash_digest_size: [c_int; HASH_ALGO_LAST] = [
    16, // md4
    16, // md5
    20, // sha1
    20, // rmd160
    32, // sha256
    48, // sha384
    64, // sha512
    28, // sha224
    16, // rmd128
    32, // rmd256
    40, // rmd320
    32, // wp256
    48, // wp384
    64, // wp512
    16, // tgr128
    20, // tgr160
    24, // tgr192
    32, // sm3
    32, // streebog256
    64, // streebog512
    32, // sha3-256
    48, // sha3-384
    64, // sha3-512
];
