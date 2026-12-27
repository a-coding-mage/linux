// SPDX-License-Identifier: GPL-2.0
/*
 * NETLINK      Netlink attributes
 *
 * 		Authors:	Thomas Graf <tgraf@suug.ch>
 * 				Alexey Kuznetsov <kuznet@ms2.inr.ac.ru>
 */

use core::arch::asm;
use core::ffi::{c_int, c_uint, c_void, CStr};
use core::mem::size_of;
use core::ptr::{null, null_mut};

use crate::layout::{
    c_char, netlink_ext_ack, netlink_range_validation, netlink_range_validation_signed, nla_policy,
    nlattr, sk_buff,
};
use crate::warn::{warn_on, warn_on_once};

type Gfp = c_uint;

const EINVAL: c_int = 22;
const ERANGE: c_int = 34;
const E2BIG: isize = 7;
const EMSGSIZE: c_int = 90;

/// `NLA_HDRLEN`.
const HDRLEN: c_int = size_of::<nlattr>() as c_int;
/// `NLA_F_NESTED`.
const F_NESTED: u16 = 1 << 15;
/// `NLA_TYPE_MASK`: without `NLA_F_NESTED` and `NLA_F_NET_BYTEORDER`.
const TYPE_MASK: u16 = !(3 << 14);

// The types of attributes: `NLA_UNSPEC` and the following.
const UNSPEC: u8 = 0;
const U8: u8 = 1;
const U16: u8 = 2;
const U32: u8 = 3;
const U64: u8 = 4;
const STRING: u8 = 5;
const FLAG: u8 = 6;
const MSECS: u8 = 7;
const NESTED: u8 = 8;
const NESTED_ARRAY: u8 = 9;
const NUL_STRING: u8 = 10;
const BINARY: u8 = 11;
const S8: u8 = 12;
const S16: u8 = 13;
const S32: u8 = 14;
const S64: u8 = 15;
const BITFIELD32: u8 = 16;
const REJECT: u8 = 17;
const BE16: u8 = 18;
const BE32: u8 = 19;
const SINT: u8 = 20;
const UINT: u8 = 21;
/// `NLA_TYPE_MAX`.
const TYPE_MAX: u8 = UINT;

// `enum nla_policy_validation`.
const VALIDATE_RANGE: u8 = 1;
const VALIDATE_RANGE_WARN_TOO_LONG: u8 = 2;
const VALIDATE_MIN: u8 = 3;
const VALIDATE_MAX: u8 = 4;
const VALIDATE_MASK: u8 = 5;
const VALIDATE_RANGE_PTR: u8 = 6;
const VALIDATE_FUNCTION: u8 = 7;

// `enum netlink_validation`.
const TRAILING: c_uint = 1;
const MAXTYPE: c_uint = 2;
const STRICT_UNSPEC: c_uint = 4;
const STRICT_ATTRS: c_uint = 8;
const STRICT_NESTED: c_uint = 16;
/// `NL_VALIDATE_STRICT`.
const STRICT: c_uint = TRAILING | MAXTYPE | STRICT_UNSPEC | STRICT_ATTRS | STRICT_NESTED;

/// `MAX_POLICY_RECURSION_DEPTH`: nested policies might refer back to the original
/// policy in some cases, and userspace could try to
/// abuse that and recurse by nesting in the right
/// ways. Limit recursion to avoid this problem.
const MAX_DEPTH: c_uint = 10;

/// For these data types, attribute length should be exactly the given
/// size. However, to maintain compatibility with broken commands, if the
/// attribute length does not match the expected size a warning is emitted
/// to the user that the command is sending invalid data and needs to be fixed.
fn exact_len(kind: u8) -> c_int {
    match kind {
        U8 | S8 => 1,
        U16 | S16 | BE16 => 2,
        U32 | S32 | BE32 => 4,
        U64 | S64 => 8,
        _ => 0,
    }
}

/// `nla_attr_minlen`.
fn min_len(kind: u8) -> c_int {
    match kind {
        MSECS => 8,
        NESTED => HDRLEN,
        _ => exact_len(kind),
    }
}

// The lockdep structures inside a socket buffer are empty without lockdep.
#[allow(improper_ctypes)]
extern "C" {
    fn memcpy(dst: *mut c_void, src: *const c_void, n: usize) -> *mut c_void;
    fn memset(dst: *mut c_void, c: c_int, n: usize) -> *mut c_void;
    fn memcmp(a: *const c_void, b: *const c_void, n: usize) -> c_int;
    fn memchr(s: *const c_void, c: c_int, n: usize) -> *mut c_void;
    fn strlen(s: *const c_char) -> usize;

    fn do_trace_netlink_extack(msg: *const c_char);
    fn skb_put(skb: *mut sk_buff, len: c_uint) -> *mut c_void;

    // The allocator, the messages and the inline functions of C, in nlattr_helpers.c.
    fn lupos_nla_alloc(size: usize, flags: Gfp) -> *mut c_void;
    fn lupos_nla_warn_len(kind: c_int);
    fn lupos_nla_warn_leftover(rem: c_int);
    fn lupos_nla_bug_on(condition: bool);
    fn lupos_nla_tailroom(skb: *const sk_buff) -> c_int;
}

