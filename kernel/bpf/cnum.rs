// SPDX-License-Identifier: GPL-2.0-only
/* Copyright (c) 2026 Meta Platforms, Inc. and affiliates. */

// A cnum is an arc on the circle of 32-bit or 64-bit numbers: the members are
// base, base + 1, ..., base + size, modulo the width. The original builds both
// widths from cnum_defs.h, where the diagrams for each case are.

macro_rules! define_cnum {
    ($cnum:ident, $u:ident, $s:ident, $urange_overflow:ident, $normalize:ident,
     $from_urange:ident, $from_srange:ident, $umin:ident, $umax:ident, $smin:ident, $smax:ident, $intersect:ident, $intersect_with:ident, $intersect_with_urange:ident, $intersect_with_srange:ident, $add:ident, $negate:ident, $is_empty:ident, $contains:ident, $is_const:ident, $is_subset:ident) => {
        /// Circular number range.
        #[repr(C)]
        #[derive(Clone, Copy)]
        pub struct $cnum {
            /// First member.
            pub base: $u,
            /// Number of members after the first.
            pub size: $u,
        }

        impl $cnum {
            const EMPTY: Self = Self {
                base: $u::MAX,
                size: $u::MAX,
            };

            /// True if this cnum represents two unsigned ranges.
            fn $urange_overflow(self) -> bool {
                /* Same as cnum.base + cnum.size > UT_MAX but avoids overflow */
                self.size > $u::MAX - self.base
            }

            fn last(self) -> $u {
                self.base.wrapping_add(self.size)
            }

            /// True if this cnum represents two signed ranges.
            fn srange_overflow(self) -> bool {
                $contains(self, $s::MAX as $u) && $contains(self, $s::MIN as $u)
            }

            fn $normalize(mut self) -> Self {
                if self.size == $u::MAX && self.base != 0 && self.base != $s::MAX as $u {
                    self.base = 0;
                }
                self
            }
        }

        /// The range [min, max] of unsigned numbers.
        #[no_mangle]
        pub extern "C" fn $from_urange(min: $u, max: $u) -> $cnum {
            $cnum {
                base: min,
                size: max.wrapping_sub(min),
            }
        }

        /// The range [min, max] of signed numbers.
        #[no_mangle]
        pub extern "C" fn $from_srange(min: $s, max: $s) -> $cnum {
            let size = (max as $u).wrapping_sub(min as $u);
            let base = if size == $u::MAX { 0 } else { min as $u };
            $cnum { base, size }
        }

        /// Smallest unsigned member, or 0 if the range crosses the maximum.
        #[no_mangle]
        pub extern "C" fn $umin(cnum: $cnum) -> $u {
            if cnum.$urange_overflow() {
                0
            } else {
                cnum.base
            }
        }

        /// Largest unsigned member, or the maximum if the range crosses it.
        #[no_mangle]
        pub extern "C" fn $umax(cnum: $cnum) -> $u {
            if cnum.$urange_overflow() {
                $u::MAX
            } else {
                cnum.last()
            }
        }

        /// Smallest signed member, or the minimum if the range crosses it.
        #[no_mangle]
        pub extern "C" fn $smin(cnum: $cnum) -> $s {
            if cnum.srange_overflow() {
                $s::MIN
            } else {
                (cnum.base as $s).min(cnum.last() as $s)
            }
        }

        /// Largest signed member, or the maximum if the range crosses it.
        #[no_mangle]
        pub extern "C" fn $smax(cnum: $cnum) -> $s {
            if cnum.srange_overflow() {
                $s::MAX
            } else {
                (cnum.base as $s).max(cnum.last() as $s)
            }
        }

        /// Possibly empty intersection. If `a` and `b` intersect in two sub-arcs, this
        /// over-approximates and returns either `a` or `b`, whichever is smaller.
        #[no_mangle]
        pub extern "C" fn $intersect(mut a: $cnum, mut b: $cnum) -> $cnum {
            if $is_empty(a) || $is_empty(b) {
                return $cnum::EMPTY;
            }

            if a.base > b.base {
                core::mem::swap(&mut a, &mut b);
            }

            /*
             * Rotate frame of reference such that a.base is 0.
             * 'b1' is 'b' in this frame of reference.
             */
            let dbase = b.base - a.base;
            let b1 = $cnum {
                base: dbase,
                size: b.size,
            };
            if b1.$urange_overflow() {
                if b1.base <= a.size {
                    /*
                     * 'a' and 'b' intersect in two disjoint arcs,
                     * can't represent as single cnum, over-approximate
                     * the result.
                     */
                    if a.size <= b.size {
                        a
                    } else {
                        b
                    }
                } else {
                    /* Only 'b' tail intersects 'a'. */
                    $cnum {
                        base: a.base,
                        size: a.size.min(b1.last()),
                    }
                }
            } else if a.size >= b1.base {
                /* 'a' and 'b' intersect as one cnum. */
                $cnum {
                    base: b.base,
                    size: (a.size - dbase).min(b.size),
                }
            } else {
                $cnum::EMPTY
            }
        }

        /// Replaces `*dst` by its intersection with `src`.
        ///
        /// # Safety
        /// `dst` is valid and not accessed concurrently.
        #[no_mangle]
        pub unsafe extern "C" fn $intersect_with(dst: *mut $cnum, src: $cnum) {
            // SAFETY: the caller owns the valid `dst`.
            unsafe { *dst = $intersect(*dst, src) }
        }

        /// Intersects `*dst` with an unsigned range.
        ///
        /// # Safety
        /// `dst` is valid and not accessed concurrently.
        #[no_mangle]
        pub unsafe extern "C" fn $intersect_with_urange(dst: *mut $cnum, min: $u, max: $u) {
            // SAFETY: the caller owns the valid `dst`.
            unsafe { $intersect_with(dst, $from_urange(min, max)) }
        }

        /// Intersects `*dst` with a signed range.
        ///
        /// # Safety
        /// `dst` is valid and not accessed concurrently.
        #[no_mangle]
        pub unsafe extern "C" fn $intersect_with_srange(dst: *mut $cnum, min: $s, max: $s) {
            // SAFETY: the caller owns the valid `dst`.
            unsafe { $intersect_with(dst, $from_srange(min, max)) }
        }

        /// All sums of a member of `a` and a member of `b`.
        #[no_mangle]
        pub extern "C" fn $add(a: $cnum, b: $cnum) -> $cnum {
            if $is_empty(a) || $is_empty(b) {
                return $cnum::EMPTY;
            }
            if a.size > $u::MAX - b.size {
                $cnum {
                    base: 0,
                    size: $u::MAX,
                }
            } else {
                $cnum {
                    base: a.base.wrapping_add(b.base),
                    size: a.size + b.size,
                }
                .$normalize()
            }
        }

        /// The negated members of `a`.
        #[no_mangle]
        pub extern "C" fn $negate(a: $cnum) -> $cnum {
            if $is_empty(a) {
                return $cnum::EMPTY;
            }
            $cnum {
                base: a.last().wrapping_neg(),
                size: a.size,
            }
            .$normalize()
        }

        /// Reports whether the range has no member.
        #[no_mangle]
        pub extern "C" fn $is_empty(cnum: $cnum) -> bool {
            cnum.base == $cnum::EMPTY.base && cnum.size == $cnum::EMPTY.size
        }

        /// Reports whether `v` is a member.
        #[no_mangle]
        pub extern "C" fn $contains(cnum: $cnum, v: $u) -> bool {
            if $is_empty(cnum) {
                false
            } else if cnum.$urange_overflow() {
                v >= cnum.base || v <= cnum.last()
            } else {
                v >= cnum.base && v <= cnum.last()
            }
        }

        /// Reports whether the range has exactly one member.
        #[no_mangle]
        pub extern "C" fn $is_const(cnum: $cnum) -> bool {
            cnum.size == 0
        }

        /// Reports whether every member of `smaller` is one of `bigger`.
        #[no_mangle]
        pub extern "C" fn $is_subset(bigger: $cnum, mut smaller: $cnum) -> bool {
            if $is_empty(smaller) {
                return true;
            }
            if $is_empty(bigger) {
                return false;
            }
            /* rotate both arcs such that 'bigger' starts at origin, hence does not overflow */
            smaller.base = smaller.base.wrapping_sub(bigger.base);
            if smaller.$urange_overflow() && bigger.size < $u::MAX {
                return false;
            }
            smaller.last() <= bigger.size
        }
    };
}

