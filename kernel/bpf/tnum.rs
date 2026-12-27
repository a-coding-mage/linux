// SPDX-License-Identifier: GPL-2.0-only
/* tnum: tracked (or tristate) numbers
 *
 * A tnum tracks knowledge about the bits of a value.  Each bit can be either
 * known (0 or 1), or unknown (x).  Arithmetic operations on tnums will
 * propagate the unknown bits such that the tnum result represents all the
 * possible results for possible values of the operands.
 */

// Arithmetic is modulo 2^64, as for the C unsigned types. A shift count is
// taken modulo the width, which is what the compiled C does.

use core::ffi::{c_char, c_int};

/// `struct tnum`: `mask` has the unknown bits, `value` the known ones.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct tnum {
    /// Known bits; 0 where the bit is unknown.
    pub value: u64,
    /// 1 where the bit is unknown.
    pub mask: u64,
}

const fn new(value: u64, mask: u64) -> tnum {
    tnum { value, mask }
}

fn fls64(x: u64) -> u32 {
    u64::BITS - x.leading_zeros()
}

/// A completely unknown value.
#[no_mangle]
pub static tnum_unknown: tnum = new(0, u64::MAX);

/// Represent a known constant as a tnum.
#[no_mangle]
pub extern "C" fn tnum_const(value: u64) -> tnum {
    new(value, 0)
}

/// Represent all numbers in the range [min, max].
#[no_mangle]
pub extern "C" fn tnum_range(min: u64, max: u64) -> tnum {
    let bits = fls64(min ^ max);

    /* special case, needed because 1ULL << 64 is undefined */
    if bits > 63 {
        return tnum_unknown;
    }
    /* e.g. if chi = 4, bits = 3, delta = (1<<3) - 1 = 7.
     * if chi = 0, bits = 0, delta = (1<<0) - 1 = 0, so we return
     *  constant min (since min == max).
     */
    let delta = (1u64 << bits) - 1;
    new(min & !delta, delta)
}

/// Shift a tnum left by a fixed count.
#[no_mangle]
pub extern "C" fn tnum_lshift(a: tnum, shift: u8) -> tnum {
    new(
        a.value.wrapping_shl(shift.into()),
        a.mask.wrapping_shl(shift.into()),
    )
}

/// Shift a tnum right by a fixed count.
#[no_mangle]
pub extern "C" fn tnum_rshift(a: tnum, shift: u8) -> tnum {
    new(
        a.value.wrapping_shr(shift.into()),
        a.mask.wrapping_shr(shift.into()),
    )
}

/// Shift a tnum arithmetically right by a fixed minimum count.
#[no_mangle]
pub extern "C" fn tnum_arshift(a: tnum, min_shift: u8, insn_bitness: u8) -> tnum {
    /* if a.value is negative, arithmetic shifting by minimum shift
     * will have larger negative offset compared to more shifting.
     * If a.value is nonnegative, arithmetic shifting by minimum shift
     * will have larger positive offset compare to more shifting.
     */
    let n = u32::from(min_shift);
    if insn_bitness == 32 {
        let shift = |x: u64| u64::from((x as i32).wrapping_shr(n) as u32);
        new(shift(a.value), shift(a.mask))
    } else {
        let shift = |x: u64| (x as i64).wrapping_shr(n) as u64;
        new(shift(a.value), shift(a.mask))
    }
}

/// a + b
#[no_mangle]
pub extern "C" fn tnum_add(a: tnum, b: tnum) -> tnum {
    let sm = a.mask.wrapping_add(b.mask);
    let sv = a.value.wrapping_add(b.value);
    let sigma = sm.wrapping_add(sv);
    let chi = sigma ^ sv;
    let mu = chi | a.mask | b.mask;
    new(sv & !mu, mu)
}

/// a - b
#[no_mangle]
pub extern "C" fn tnum_sub(a: tnum, b: tnum) -> tnum {
    let dv = a.value.wrapping_sub(b.value);
    let alpha = dv.wrapping_add(a.mask);
    let beta = dv.wrapping_sub(b.mask);
    let chi = alpha ^ beta;
    let mu = chi | a.mask | b.mask;
    new(dv & !mu, mu)
}