/// `array_index_nospec()`: `index`, or 0 when it is speculatively out of bounds.
#[inline(always)]
fn index_nospec(index: usize, size: usize) -> usize {
    let mask: usize;

    // SAFETY: Only computes a value.
    unsafe {
        asm!("cmp {0}, {1}", "sbb {2}, {2}", in(reg) index, in(reg) size, out(reg) mask,
             options(pure, nomem, nostack));
    }
    index & mask
}

/// `NLA_ALIGN()`.
fn align(len: c_int) -> c_int {
    len.wrapping_add(3) & !3
}

/// `nla_total_size()`.
fn total_size(payload: c_int) -> c_int {
    align(HDRLEN.wrapping_add(payload))
}

/// An attribute.
///
/// # Safety
/// For each function, the attribute is valid, with its payload.
trait Attribute: Copy {
    unsafe fn len(self) -> c_int;
    unsafe fn kind(self) -> u16;
    unsafe fn data(self) -> *mut u8;
    unsafe fn payload<T: Copy>(self) -> T;
    unsafe fn copy_u64(self) -> u64;
}

impl Attribute for *const nlattr {
    /// `nla_len()`.
    #[inline(always)]
    unsafe fn len(self) -> c_int {
        // SAFETY: Guaranteed by the caller.
        c_int::from(unsafe { (*self).nla_len }) - HDRLEN
    }

    /// `nla_type()`.
    #[inline(always)]
    unsafe fn kind(self) -> u16 {
        // SAFETY: Guaranteed by the caller.
        unsafe { (*self).nla_type & TYPE_MASK }
    }

    /// `nla_data()`.
    #[inline(always)]
    unsafe fn data(self) -> *mut u8 {
        self.cast_mut().cast::<u8>().wrapping_add(HDRLEN as usize)
    }

    /// `nla_get_u8()` and similar functions, which do not look at the length.
    #[inline(always)]
    unsafe fn payload<T: Copy>(self) -> T {
        // SAFETY: Guaranteed by the caller.
        unsafe { self.data().cast::<T>().read_unaligned() }
    }

    /// `nla_get_u64()`: a short payload is filled up with zeroes.
    unsafe fn copy_u64(self) -> u64 {
        let mut value = 0u64;
        // SAFETY: Guaranteed by the caller.
        unsafe { nla_memcpy((&raw mut value).cast(), self, 8) };
        value
    }
}

/// `nla_for_each_attr()`, whose rest is in `rem` at the end.
struct Attributes {
    next: *const nlattr,
    rem: c_int,
}

impl Attributes {
    /// # Safety
    /// `head` is a stream of `len` bytes, which is valid while the iterator is in use.
    #[inline(always)]
    unsafe fn new(head: *const nlattr, len: c_int) -> Self {
        Self {
            next: head,
            rem: len,
        }
    }
}

impl Iterator for Attributes {
    type Item = *const nlattr;

    #[inline(always)]
    fn next(&mut self) -> Option<*const nlattr> {
        let nla = self.next;

        // nla_ok()
        if self.rem < HDRLEN {
            return None;
        }
        // SAFETY: Guaranteed by the caller of `new()`: the header is inside the stream.
        let len = c_int::from(unsafe { (*nla).nla_len });
        if len < HDRLEN || len > self.rem {
            return None;
        }

        // nla_next()
        self.rem -= align(len);
        self.next = nla.wrapping_byte_add(align(len) as usize);
        Some(nla)
    }
}

/// `NL_SET_ERR_MSG()`.
///
/// # Safety
/// `extack` is null or valid.
unsafe fn set_msg(extack: *mut netlink_ext_ack, msg: &'static CStr) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        do_trace_netlink_extack(msg.as_ptr().cast());
        if !extack.is_null() {
            (*extack)._msg = msg.as_ptr().cast();
        }
    }
}

/// `NL_SET_ERR_MSG_ATTR_POL()`: the policy may be null.
///
/// # Safety
/// `extack` is null or valid.
#[cold]
unsafe fn set_msg_attr(
    extack: *mut netlink_ext_ack,
    nla: *const nlattr,
    pt: *const nla_policy,
    msg: &'static CStr,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        set_msg(extack, msg);
        if !extack.is_null() {
            (*extack).bad_attr = nla;
            (*extack).policy = pt;
        }
    }
}

/// `validate_nla_bitfield32()`.
///
/// # Safety
/// The attribute is valid and has 8 bytes.
unsafe fn validate_bitfield32(nla: *const nlattr, valid_flags_mask: u32) -> c_int {
    // SAFETY: Guaranteed by the caller.
    let [value, selector] = unsafe { nla.payload::<[u32; 2]>() };

    // disallow invalid bit selector, invalid bit values, and valid bit values that are
    // not selected
    if valid_flags_mask == 0
        || selector & !valid_flags_mask != 0
        || value & !valid_flags_mask != 0
        || value & !selector != 0
    {
        return -EINVAL;
    }
    0
}