define_cnum!(
    cnum32,
    u32,
    i32,
    urange_overflow,
    normalize,
    cnum32_from_urange,
    cnum32_from_srange,
    cnum32_umin,
    cnum32_umax,
    cnum32_smin,
    cnum32_smax,
    cnum32_intersect,
    cnum32_intersect_with,
    cnum32_intersect_with_urange,
    cnum32_intersect_with_srange,
    cnum32_add,
    cnum32_negate,
    cnum32_is_empty,
    cnum32_contains,
    cnum32_is_const,
    cnum32_is_subset
);
define_cnum!(
    cnum64,
    u64,
    i64,
    urange_overflow,
    normalize,
    cnum64_from_urange,
    cnum64_from_srange,
    cnum64_umin,
    cnum64_umax,
    cnum64_smin,
    cnum64_smax,
    cnum64_intersect,
    cnum64_intersect_with,
    cnum64_intersect_with_urange,
    cnum64_intersect_with_srange,
    cnum64_add,
    cnum64_negate,
    cnum64_is_empty,
    cnum64_contains,
    cnum64_is_const,
    cnum64_is_subset
);

/// The low halves of the members.
#[no_mangle]
pub extern "C" fn cnum32_from_cnum64(cnum: cnum64) -> cnum32 {
    if cnum64_is_empty(cnum) {
        return cnum32::EMPTY;
    }

    if cnum.size >= u32::MAX.into() {
        cnum32 {
            base: 0,
            size: u32::MAX,
        }
    } else {
        cnum32 {
            base: cnum.base as u32,
            size: cnum.size as u32,
        }
    }
}

