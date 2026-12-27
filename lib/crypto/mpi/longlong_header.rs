// SPDX-License-Identifier: GPL-2.0-or-later
//! Double-limb arithmetic of `longlong.h` for 64-bit limbs.

use super::internal::Limb;

const HALF: u32 = Limb::BITS / 2;
const LOW: Limb = (1 << HALF) - 1;

/// `umul_ppmm`: the high and low limb of a product.
#[inline(always)]
pub(crate) fn umul_ppmm(u: Limb, v: Limb) -> (Limb, Limb) {
    let p = u as u128 * v as u128;
    ((p >> Limb::BITS) as Limb, p as Limb)
}

/// `add_ssaaaa`: two-limb addition; the carry out is lost.
#[inline(always)]
pub(crate) fn add_ssaaaa(ah: Limb, al: Limb, bh: Limb, bl: Limb) -> (Limb, Limb) {
    let (low, carry) = al.overflowing_add(bl);
    (ah.wrapping_add(bh).wrapping_add(carry as Limb), low)
}

/// `sub_ddmmss`: two-limb subtraction; the borrow out is lost.
#[inline(always)]
pub(crate) fn sub_ddmmss(ah: Limb, al: Limb, bh: Limb, bl: Limb) -> (Limb, Limb) {
    let (low, borrow) = al.overflowing_sub(bl);
    (ah.wrapping_sub(bh).wrapping_sub(borrow as Limb), low)
}

/// One half-limb step of [`udiv_qrnnd`].
#[inline(always)]
fn div_half(n: Limb, next: Limb, d: Limb) -> (Limb, Limb) {
    let d1 = d >> HALF;
    let mut q = n / d1;
    let m = q.wrapping_mul(d & LOW);
    let mut r = (n % d1).wrapping_mul(1 << HALF) | next;

    if r < m {
        q = q.wrapping_sub(1);
        r = r.wrapping_add(d);
        // No carry when adding to r.
        if r >= d && r < m {
            q = q.wrapping_sub(1);
            r = r.wrapping_add(d);
        }
    }
    (q, r.wrapping_sub(m))
}

/// `__udiv_qrnnd_c`: divide the two limbs `n1:n0` by `d` and return the
/// quotient and the remainder. The top bit of `d` is set and `n1 < d`.
#[inline]
pub(crate) fn udiv_qrnnd(n1: Limb, n0: Limb, d: Limb) -> (Limb, Limb) {
    let (q1, r1) = div_half(n1, n0 >> HALF, d);
    let (q0, r0) = div_half(r1, n0 & LOW, d);
    (q1.wrapping_mul(1 << HALF) | q0, r0)
}