/// What the validation of a stream of attributes needs.
#[derive(Clone, Copy)]
struct Validation {
    maxtype: c_int,
    policy: *const nla_policy,
    validate: c_uint,
    extack: *mut netlink_ext_ack,
    depth: c_uint,
}

/// `nla_validate_array()`.
///
/// # Safety
/// `head` is a stream of `len` bytes, and `with` is valid.
unsafe fn validate_array(head: *const nlattr, len: c_int, with: Validation) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        for entry in Attributes::new(head, len) {
            let len = entry.len();
            if len == 0 {
                continue;
            }

            if len < HDRLEN {
                set_msg_attr(with.extack, entry, with.policy, c"Array element too short");
                return -ERANGE;
            }

            let ret = validate_parse(entry.data().cast(), len, with.nested(), null_mut());
            if ret < 0 {
                return ret;
            }
        }
    }
    0
}

impl Validation {
    /// One level deeper.
    fn nested(self) -> Self {
        Self {
            depth: self.depth + 1,
            ..self
        }
    }
}

/// The limits of an unsigned attribute.
///
/// # Safety
/// `pt` is a valid policy and `range` is valid.
#[no_mangle]
pub unsafe extern "C" fn nla_get_range_unsigned(
    pt: *const nla_policy,
    range: *mut netlink_range_validation,
) {
    // SAFETY: Guaranteed by the caller. The validation type tells which field is used.
    unsafe {
        let pt = &*pt;
        let limits = pt.__bindgen_anon_1.__bindgen_anon_1;

        warn_on_once!(
            pt.validation_type != VALIDATE_RANGE_PTR && (limits.min < 0 || limits.max < 0)
        );

        (*range).min = 0;
        (*range).max = match pt.type_ {
            U8 => u64::from(u8::MAX),
            U16 | BE16 | BINARY => u64::from(u16::MAX),
            U32 | BE32 => u64::from(u32::MAX),
            U64 | UINT | MSECS => u64::MAX,
            _ => {
                warn_on_once!(true);
                return;
            }
        };

        match pt.validation_type {
            VALIDATE_RANGE | VALIDATE_RANGE_WARN_TOO_LONG => {
                (*range).min = i64::from(limits.min) as u64;
                (*range).max = i64::from(limits.max) as u64;
            }
            VALIDATE_RANGE_PTR => *range = *pt.__bindgen_anon_1.range,
            VALIDATE_MIN => (*range).min = i64::from(limits.min) as u64,
            VALIDATE_MAX => (*range).max = i64::from(limits.max) as u64,
            _ => {}
        }
    }
}

/// The value of an unsigned attribute, except `NLA_MSECS` and `NLA_BINARY`.
///
/// # Safety
/// The attribute is valid and long enough for the type.
unsafe fn unsigned(kind: u8, nla: *const nlattr) -> Option<u64> {
    // SAFETY: Guaranteed by the caller.
    Some(unsafe {
        match kind {
            U8 => u64::from(nla.payload::<u8>()),
            U16 => u64::from(nla.payload::<u16>()),
            U32 => u64::from(nla.payload::<u32>()),
            U64 => nla.copy_u64(),
            // nla_get_uint()
            UINT if nla.len() == 4 => u64::from(nla.payload::<u32>()),
            UINT => nla.copy_u64(),
            BE16 => u64::from(u16::from_be(nla.payload())),
            BE32 => u64::from(u32::from_be(nla.payload())),
            _ => return None,
        }
    })
}

/// `nla_validate_range_unsigned()`.
///
/// # Safety
/// `pt` is a valid policy, the attribute is valid and long enough for the type, and
/// `extack` is null or valid.
unsafe fn validate_range_unsigned(
    pt: *const nla_policy,
    nla: *const nlattr,
    extack: *mut netlink_ext_ack,
    validate: c_uint,
) -> c_int {
    let mut range = netlink_range_validation { min: 0, max: 0 };

    // SAFETY: Guaranteed by the caller.
    unsafe {
        let kind = (*pt).type_;
        let value = match kind {
            MSECS => nla.copy_u64(),
            BINARY => i64::from(nla.len()) as u64,
            _ => match unsigned(kind, nla) {
                Some(value) => value,
                None => return -EINVAL,
            },
        };

        nla_get_range_unsigned(pt, &mut range);

        if (*pt).validation_type == VALIDATE_RANGE_WARN_TOO_LONG
            && kind == BINARY
            && value > range.max
        {
            lupos_nla_warn_len(c_int::from(kind));
            if validate & STRICT_ATTRS != 0 {
                set_msg_attr(extack, nla, pt, c"invalid attribute length");
                return -EINVAL;
            }

            // this assumes min <= max (don't validate against min)
            return 0;
        }

        if value < range.min || value > range.max {
            let msg = if kind == BINARY {
                c"binary attribute size out of range"
            } else {
                c"integer out of range"
            };
            set_msg_attr(extack, nla, pt, msg);
            return -ERANGE;
        }
    }
    0
}