/// -a
#[no_mangle]
pub extern "C" fn tnum_neg(a: tnum) -> tnum {
    tnum_sub(new(0, 0), a)
}

/// a & b
#[no_mangle]
pub extern "C" fn tnum_and(a: tnum, b: tnum) -> tnum {
    let alpha = a.value | a.mask;
    let beta = b.value | b.mask;
    let v = a.value & b.value;
    new(v, alpha & beta & !v)
}

/// a | b
#[no_mangle]
pub extern "C" fn tnum_or(a: tnum, b: tnum) -> tnum {
    let v = a.value | b.value;
    let mu = a.mask | b.mask;
    new(v, mu & !v)
}

/// a ^ b
#[no_mangle]
pub extern "C" fn tnum_xor(a: tnum, b: tnum) -> tnum {
    let v = a.value ^ b.value;
    let mu = a.mask | b.mask;
    new(v & !mu, mu)
}

/// a * b
///
/// Long multiplication over the bits of `a`, least significant first. A known
/// 1 adds `b` to the accumulator. For an unknown bit the result is the union
/// of the accumulators with and without `b`, so it covers both cases. See
/// kernel/bpf/tnum.c for the proof and a worked example.
#[no_mangle]
pub extern "C" fn tnum_mul(mut a: tnum, mut b: tnum) -> tnum {
    let mut acc = new(0, 0);

    while a.value != 0 || a.mask != 0 {
        /* LSB of tnum a is a certain 1 */
        if a.value & 1 != 0 {
            acc = tnum_add(acc, b);
        /* LSB of tnum a is uncertain */
        } else if a.mask & 1 != 0 {
            acc = tnum_union(acc, tnum_add(acc, b));
        }
        /* Note: no case for LSB is certain 0 */
        a = tnum_rshift(a, 1);
        b = tnum_lshift(b, 1);
    }
    acc
}

/// Reports whether some value is represented by both `a` and `b`.
#[no_mangle]
pub extern "C" fn tnum_overlap(a: tnum, b: tnum) -> bool {
    let mu = !a.mask & !b.mask;
    (a.value & mu) == (b.value & mu)
}

/// The numbers that both `a` and `b` represent.
///
/// Note that if a and b disagree - i.e. one has a 'known 1' where the other has
/// a 'known 0' - this will return a 'known 1' for that bit.
#[no_mangle]
pub extern "C" fn tnum_intersect(a: tnum, b: tnum) -> tnum {
    let v = a.value | b.value;
    let mu = a.mask & b.mask;
    new(v & !mu, mu)
}

/// Returns a tnum with the uncertainty from both a and b, and in addition, new
/// uncertainty at any position that they disagree. This represents a superset
/// of the union of the concrete sets of both a and b. Despite the overapproximation,
/// it is optimal.
#[no_mangle]
pub extern "C" fn tnum_union(a: tnum, b: tnum) -> tnum {
    let v = a.value & b.value;
    let mu = (a.value ^ b.value) | a.mask | b.mask;
    new(v & !mu, mu)
}

/// Truncates `a` to `size` bytes.
#[no_mangle]
pub extern "C" fn tnum_cast(a: tnum, size: u8) -> tnum {
    let keep = 1u64.wrapping_shl(u32::from(size) * 8).wrapping_sub(1);
    new(a.value & keep, a.mask & keep)
}

/// Reports whether `a` is known to be a multiple of `size`, a power of two.
#[no_mangle]
pub extern "C" fn tnum_is_aligned(a: tnum, size: u64) -> bool {
    size == 0 || (a.value | a.mask) & (size - 1) == 0
}

/// Reports whether `b` represents a subset of `a`.
#[no_mangle]
pub extern "C" fn tnum_in(a: tnum, b: tnum) -> bool {
    b.mask & !a.mask == 0 && a.value == b.value & !a.mask
}