/// Tightens `a`, given that the low half of each member is in `b`: the result t
/// has every v of `a` whose low half is in `b`. See cnum.c for the diagrams.
#[no_mangle]
pub extern "C" fn cnum64_cnum32_intersect(a: cnum64, b: cnum32) -> cnum64 {
    /*
     * To simplify reasoning, rotate the circles so that [virtual] a1 starts
     * at u32 boundary, b1 represents b in this new frame of reference.
     */
    let b1 = cnum32 {
        base: b.base.wrapping_sub(a.base as u32),
        size: b.size,
    };
    let mut t = a;

    if cnum64_is_empty(a) || cnum32_is_empty(b) {
        return cnum64::EMPTY;
    }

    let a_low = a.size as u32;
    /* overflow here is fine and necessary */
    let b1_max = b1.last();
    if b1.urange_overflow() {
        /* Only a1 that ends between the two parts of b1 can be adjusted. */
        if a_low > b1_max && a_low < b1.base {
            t.size -= u64::from(a_low - b1_max);
        }
    } else {
        if t.size < b1.base.into() {
            return cnum64::EMPTY;
        }
        t.base = t.base.wrapping_add(b1.base.into());
        t.size -= u64::from(b1.base);
        let d = if a_low < b1.base {
            /* a1 ends before b1: go back to the end of the previous b1. */
            u64::from(a_low) + ((1u64 << 32) - u64::from(b1_max))
        } else if a_low >= b1_max {
            /* a1 ends after b1. */
            u64::from(a_low - b1_max)
        } else {
            0
        };
        if t.size < d {
            return cnum64::EMPTY;
        }
        t.size -= d;
    }
    t
}