/// The limits of a signed attribute.
///
/// # Safety
/// `pt` is a valid policy and `range` is valid.
#[no_mangle]
pub unsafe extern "C" fn nla_get_range_signed(
    pt: *const nla_policy,
    range: *mut netlink_range_validation_signed,
) {
    // SAFETY: Guaranteed by the caller. The validation type tells which field is used.
    unsafe {
        let pt = &*pt;
        let limits = pt.__bindgen_anon_1.__bindgen_anon_1;

        let (min, max) = match pt.type_ {
            S8 => (i64::from(i8::MIN), i64::from(i8::MAX)),
            S16 => (i64::from(i16::MIN), i64::from(i16::MAX)),
            S32 => (i64::from(i32::MIN), i64::from(i32::MAX)),
            S64 | SINT => (i64::MIN, i64::MAX),
            _ => {
                warn_on_once!(true);
                return;
            }
        };
        (*range).min = min;
        (*range).max = max;

        match pt.validation_type {
            VALIDATE_RANGE => {
                (*range).min = i64::from(limits.min);
                (*range).max = i64::from(limits.max);
            }
            VALIDATE_RANGE_PTR => *range = *pt.__bindgen_anon_1.range_signed,
            VALIDATE_MIN => (*range).min = i64::from(limits.min),
            VALIDATE_MAX => (*range).max = i64::from(limits.max),
            _ => {}
        }
    }
}

/// `nla_validate_int_range_signed()`.
///
/// # Safety
/// As for `validate_range_unsigned()`.
unsafe fn validate_range_signed(
    pt: *const nla_policy,
    nla: *const nlattr,
    extack: *mut netlink_ext_ack,
) -> c_int {
    let mut range = netlink_range_validation_signed { min: 0, max: 0 };

    // SAFETY: Guaranteed by the caller.
    unsafe {
        let value = match (*pt).type_ {
            S8 => i64::from(nla.payload::<i8>()),
            S16 => i64::from(nla.payload::<i16>()),
            S32 => i64::from(nla.payload::<i32>()),
            // nla_get_sint()
            SINT if nla.len() == 4 => i64::from(nla.payload::<i32>()),
            S64 | SINT => nla.copy_u64() as i64,
            _ => return -EINVAL,
        };

        nla_get_range_signed(pt, &mut range);

        if value < range.min || value > range.max {
            set_msg_attr(extack, nla, pt, c"integer out of range");
            return -ERANGE;
        }
    }
    0
}

/// `nla_validate_int_range()`.
///
/// # Safety
/// As for `validate_range_unsigned()`.
unsafe fn validate_int_range(
    pt: *const nla_policy,
    nla: *const nlattr,
    extack: *mut netlink_ext_ack,
    validate: c_uint,
) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        match (*pt).type_ {
            U8 | U16 | U32 | U64 | UINT | MSECS | BINARY | BE16 | BE32 => {
                validate_range_unsigned(pt, nla, extack, validate)
            }
            S8 | S16 | S32 | S64 | SINT => validate_range_signed(pt, nla, extack),
            _ => {
                warn_on!(true);
                -EINVAL
            }
        }
    }
}

/// `nla_validate_mask()`.
///
/// # Safety
/// As for `validate_range_unsigned()`.
unsafe fn validate_mask(
    pt: *const nla_policy,
    nla: *const nlattr,
    extack: *mut netlink_ext_ack,
) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let Some(value) = unsigned((*pt).type_, nla) else {
            return -EINVAL;
        };

        if value & !u64::from((*pt).__bindgen_anon_1.mask) != 0 {
            set_msg_attr(extack, nla, null(), c"reserved bit set");
            return -EINVAL;
        }
    }
    0
}