/// Formats a tnum in tristate binary.
///
/// # Safety
/// `str` is writable for `size` bytes, and `size` is not 0.
#[no_mangle]
pub unsafe extern "C" fn tnum_sbin(str: *mut c_char, size: usize, mut a: tnum) -> c_int {
    let mut n = 64usize;
    while n != 0 {
        if n < size {
            let digit = if a.mask & 1 != 0 {
                b'x'
            } else if a.value & 1 != 0 {
                b'1'
            } else {
                b'0'
            };
            // SAFETY: n - 1 < size.
            unsafe { *str.add(n - 1) = digit as c_char };
        }
        a.mask >>= 1;
        a.value >>= 1;
        n -= 1;
    }
    // SAFETY: the index is below size.
    unsafe { *str.add(size.wrapping_sub(1).min(64)) = 0 };
    64
}

/// The 32-bit subregister.
#[no_mangle]
pub extern "C" fn tnum_subreg(a: tnum) -> tnum {
    tnum_cast(a, 4)
}

/// `a` with a zero 32-bit subregister.
#[no_mangle]
pub extern "C" fn tnum_clear_subreg(a: tnum) -> tnum {
    tnum_lshift(tnum_rshift(a, 32), 32)
}

/// `reg` with its 32-bit subregister replaced by that of `subreg`.
#[no_mangle]
pub extern "C" fn tnum_with_subreg(reg: tnum, subreg: tnum) -> tnum {
    tnum_or(tnum_clear_subreg(reg), tnum_subreg(subreg))
}

/// `a` with its 32-bit subregister replaced by a constant.
#[no_mangle]
pub extern "C" fn tnum_const_subreg(a: tnum, value: u32) -> tnum {
    tnum_with_subreg(a, tnum_const(value.into()))
}

/// Swaps the bytes of the low 16 bits; the rest becomes 0.
#[no_mangle]
pub extern "C" fn tnum_bswap16(a: tnum) -> tnum {
    new(
        (a.value as u16).swap_bytes().into(),
        (a.mask as u16).swap_bytes().into(),
    )
}

/// Swaps the bytes of the low 32 bits; the rest becomes 0.
#[no_mangle]
pub extern "C" fn tnum_bswap32(a: tnum) -> tnum {
    new(
        (a.value as u32).swap_bytes().into(),
        (a.mask as u32).swap_bytes().into(),
    )
}

/// Swaps the bytes of all 64 bits.
#[no_mangle]
pub extern "C" fn tnum_bswap64(a: tnum) -> tnum {
    new(a.value.swap_bytes(), a.mask.swap_bytes())
}

/// Given tnum t, and a number z such that tmin <= z < tmax, where tmin is the
/// smallest member of the t (= t.value) and tmax is the largest member of t
/// (= t.value | t.mask), returns the smallest member of t larger than z.
#[no_mangle]
pub extern "C" fn tnum_step(t: tnum, z: u64) -> u64 {
    let tmax = t.value | t.mask;

    /* if z >= largest member of t, return largest member of t */
    if z >= tmax {
        return tmax;
    }

    /* if z < smallest member of t, return smallest member of t */
    if z < t.value {
        return t.value;
    }

    /*
     * Let r be the result tnum member, z = t.value + d.
     * Every tnum member is t.value | s for some submask s of t.mask,
     * and since t.value & t.mask == 0, t.value | s == t.value + s.
     * So r > z becomes s > d where d = z - t.value.
     *
     * Find the smallest submask s of t.mask greater than d by
     * "incrementing d within the mask": fill every non-mask
     * position with 1 (`filled`) so +1 ripples through the gaps,
     * then keep only mask bits. `carry_mask` additionally fills
     * positions below the highest non-mask 1 in d, preventing
     * it from trapping the carry.
     */
    let d = z - t.value;
    let carry_mask = 1u64.wrapping_shl(fls64(d & !t.mask)).wrapping_sub(1);
    let filled = d | carry_mask | !t.mask;
    let inc = filled.wrapping_add(1) & t.mask;
    t.value | inc
}