/// `validate_nla()`.
///
/// # Safety
/// The attribute is valid, and so is `with`, with a policy.
unsafe fn validate_nla(nla: *const nlattr, mut with: Validation) -> c_int {
    let extack = with.extack;

    // SAFETY: Guaranteed by the caller. The type of the policy tells which field is used.
    unsafe {
        let strict_start_type = (*with.policy).__bindgen_anon_1.strict_start_type;
        let mut attrlen = nla.len();
        let kind = nla.kind();

        if strict_start_type != 0 && kind >= strict_start_type {
            with.validate |= STRICT;
        }
        let validate = with.validate;

        if kind == 0 || c_int::from(kind) > with.maxtype {
            return 0;
        }

        let index = index_nospec(usize::from(kind), with.maxtype as usize + 1);
        let pt = with.policy.add(index);
        let policy = &*pt;
        let limit = c_int::from(policy.len);

        // "Attribute failed policy validation"
        let failed = |err: c_int| {
            set_msg_attr(extack, nla, pt, c"Attribute failed policy validation");
            err
        };

        bug_on_type(policy.type_);

        let exact = exact_len(policy.type_);
        if exact != 0 && attrlen != exact {
            lupos_nla_warn_len(index as c_int);
            if validate & STRICT_ATTRS != 0 {
                set_msg_attr(extack, nla, pt, c"invalid attribute length");
                return -EINVAL;
            }
        }

        if validate & STRICT_NESTED != 0 {
            let has_flag = (*nla).nla_type & F_NESTED != 0;
            let is_nested = policy.type_ == NESTED || policy.type_ == NESTED_ARRAY;

            if is_nested && !has_flag {
                set_msg_attr(extack, nla, pt, c"NLA_F_NESTED is missing");
                return -EINVAL;
            }
            if !is_nested && policy.type_ != UNSPEC && has_flag {
                set_msg_attr(extack, nla, pt, c"NLA_F_NESTED not expected");
                return -EINVAL;
            }
        }

        match policy.type_ {
            REJECT => {
                let message = policy.__bindgen_anon_1.reject_message;
                if !extack.is_null() && !message.is_null() {
                    // NL_SET_BAD_ATTR()
                    (*extack).bad_attr = nla;
                    (*extack).policy = null();
                    (*extack)._msg = message;
                    return -EINVAL;
                }
                return failed(-EINVAL);
            }

            FLAG if attrlen > 0 => return failed(-ERANGE),
            FLAG => {}

            SINT | UINT if attrlen != 4 && attrlen != 8 => {
                set_msg_attr(extack, nla, pt, c"invalid attribute length");
                return -EINVAL;
            }
            SINT | UINT => {}

            BITFIELD32 => {
                if attrlen != 8 {
                    return failed(-ERANGE);
                }

                let err = validate_bitfield32(nla, policy.__bindgen_anon_1.bitfield32_valid);
                if err != 0 {
                    return failed(err);
                }
            }

            NUL_STRING | STRING => {
                if policy.type_ == NUL_STRING {
                    let minlen = if limit != 0 {
                        attrlen.min(limit + 1)
                    } else {
                        attrlen
                    };

                    if minlen == 0 || memchr(nla.data().cast(), 0, minlen as usize).is_null() {
                        return failed(-EINVAL);
                    }
                }

                if attrlen < 1 {
                    return failed(-ERANGE);
                }

                if limit != 0 {
                    if *nla.data().add(attrlen as usize - 1) == 0 {
                        attrlen -= 1;
                    }

                    if attrlen > limit {
                        return failed(-ERANGE);
                    }
                }
            }

            BINARY if limit != 0 && attrlen > limit => return failed(-ERANGE),
            BINARY => {}

            // a nested attributes is allowed to be empty; if its not,
            // it must have a size of at least NLA_HDRLEN.
            NESTED | NESTED_ARRAY if attrlen == 0 => {}
            NESTED | NESTED_ARRAY => {
                if attrlen < HDRLEN {
                    return failed(-ERANGE);
                }

                let nested = Validation {
                    maxtype: limit,
                    policy: policy.__bindgen_anon_1.nested_policy,
                    ..with
                };
                if !nested.policy.is_null() {
                    let head = nla.data().cast();
                    let err = if policy.type_ == NESTED {
                        validate_parse(head, attrlen, nested.nested(), null_mut())
                    } else {
                        validate_array(head, attrlen, nested)
                    };
                    if err < 0 {
                        // return directly to preserve the inner
                        // error message/attribute pointer
                        return err;
                    }
                }
            }

            UNSPEC => {
                if validate & STRICT_UNSPEC != 0 {
                    set_msg_attr(extack, nla, null(), c"Unsupported attribute");
                    return -EINVAL;
                }
                if attrlen < limit {
                    return failed(-ERANGE);
                }
            }

            kind => {
                let minlen = if limit != 0 { limit } else { min_len(kind) };

                if attrlen < minlen {
                    return failed(-ERANGE);
                }
            }
        }

        // further validation
        match policy.validation_type {
            VALIDATE_RANGE_PTR
            | VALIDATE_RANGE
            | VALIDATE_RANGE_WARN_TOO_LONG
            | VALIDATE_MIN
            | VALIDATE_MAX => validate_int_range(pt, nla, extack, validate),
            VALIDATE_MASK => validate_mask(pt, nla, extack),
            VALIDATE_FUNCTION => match policy.__bindgen_anon_1.validate {
                Some(function) => function(nla, extack),
                None => 0,
            },
            _ => 0,
        }
    }
}

/// `BUG_ON(pt->type > NLA_TYPE_MAX)`.
#[inline(always)]
fn bug_on_type(kind: u8) {
    if kind > TYPE_MAX {
        // SAFETY: Always safe to call.
        unsafe { lupos_nla_bug_on(true) };
    }
}

/// `__nla_validate_parse()`.
///
/// # Safety
/// `head` is a stream of `len` bytes, `with` is valid, and `tb` is null or has
/// `maxtype + 1` entries.
unsafe fn validate_parse(
    head: *const nlattr,
    len: c_int,
    with: Validation,
    tb: *mut *mut nlattr,
) -> c_int {
    let extack = with.extack;

    // SAFETY: Guaranteed by the caller.
    unsafe {
        if with.depth >= MAX_DEPTH {
            set_msg(extack, c"allowed policy recursion depth exceeded");
            return -EINVAL;
        }

        if !tb.is_null() {
            let size = size_of::<*mut nlattr>() * (with.maxtype + 1) as usize;
            memset(tb.cast(), 0, size);
        }

        let mut attributes = Attributes::new(head, len);
        for nla in attributes.by_ref() {
            let kind = nla.kind();

            if kind == 0 || c_int::from(kind) > with.maxtype {
                if with.validate & MAXTYPE != 0 {
                    set_msg_attr(extack, nla, null(), c"Unknown attribute type");
                    return -EINVAL;
                }
                continue;
            }
            if !with.policy.is_null() {
                let err = validate_nla(nla, with);
                if err < 0 {
                    return err;
                }
            }

            if !tb.is_null() {
                let index = index_nospec(usize::from(kind), with.maxtype as usize + 1);
                *tb.add(index) = nla.cast_mut();
            }
        }

        if attributes.rem > 0 {
            lupos_nla_warn_leftover(attributes.rem);
            set_msg(extack, c"bytes leftover after parsing attributes");
            if with.validate & TRAILING != 0 {
                return -EINVAL;
            }
        }
    }
    0
}

/// Validate a stream of attributes.
///
/// Validates all attributes in the specified attribute stream against the
/// specified policy. Validation depends on the validate flags passed, see
/// `enum netlink_validation` for more details on that.
/// See documentation of struct nla_policy for more details.
///
/// Returns 0 on success or a negative error code.
///
/// # Safety
/// `head` is a stream of `len` bytes, `policy` is null or has `maxtype + 1` entries, and
/// `extack` is null or valid.
#[no_mangle]
pub unsafe extern "C" fn __nla_validate(
    head: *const nlattr,
    len: c_int,
    maxtype: c_int,
    policy: *const nla_policy,
    validate: c_uint,
    extack: *mut netlink_ext_ack,
) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe { __nla_parse(null_mut(), maxtype, head, len, policy, validate, extack) }
}

/// Determine the max. length of a policy.
///
/// Determines the max. length of the policy.  It is currently used
/// to allocated Netlink buffers roughly the size of the actual
/// message.
///
/// # Safety
/// `p` has `n` policies.
#[no_mangle]
pub unsafe extern "C" fn nla_policy_len(p: *const nla_policy, n: c_int) -> c_int {
    let mut len: c_int = 0;

    for i in 0..n {
        // SAFETY: Guaranteed by the caller.
        let policy = unsafe { &*p.offset(i as isize) };
        let payload = if policy.len != 0 {
            c_int::from(policy.len)
        } else {
            // This is the exact length if there is one.
            min_len(policy.type_)
        };
        if payload != 0 {
            len = len.wrapping_add(total_size(payload));
        }
    }
    len
}

/// Parse a stream of attributes into a tb buffer.
///
/// Parses a stream of attributes and stores a pointer to each attribute in
/// the tb array accessible via the attribute type.
/// Validation is controlled by the `validate` parameter.
///
/// Returns 0 on success or a negative error code.
///
/// # Safety
/// As for `__nla_validate()`, and `tb` is null or has `maxtype + 1` entries.
#[no_mangle]
pub unsafe extern "C" fn __nla_parse(
    tb: *mut *mut nlattr,
    maxtype: c_int,
    head: *const nlattr,
    len: c_int,
    policy: *const nla_policy,
    validate: c_uint,
    extack: *mut netlink_ext_ack,
) -> c_int {
    let with = Validation {
        maxtype,
        policy,
        validate,
        extack,
        depth: 0,
    };

    // SAFETY: Guaranteed by the caller.
    unsafe { validate_parse(head, len, with, tb) }
}

/// Find a specific attribute in a stream of attributes.
///
/// Returns the first attribute in the stream matching the specified type.
///
/// # Safety
/// `head` is a stream of `len` bytes.
#[no_mangle]
pub unsafe extern "C" fn nla_find(head: *const nlattr, len: c_int, attrtype: c_int) -> *mut nlattr {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        Attributes::new(head, len)
            .find(|nla| c_int::from(nla.kind()) == attrtype)
            .map_or(null_mut(), <*const nlattr>::cast_mut)
    }
}

/// The length of a string without a NUL at the end.
///
/// # Safety
/// The attribute is valid.
unsafe fn string_len(nla: *const nlattr) -> usize {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let len = nla.len() as usize;
        if len > 0 && *nla.data().add(len - 1) == 0 {
            return len - 1;
        }
        len
    }
}

/// Copy string attribute payload into a sized buffer.
///
/// Copies at most dstsize - 1 bytes into the destination buffer.
/// Unlike strscpy() the destination buffer is always padded out.
///
/// Return:
/// * srclen - Returns `nla` length (not including the trailing NUL).
/// * -E2BIG - If `dstsize` is 0 or greater than U16_MAX or `nla` length greater
///            than `dstsize`.
///
/// # Safety
/// `dst` has `dstsize` bytes and the attribute is valid.
#[no_mangle]
pub unsafe extern "C" fn nla_strscpy(
    dst: *mut c_char,
    nla: *const nlattr,
    dstsize: usize,
) -> isize {
    if dstsize == 0 || warn_on_once!(dstsize > usize::from(u16::MAX)) {
        return -E2BIG;
    }

    // SAFETY: Guaranteed by the caller.
    unsafe {
        let srclen = string_len(nla);
        let (len, ret) = if srclen >= dstsize {
            (dstsize - 1, -E2BIG)
        } else {
            (srclen, srclen as isize)
        };

        memcpy(dst.cast(), nla.data().cast(), len);
        // Zero pad end of dst.
        memset(dst.add(len).cast(), 0, dstsize - len);
        ret
    }
}

/// Copy string attribute payload into a newly allocated buffer.
///
/// Returns a pointer to the allocated buffer or NULL on error.
///
/// # Safety
/// The attribute is valid.
#[no_mangle]
pub unsafe extern "C" fn nla_strdup(nla: *const nlattr, flags: Gfp) -> *mut c_char {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let srclen = string_len(nla);
        let dst = lupos_nla_alloc(srclen + 1, flags).cast::<c_char>();
        if !dst.is_null() {
            memcpy(dst.cast(), nla.data().cast(), srclen);
            *dst.add(srclen) = 0;
        }
        dst
    }
}

/// Copy a netlink attribute into another memory area.
///
/// Note: The number of bytes copied is limited by the length of
///       attribute's payload. memcpy
///
/// Returns the number of bytes copied.
///
/// # Safety
/// `dest` has `count` bytes and the attribute is valid.
#[no_mangle]
pub unsafe extern "C" fn nla_memcpy(dest: *mut c_void, src: *const nlattr, count: c_int) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let minlen = count.min(src.len());

        memcpy(dest, src.data().cast(), minlen as usize);
        if count > minlen {
            memset(
                dest.wrapping_byte_offset(minlen as isize),
                0,
                (count - minlen) as usize,
            );
        }
        minlen
    }
}

/// Compare an attribute with sized memory area.
///
/// # Safety
/// `data` has `size` bytes and the attribute is valid.
#[no_mangle]
pub unsafe extern "C" fn nla_memcmp(nla: *const nlattr, data: *const c_void, size: usize) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let d = (nla.len() as usize).wrapping_sub(size) as c_int;
        if d == 0 {
            return memcmp(nla.data().cast(), data, size);
        }
        d
    }
}

/// Compare a string attribute against a string.
///
/// # Safety
/// `str` is a string and the attribute is valid.
#[no_mangle]
pub unsafe extern "C" fn nla_strcmp(nla: *const nlattr, str: *const c_char) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let len = strlen(str) as c_int;
        let mut attrlen = nla.len();

        while attrlen > 0 && *nla.data().add(attrlen as usize - 1) == 0 {
            attrlen -= 1;
        }

        let d = attrlen.wrapping_sub(len);
        if d == 0 {
            return memcmp(nla.data().cast(), str.cast(), len as usize);
        }
        d
    }
}

/// Whether the socket buffer has no room for `len` bytes.
///
/// # Safety
/// `skb` is valid.
unsafe fn no_room(skb: *mut sk_buff, len: c_int) -> bool {
    // SAFETY: Guaranteed by the caller.
    unsafe { lupos_nla_tailroom(skb) < len }
}

/// Reserve room for attribute on the skb.
///
/// Adds a netlink attribute header to a socket buffer and reserves
/// room for the payload but does not copy it.
///
/// The caller is responsible to ensure that the skb provides enough
/// tailroom for the attribute header and payload.
///
/// # Safety
/// `skb` is valid and has the room.
#[no_mangle]
pub unsafe extern "C" fn __nla_reserve(
    skb: *mut sk_buff,
    attrtype: c_int,
    attrlen: c_int,
) -> *mut nlattr {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let total = total_size(attrlen);
        let size = HDRLEN.wrapping_add(attrlen);
        let nla = skb_put(skb, total as c_uint).cast::<nlattr>();
        (*nla).nla_type = attrtype as u16;
        (*nla).nla_len = size as u16;

        // nla_padlen()
        let end = nla.cast::<u8>().add(usize::from((*nla).nla_len));
        end.write_bytes(0, (total - size) as usize);
        nla
    }
}

/// Reserve room for attribute on the skb and align it.
///
/// Adds a netlink attribute header to a socket buffer and reserves
/// room for the payload but does not copy it. It also ensure that this
/// attribute will have a 64-bit aligned nla_data() area, which it always has on an
/// architecture with efficient unaligned access.
///
/// # Safety
/// `skb` is valid and has the room.
#[no_mangle]
pub unsafe extern "C" fn __nla_reserve_64bit(
    skb: *mut sk_buff,
    attrtype: c_int,
    attrlen: c_int,
    _padattr: c_int,
) -> *mut nlattr {
    // SAFETY: Guaranteed by the caller.
    unsafe { __nla_reserve(skb, attrtype, attrlen) }
}

/// Reserve room for attribute without header.
///
/// Reserves room for attribute payload without a header.
///
/// # Safety
/// `skb` is valid and has the room.
#[no_mangle]
pub unsafe extern "C" fn __nla_reserve_nohdr(skb: *mut sk_buff, attrlen: c_int) -> *mut c_void {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let len = align(attrlen) as c_uint;
        let start = skb_put(skb, len);
        memset(start, 0, len as usize)
    }
}

/// Reserve room for attribute on the skb.
///
/// Returns NULL if the tailroom of the skb is insufficient to store
/// the attribute header and payload.
///
/// # Safety
/// `skb` is valid.
#[no_mangle]
pub unsafe extern "C" fn nla_reserve(
    skb: *mut sk_buff,
    attrtype: c_int,
    attrlen: c_int,
) -> *mut nlattr {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if no_room(skb, total_size(attrlen)) {
            return null_mut();
        }
        __nla_reserve(skb, attrtype, attrlen)
    }
}

/// Reserve room for attribute on the skb and align it.
///
/// Returns NULL if the tailroom of the skb is insufficient to store
/// the attribute header and payload.
///
/// # Safety
/// `skb` is valid.
#[no_mangle]
pub unsafe extern "C" fn nla_reserve_64bit(
    skb: *mut sk_buff,
    attrtype: c_int,
    attrlen: c_int,
    _padattr: c_int,
) -> *mut nlattr {
    // SAFETY: Guaranteed by the caller.
    unsafe { nla_reserve(skb, attrtype, attrlen) }
}

/// Reserve room for attribute without header.
///
/// Returns NULL if the tailroom of the skb is insufficient to store
/// the attribute payload.
///
/// # Safety
/// `skb` is valid.
#[no_mangle]
pub unsafe extern "C" fn nla_reserve_nohdr(skb: *mut sk_buff, attrlen: c_int) -> *mut c_void {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if no_room(skb, align(attrlen)) {
            return null_mut();
        }
        __nla_reserve_nohdr(skb, attrlen)
    }
}

/// Add a netlink attribute to a socket buffer.
///
/// The caller is responsible to ensure that the skb provides enough
/// tailroom for the attribute header and payload.
///
/// # Safety
/// `skb` is valid and has the room, and `data` has `attrlen` bytes.
#[no_mangle]
pub unsafe extern "C" fn __nla_put(
    skb: *mut sk_buff,
    attrtype: c_int,
    attrlen: c_int,
    data: *const c_void,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let nla = __nla_reserve(skb, attrtype, attrlen).cast_const();
        memcpy(nla.data().cast(), data, attrlen as usize);
    }
}

/// Add a netlink attribute to a socket buffer and align it.
///
/// # Safety
/// As for `__nla_put()`.
#[no_mangle]
pub unsafe extern "C" fn __nla_put_64bit(
    skb: *mut sk_buff,
    attrtype: c_int,
    attrlen: c_int,
    data: *const c_void,
    _padattr: c_int,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe { __nla_put(skb, attrtype, attrlen, data) }
}

/// Add a netlink attribute without header.
///
/// # Safety
/// `skb` is valid and has the room, and `data` has `attrlen` bytes.
#[no_mangle]
pub unsafe extern "C" fn __nla_put_nohdr(skb: *mut sk_buff, attrlen: c_int, data: *const c_void) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let start = __nla_reserve_nohdr(skb, attrlen);
        memcpy(start, data, attrlen as usize);
    }
}

/// Add a netlink attribute to a socket buffer.
///
/// Returns -EMSGSIZE if the tailroom of the skb is insufficient to store
/// the attribute header and payload.
///
/// # Safety
/// `skb` is valid and `data` has `attrlen` bytes.
#[no_mangle]
pub unsafe extern "C" fn nla_put(
    skb: *mut sk_buff,
    attrtype: c_int,
    attrlen: c_int,
    data: *const c_void,
) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if no_room(skb, total_size(attrlen)) {
            return -EMSGSIZE;
        }
        __nla_put(skb, attrtype, attrlen, data);
    }
    0
}

/// Add a netlink attribute to a socket buffer and align it.
///
/// Returns -EMSGSIZE if the tailroom of the skb is insufficient to store
/// the attribute header and payload.
///
/// # Safety
/// `skb` is valid and `data` has `attrlen` bytes.
#[no_mangle]
pub unsafe extern "C" fn nla_put_64bit(
    skb: *mut sk_buff,
    attrtype: c_int,
    attrlen: c_int,
    data: *const c_void,
    _padattr: c_int,
) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe { nla_put(skb, attrtype, attrlen, data) }
}

/// Add a netlink attribute without header.
///
/// Returns -EMSGSIZE if the tailroom of the skb is insufficient to store
/// the attribute payload.
///
/// # Safety
/// `skb` is valid and `data` has `attrlen` bytes.
#[no_mangle]
pub unsafe extern "C" fn nla_put_nohdr(
    skb: *mut sk_buff,
    attrlen: c_int,
    data: *const c_void,
) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if no_room(skb, align(attrlen)) {
            return -EMSGSIZE;
        }
        __nla_put_nohdr(skb, attrlen, data);
    }
    0
}

/// Add a netlink attribute without header or padding.
///
/// Returns -EMSGSIZE if the tailroom of the skb is insufficient to store
/// the attribute payload.
///
/// # Safety
/// `skb` is valid and `data` has `attrlen` bytes.
#[no_mangle]
pub unsafe extern "C" fn nla_append(
    skb: *mut sk_buff,
    attrlen: c_int,
    data: *const c_void,
) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if no_room(skb, align(attrlen)) {
            return -EMSGSIZE;
        }
        // skb_put_data()
        memcpy(skb_put(skb, attrlen as c_uint), data, attrlen as usize);
    }
    0
}
