// SPDX-License-Identifier: GPL-2.0
/*
 * NTP state machine interfaces and logic.
 *
 * This code was mainly moved from kernel/timer.c and kernel/time.c
 * Please see those files for relevant copyright info and historical
 * changelogs.
 */
use core::cell::UnsafeCell;
use core::ffi::{c_int, c_long};

use crate::layout::{__kernel_timex, audit_ntp_data, timespec64, CONFIG_HZ};

const NSEC_PER_USEC: i64 = 1000;
const NSEC_PER_SEC: i64 = 1_000_000_000;
const USEC_PER_SEC: i64 = 1_000_000;
const SECS_PER_DAY: i64 = 86400;
const TIME64_MAX: i64 = i64::MAX;
const KTIME_MAX: i64 = i64::MAX;
const USER_HZ: u64 = 100;

const TIMEKEEPER_CORE: u32 = 0;
/// The core timekeeper and those of the auxiliary clocks.
const TIMEKEEPERS_MAX: usize = if cfg!(CONFIG_POSIX_AUX_CLOCKS) { 9 } else { 1 };

const NTP_INTERVAL_FREQ: i64 = CONFIG_HZ as i64;
const NTP_SCALE_SHIFT: u32 = 32;
const SHIFT_PLL: u32 = 2;
const SHIFT_FLL: u32 = 2;
const SHIFT_USEC: u32 = 16;
/// maximum time constant (shift)
const MAXTC: i64 = 10;
const PPM_SCALE: i64 = NSEC_PER_USEC << (NTP_SCALE_SHIFT - SHIFT_USEC);
const PPM_SCALE_INV_SHIFT: u32 = 19;
const PPM_SCALE_INV: i64 = (1 << (PPM_SCALE_INV_SHIFT + NTP_SCALE_SHIFT)) / PPM_SCALE + 1;
/// max phase error (ns)
const MAXPHASE: i64 = 500_000_000;
/// max frequency error (ns/s)
const MAXFREQ: i64 = 500_000;
const MAXFREQ_SCALED: i64 = MAXFREQ << NTP_SCALE_SHIFT;
/// min interval between updates (s)
const MINSEC: i64 = 256;
/// max interval between updates (s)
const MAXSEC: i64 = 2048;
/// beyond max. dispersion
const NTP_PHASE_LIMIT: i64 = (MAXPHASE / NSEC_PER_USEC) << 5;
/// usecs
const MAX_TICKADJ: i64 = 500;
/// One microsecond of phase, in plain shifted-ns (ns << NTP_SCALE_SHIFT)
const ONE_US_NS: i64 = NSEC_PER_USEC << NTP_SCALE_SHIFT;
/// Per-tick MAX_TICKADJ slew, in plain shifted-ns
const MAX_TICKADJ_SCALED: i64 =
    ((MAX_TICKADJ * NSEC_PER_USEC) << NTP_SCALE_SHIFT) / NTP_INTERVAL_FREQ;
const MAX_TAI_OFFSET: i64 = 100_000;

const TIME_OK: c_int = 0;
const TIME_INS: c_int = 1;
const TIME_DEL: c_int = 2;
const TIME_OOP: c_int = 3;
const TIME_WAIT: c_int = 4;
const TIME_ERROR: c_int = 5;

const STA_PLL: c_int = 0x0001;
const STA_FLL: c_int = 0x0008;
const STA_INS: c_int = 0x0010;
const STA_DEL: c_int = 0x0020;
const STA_UNSYNC: c_int = 0x0040;
const STA_FREQHOLD: c_int = 0x0080;
const STA_CLOCKERR: c_int = 0x1000;
const STA_NANO: c_int = 0x2000;
const STA_MODE: c_int = 0x4000;
/// The bits that only the kernel sets.
const STA_RONLY: c_int = 0xff00;

const ADJ_OFFSET: u32 = 0x0001;
const ADJ_FREQUENCY: u32 = 0x0002;
const ADJ_MAXERROR: u32 = 0x0004;
const ADJ_ESTERROR: u32 = 0x0008;
const ADJ_STATUS: u32 = 0x0010;
const ADJ_TIMECONST: u32 = 0x0020;
const ADJ_TAI: u32 = 0x0080;
const ADJ_MICRO: u32 = 0x1000;
const ADJ_NANO: u32 = 0x2000;
const ADJ_TICK: u32 = 0x4000;
const ADJ_ADJTIME: u32 = 0x8000;
const ADJ_OFFSET_READONLY: u32 = 0x2000;

const AUDIT_NTP_OFFSET: u32 = 0;
const AUDIT_NTP_FREQ: u32 = 1;
const AUDIT_NTP_STATUS: u32 = 2;
const AUDIT_NTP_TAI: u32 = 3;
const AUDIT_NTP_TICK: u32 = 4;
const AUDIT_NTP_ADJUST: u32 = 5;

#[allow(improper_ctypes)]
extern "C" {
    fn ktime_get_ntp_seconds(id: u32) -> c_long;

    // In ntp_helpers.c.
    fn lupos_ntp_init_sync();
    fn lupos_ntp_print_leap(inserting: bool);
    fn lupos_ntp_audit(ad: *mut audit_ntp_data, kind: u32, value: i64, new: bool);
}

/// All NTP related state of a timekeeper. Protected by the timekeeping locks.
struct NtpData {
    /// USER_HZ period in microseconds
    tick_usec: usize,
    /// Tick length in ns << NTP_SCALE_SHIFT
    tick_length: u64,
    /// State of the clock synchronization
    time_state: c_int,
    /// Clock status bits
    time_status: c_int,
    /// Time adjustment in nanoseconds
    time_offset: i64,
    /// Per-tick phase slew rate for the coming second, in `time_offset` units
    /// (shifted-ns / HZ). Set by second_overflow().
    skew_delta: i64,
    /// PLL time constant
    time_constant: i64,
    /// Maximum error in microseconds holding the NTP sync distance
    /// (NTP dispersion + delay / 2)
    time_maxerror: i64,
    /// Estimated error in microseconds holding NTP dispersion
    time_esterror: i64,
    /// Frequency offset scaled nsecs/secs
    time_freq: i64,
    /// Time at last adjustment in seconds
    time_reftime: i64,
    /// Adjustment value
    time_adjust: i64,
    /// Sub-microsecond remainder of `time_adjust` being delivered, in
    /// ns << NTP_SCALE_SHIFT (not divided by HZ).
    time_adjust_frac: i64,
    /// Constant boot-param configurable NTP tick adjustment (upscaled)
    ntp_tick_adj: i64,
    /// Fixed per-second adjustment compensating for the difference between the
    /// nominal NTP interval and the real time taken by the clocksource's integer
    /// cycle_interval (upscaled). Set by the timekeeping core via ntp_clear().
    cs_tick_adj: i64,
    /// Second value of the next pending leapsecond, or TIME64_MAX if no leap
    ntp_next_leap_sec: i64,
    #[cfg(CONFIG_NTP_PPS)]
    pps: pps::Pps,
}

struct Timekeepers(UnsafeCell<[NtpData; TIMEKEEPERS_MAX]>);

// SAFETY: Protected by the timekeeping locks.
unsafe impl Sync for Timekeepers {}

static TK_NTP_DATA: Timekeepers = Timekeepers(UnsafeCell::new(
    [const {
        NtpData {
            tick_usec: ((USEC_PER_SEC as u64 + USER_HZ / 2) / USER_HZ) as usize,
            tick_length: 0,
            time_state: TIME_OK,
            time_status: STA_UNSYNC,
            time_offset: 0,
            skew_delta: 0,
            time_constant: 2,
            time_maxerror: NTP_PHASE_LIMIT,
            time_esterror: NTP_PHASE_LIMIT,
            time_freq: 0,
            time_reftime: 0,
            time_adjust: 0,
            time_adjust_frac: 0,
            ntp_tick_adj: 0,
            cs_tick_adj: 0,
            ntp_next_leap_sec: TIME64_MAX,
            #[cfg(CONFIG_NTP_PPS)]
            pps: pps::Pps::NEW,
        }
    }; TIMEKEEPERS_MAX],
));

/// The data of a timekeeper.
///
/// # Safety
/// `tkid` is a timekeeper, and its lock is held while the result is used.
unsafe fn ntp_data<'a>(tkid: u32) -> &'a mut NtpData {
    // SAFETY: Guaranteed by the caller.
    unsafe { &mut *TK_NTP_DATA.0.get().cast::<NtpData>().add(tkid as usize) }
}

/// `shift_right()`: rounds towards zero.
fn shift_right(x: i64, s: u32) -> i64 {
    if x < 0 {
        (x.wrapping_neg() >> s).wrapping_neg()
    } else {
        x >> s
    }
}

/// Sign of `x` as +1 or -1 (zero counts as positive; callers pass nonzero).
fn signof(x: i64) -> i64 {
    if x < 0 {
        -1
    } else {
        1
    }
}

/// `ktime_set()` without nanoseconds.
fn ktime_set(secs: i64) -> i64 {
    if secs >= KTIME_MAX / NSEC_PER_SEC {
        return KTIME_MAX;
    }
    secs.wrapping_mul(NSEC_PER_SEC)
}

#[cfg(not(CONFIG_NTP_PPS))]
impl NtpData {
    fn offset_chunk(&self) -> i64 {
        shift_right(self.time_offset, SHIFT_PLL + self.time_constant as u32)
    }

    fn pps_reset_freq_interval(&mut self) {}
    fn pps_clear(&mut self) {}
    fn pps_dec_valid(&mut self) {}
    fn pps_set_freq(&mut self) {}

    fn is_error_status(&self) -> bool {
        self.time_status & (STA_UNSYNC | STA_CLOCKERR) != 0
    }

    fn pps_fill_timex(&self, txc: &mut __kernel_timex) {
        // PPS is not implemented, so these are zero
        txc.ppsfreq = 0;
        txc.jitter = 0;
        txc.shift = 0;
        txc.stabil = 0;
        txc.jitcnt = 0;
        txc.calcnt = 0;
        txc.errcnt = 0;
        txc.stbcnt = 0;
    }
}

impl NtpData {
    /// Update tick_length based on tick_usec, ntp_tick_adj and time_freq:
    fn update_frequency(&mut self) {
        let second_length = (self.tick_usec as u64)
            .wrapping_mul(NSEC_PER_USEC as u64 * USER_HZ)
            .wrapping_shl(NTP_SCALE_SHIFT)
            .wrapping_add(self.ntp_tick_adj as u64)
            .wrapping_add(self.cs_tick_adj as u64)
            .wrapping_add(self.time_freq as u64);

        // Don't wait for the next second_overflow, apply the change to the
        // tick length immediately:
        self.tick_length = second_length / NTP_INTERVAL_FREQ as u64;
    }

    fn update_offset_fll(&mut self, offset: i64, secs: i64) -> i64 {
        self.time_status &= !STA_MODE;

        if secs < MINSEC {
            return 0;
        }

        if self.time_status & STA_FLL == 0 && secs <= MAXSEC {
            return 0;
        }

        self.time_status |= STA_MODE;

        (offset << (NTP_SCALE_SHIFT - SHIFT_FLL)) / secs
    }

    fn update_offset(&mut self, tkid: u32, mut offset: i64) {
        if self.time_status & STA_PLL == 0 {
            return;
        }

        if self.time_status & STA_NANO == 0 {
            // Make sure the multiplication below won't overflow
            offset = offset.clamp(-USEC_PER_SEC, USEC_PER_SEC) * NSEC_PER_USEC;
        }

        // Scale the phase adjustment and clamp to the operating range.
        offset = offset.clamp(-MAXPHASE, MAXPHASE);

        // Select how the frequency is to be controlled
        // and in which mode (PLL or FLL).
        // SAFETY: `tkid` is the timekeeper of `self`.
        let real_secs = unsafe { ktime_get_ntp_seconds(tkid) } as i64;
        let mut secs = real_secs.wrapping_sub(self.time_reftime);
        if self.time_status & STA_FREQHOLD != 0 {
            secs = 0;
        }

        self.time_reftime = real_secs;

        let mut freq_adj = self.update_offset_fll(offset, secs);

        // Clamp update interval to reduce PLL gain with low
        // sampling rate (e.g. intermittent network connection)
        // to avoid instability.
        let constant = self.time_constant as u32;
        secs = secs.min(1 << (SHIFT_PLL + 1 + constant));

        freq_adj = freq_adj.wrapping_add(
            offset.wrapping_mul(secs) << (NTP_SCALE_SHIFT - 2 * (SHIFT_PLL + 2 + constant)),
        );

        freq_adj = freq_adj.wrapping_add(self.time_freq).min(MAXFREQ_SCALED);

        self.time_freq = freq_adj.max(-MAXFREQ_SCALED);

        self.time_offset = (offset << NTP_SCALE_SHIFT) / NTP_INTERVAL_FREQ;
    }

    fn clear(&mut self) {
        // Stop active adjtime()
        self.time_adjust = 0;
        self.time_adjust_frac = 0;
        self.time_status |= STA_UNSYNC;
        self.time_maxerror = NTP_PHASE_LIMIT;
        self.time_esterror = NTP_PHASE_LIMIT;

        self.update_frequency();

        self.time_offset = 0;
        self.skew_delta = 0;

        self.ntp_next_leap_sec = TIME64_MAX;
        // Clear PPS state variables
        self.pps_clear();
    }

    fn drain_time_offset(&mut self, amount: i64) -> i64 {
        // Only drain if amount and time_offset have the same sign
        if amount == 0 || signof(amount) != signof(self.time_offset) {
            return amount;
        }

        // Clamp: don't overshoot zero
        if amount.wrapping_abs() > self.time_offset.wrapping_abs() {
            let undrained = amount.wrapping_sub(self.time_offset);

            self.time_offset = 0;
            return undrained;
        }

        self.time_offset = self.time_offset.wrapping_sub(amount);
        0
    }

    /// Drain the legacy adjtime() correction (time_adjust) as it is delivered.
    ///
    /// `amount` is the total intentional per-tick skew for this accumulation
    /// (skew_delta << shift), in time_offset units (shifted_ns / HZ); it covers
    /// both the exponential time_offset slew and the linear adjtime slew. This
    /// function claims only the adjtime share — capped at the MAX_TICKADJ rate —
    /// and returns the remainder for `drain_time_offset()`.
    ///
    /// time_adjust is in whole µs. The sub-µs remainder being delivered lives in
    /// time_adjust_frac (plain shifted-ns, i.e. ns << NTP_SCALE_SHIFT -- unlike
    /// time_offset these are NOT pre-divided by HZ); we top it up by borrowing
    /// whole microseconds from time_adjust as the drain consumes it.
    fn drain_time_adjust(&mut self, amount: i64, shift: u32) -> i64 {
        // Sign reference: time_adjust if any whole us remain, else the drawer
        let reference = if self.time_adjust != 0 {
            self.time_adjust
        } else {
            self.time_adjust_frac
        };

        if amount == 0 || reference == 0 || signof(amount) != signof(reference) {
            return amount;
        }

        // Phase to deliver this accumulation, in plain shifted-ns. The drain
        // `amount` is in ÷HZ units, so multiply by HZ first, then clamp to the
        // MAX_TICKADJ rate (MAX_TICKADJ_SCALED is the per-tick slew in
        // shifted-ns). Multiply-then-clamp avoids an s64 divide for the cap.
        let mut deliver = amount
            .wrapping_abs()
            .wrapping_mul(NTP_INTERVAL_FREQ)
            .min(MAX_TICKADJ_SCALED.wrapping_shl(shift));

        // Top up the sub-µs drawer from whole-µs time_adjust as needed
        let deficit = deliver.wrapping_sub(self.time_adjust_frac.wrapping_abs());
        if deficit > 0 && self.time_adjust != 0 {
            let mut borrow = (deficit.wrapping_add(ONE_US_NS - 1) as u64 / ONE_US_NS as u64) as i64;

            if self.time_adjust > 0 {
                borrow = borrow.min(self.time_adjust);
                self.time_adjust -= borrow;
                self.time_adjust_frac = self
                    .time_adjust_frac
                    .wrapping_add(borrow.wrapping_mul(ONE_US_NS));
            } else {
                // Clamp without negating time_adjust (it can be LONG_MIN)
                if self.time_adjust > -borrow {
                    borrow = -self.time_adjust;
                }
                self.time_adjust += borrow;
                self.time_adjust_frac = self
                    .time_adjust_frac
                    .wrapping_sub(borrow.wrapping_mul(ONE_US_NS));
            }
        }

        // Never deliver more than the drawer holds
        deliver = deliver.min(self.time_adjust_frac.wrapping_abs());
        if self.time_adjust_frac > 0 {
            self.time_adjust_frac = self.time_adjust_frac.wrapping_sub(deliver);
        } else {
            self.time_adjust_frac = self.time_adjust_frac.wrapping_add(deliver);
        }

        // Return the unclaimed remainder in ÷HZ drain units for time_offset
        let claimed = deliver / NTP_INTERVAL_FREQ;
        amount.wrapping_sub(signof(amount) * claimed)
    }

    /// time_offset (drained exponentially) and time_adjust (drained linearly at the
    /// MAX_TICKADJ rate) can be asked to slew the clock in opposite directions.
    /// second_overflow() only folds their *net* into skew_delta, so the cancelling
    /// part would never be drained from either tracker via the per-tick code -- and
    /// if they cancel exactly, skew_delta is zero and neither converges at all.
    ///
    /// Settle that cancelling phase directly between the two here. No clock motion
    /// results (the opposing slews annihilate), but both move toward zero so neither
    /// stalls. `amount` is the phase to take off time_offset, in its (÷HZ) units and
    /// with its sign; the same real magnitude comes off time_adjust in the opposite
    /// direction. Clamped so neither tracker is driven past zero.
    fn transfer_offset_adjust(&mut self, mut amount: i64) {
        // Don't drain time_offset past zero. `amount` shares its sign and is
        // normally bounded below it by `offset_chunk()`, but the ±1 skew_delta
        // floor for a tiny time_offset can exceed it, so clamp.
        if amount.wrapping_abs() > self.time_offset.wrapping_abs() {
            amount = self.time_offset;
        }
        if amount == 0 {
            return;
        }

        // Remove the matching phase from time_adjust, in plain shifted-ns. No
        // clamp against time_adjust's zero is needed: `amount` is bounded by the
        // adjtime chunk, which second_overflow() never lets exceed time_adjust's
        // own pending phase, so this cannot overshoot.
        let frac_delta = amount.wrapping_mul(NTP_INTERVAL_FREQ);

        self.time_offset = self.time_offset.wrapping_sub(amount);

        // Add the matching phase to time_adjust, carrying whole µs (O(1)).
        self.time_adjust_frac = self.time_adjust_frac.wrapping_add(frac_delta);
        if self.time_adjust_frac >= ONE_US_NS || self.time_adjust_frac <= -ONE_US_NS {
            self.time_adjust = self
                .time_adjust
                .wrapping_add(self.time_adjust_frac / ONE_US_NS);
            self.time_adjust_frac %= ONE_US_NS;
        }

        // Keep time_adjust and its sub-µs remainder the same sign. The
        // truncating carry above can leave them opposed (e.g. +4 µs paired
        // with -250 ns), and `drain_time_adjust()` treats abs(time_adjust_frac)
        // as same-direction drawer capacity -- an opposing remainder there makes
        // it over-deliver phase that was never removed from the pile. Borrow or
        // repay a single whole µs to realign; the total phase is unchanged.
        if self.time_adjust > 0 && self.time_adjust_frac < 0 {
            self.time_adjust -= 1;
            self.time_adjust_frac += ONE_US_NS;
        } else if self.time_adjust < 0 && self.time_adjust_frac > 0 {
            self.time_adjust += 1;
            self.time_adjust_frac -= ONE_US_NS;
        }
    }

    /// The next leap second starts at the end of the day of `secs`; `rem` is how far
    /// the day is.
    fn set_next_leap(&mut self, secs: i64, rem: i64) {
        self.ntp_next_leap_sec = secs.wrapping_add(SECS_PER_DAY - rem);
    }

    /// Leap second processing. If in leap-insert state at the end of the
    /// day, the system clock is set back one second; if in leap-delete
    /// state, the system clock is set ahead one second. Returns the change.
    fn leap(&mut self, secs: i64) -> c_int {
        match self.time_state {
            TIME_OK => {
                if self.time_status & STA_INS != 0 {
                    self.time_state = TIME_INS;
                    self.set_next_leap(secs, secs % SECS_PER_DAY);
                } else if self.time_status & STA_DEL != 0 {
                    self.time_state = TIME_DEL;
                    self.set_next_leap(secs, secs.wrapping_add(1) % SECS_PER_DAY);
                }
            }
            TIME_INS => {
                if self.time_status & STA_INS == 0 {
                    self.ntp_next_leap_sec = TIME64_MAX;
                    self.time_state = TIME_OK;
                } else if secs == self.ntp_next_leap_sec {
                    self.time_state = TIME_OOP;
                    // SAFETY: The leaf has no requirements.
                    unsafe { lupos_ntp_print_leap(true) };
                    return -1;
                }
            }
            TIME_DEL => {
                if self.time_status & STA_DEL == 0 {
                    self.ntp_next_leap_sec = TIME64_MAX;
                    self.time_state = TIME_OK;
                } else if secs == self.ntp_next_leap_sec {
                    self.ntp_next_leap_sec = TIME64_MAX;
                    self.time_state = TIME_WAIT;
                    // SAFETY: The leaf has no requirements.
                    unsafe { lupos_ntp_print_leap(false) };
                    return 1;
                }
            }
            TIME_OOP => {
                self.ntp_next_leap_sec = TIME64_MAX;
                self.time_state = TIME_WAIT;
            }
            TIME_WAIT => {
                if self.time_status & (STA_INS | STA_DEL) == 0 {
                    self.time_state = TIME_OK;
                }
            }
            _ => {}
        }
        0
    }

    /// The part of adjtime() for the next second, in time_offset units.
    fn adjust_chunk(&self) -> i64 {
        if self.time_adjust == 0 && self.time_adjust_frac == 0 {
            return 0;
        }

        let adj = if self.time_adjust >= MAX_TICKADJ {
            MAX_TICKADJ * ONE_US_NS
        } else if self.time_adjust <= -MAX_TICKADJ {
            -MAX_TICKADJ * ONE_US_NS
        } else {
            (self.time_adjust * ONE_US_NS).wrapping_add(self.time_adjust_frac)
        };

        match adj / NTP_INTERVAL_FREQ {
            0 => signof(self.time_adjust_frac),
            chunk => chunk,
        }
    }

    /// Set the per-tick skew rate for the next second. This is in
    /// the same units as time_offset: (ns << NTP_SCALE_SHIFT) / HZ.
    /// If the result is so low that the skew imparted would round
    /// to zero, pass the bare minimum ±1 to ensure that it *does*
    /// actually drain completely to zero. It won't overshoot because
    /// logarithmic_accumulation() only drains what it can from
    /// time_offset or time_adjust, and the rest ends up in ntp_error
    /// which drives the selection of 'mult' immediately each tick.
    fn update_skew(&mut self) {
        if self.time_offset == 0 && self.time_adjust == 0 && self.time_adjust_frac == 0 {
            self.skew_delta = 0;
            return;
        }

        // Once the exponential chunk rounds to zero, deliver the last
        // remaining offset this second so it converges to zero instead
        // of stalling just above it.
        let off_chunk = match self.offset_chunk() {
            0 => self.time_offset,
            chunk => chunk,
        };
        let adj_chunk = self.adjust_chunk();

        // If the two slews oppose, only their net would drive the
        // per-tick drain, so the cancelling part would never drain from
        // either tracker and an exact cancellation would stall both.
        // Settle that overlap directly between them (no clock motion).
        if off_chunk != 0 && adj_chunk != 0 && signof(off_chunk) != signof(adj_chunk) {
            let conflict = off_chunk.wrapping_abs().min(adj_chunk.wrapping_abs());

            self.transfer_offset_adjust(signof(off_chunk).wrapping_mul(conflict));
        }

        // Net is what the clock delivers; reduce to per-tick, then floor.
        let net = off_chunk.wrapping_add(adj_chunk);
        self.skew_delta = net / NTP_INTERVAL_FREQ;
        if self.skew_delta == 0 && net != 0 {
            self.skew_delta = signof(net);
        }
    }

    /// Propagate a new `txc.status` value into the NTP state:
    fn process_adj_status(&mut self, tkid: u32, txc: &__kernel_timex) {
        if self.time_status & STA_PLL != 0 && txc.status & STA_PLL == 0 {
            self.time_state = TIME_OK;
            self.time_status = STA_UNSYNC;
            self.ntp_next_leap_sec = TIME64_MAX;
            // Restart PPS frequency calibration
            self.pps_reset_freq_interval();
        }

        // If we turn on PLL adjustments then reset the
        // reference time to current time.
        if self.time_status & STA_PLL == 0 && txc.status & STA_PLL != 0 {
            // SAFETY: `tkid` is the timekeeper of `self`.
            self.time_reftime = unsafe { ktime_get_ntp_seconds(tkid) } as i64;
        }

        // only set allowed bits
        self.time_status &= STA_RONLY;
        self.time_status |= txc.status & !STA_RONLY;
    }

    fn process_adjtimex_modes(&mut self, tkid: u32, txc: &__kernel_timex, time_tai: &mut i32) {
        let modes = |mask| txc.modes & mask != 0;

        if modes(ADJ_STATUS) {
            self.process_adj_status(tkid, txc);
        }

        if modes(ADJ_NANO) {
            self.time_status |= STA_NANO;
        }

        if modes(ADJ_MICRO) {
            self.time_status &= !STA_NANO;
        }

        if modes(ADJ_FREQUENCY) {
            self.time_freq = txc
                .freq
                .wrapping_mul(PPM_SCALE)
                .clamp(-MAXFREQ_SCALED, MAXFREQ_SCALED);
            // Update pps_freq
            self.pps_set_freq();
        }

        if modes(ADJ_MAXERROR) {
            self.time_maxerror = txc.maxerror.clamp(0, NTP_PHASE_LIMIT);
        }

        if modes(ADJ_ESTERROR) {
            self.time_esterror = txc.esterror.clamp(0, NTP_PHASE_LIMIT);
        }

        if modes(ADJ_TIMECONST) {
            self.time_constant = txc.constant.clamp(0, MAXTC);
            if self.time_status & STA_NANO == 0 {
                self.time_constant += 4;
            }
            self.time_constant = self.time_constant.clamp(0, MAXTC);
        }

        if modes(ADJ_TAI) && (0..=MAX_TAI_OFFSET).contains(&txc.constant) {
            *time_tai = txc.constant as i32;
        }

        if modes(ADJ_OFFSET) {
            self.update_offset(tkid, txc.offset);
        }

        if modes(ADJ_TICK) {
            self.tick_usec = txc.tick as usize;
        }

        if modes(ADJ_TICK | ADJ_FREQUENCY | ADJ_OFFSET) {
            self.update_frequency();
        }
    }

    /// Record the values that adjtimex() can change.
    ///
    /// # Safety
    /// `ad` is valid.
    unsafe fn audit(&self, ad: *mut audit_ntp_data, time_tai: i32, new: bool) {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            lupos_ntp_audit(ad, AUDIT_NTP_OFFSET, self.time_offset, new);
            lupos_ntp_audit(ad, AUDIT_NTP_FREQ, self.time_freq, new);
            lupos_ntp_audit(ad, AUDIT_NTP_STATUS, self.time_status.into(), new);
            lupos_ntp_audit(ad, AUDIT_NTP_TAI, time_tai.into(), new);
            lupos_ntp_audit(ad, AUDIT_NTP_TICK, self.tick_usec as i64, new);
        }
    }
}

/// Clear NTP state and set the clocksource quantisation adjustment
/// (in ns << NTP_SCALE_SHIFT per second).
///
/// The timekeeping core uses an integer number of cycles (cycle_interval)
/// per NTP interval, so the real time that interval represents differs from
/// the nominal NTP_INTERVAL_LENGTH by up to half a counter period. Folding
/// this fixed offset into `cs_tick_adj` makes it an explicit part of the NTP
/// tick_length computation, instead of being applied during
/// timekeeping accumulation where the NTP code never saw it. Like
/// `ntp_tick_adj` it stays internal to the kernel; userspace still sees the
/// nominal tick via adjtimex. NTP retains its full symmetric ±MAXFREQ range
/// around the corrected base rate.
///
/// Called whenever the clocksource is (re)configured, which is also when the
/// rest of the NTP state must be cleared, so the two are done together.
///
/// # Safety
/// The lock of the timekeeper is held.
#[no_mangle]
pub unsafe extern "C" fn ntp_clear(tkid: u32, cs_tick_adj: i64) {
    // SAFETY: Guaranteed by the caller.
    let ntpdata = unsafe { ntp_data(tkid) };
    ntpdata.cs_tick_adj = cs_tick_adj;
    ntpdata.clear();
}

/// How long ticks are at present, in ns / 2^NTP_SCALE_SHIFT.
///
/// # Safety
/// The lock of the timekeeper is held.
#[no_mangle]
pub unsafe extern "C" fn ntp_tick_length(tkid: u32) -> u64 {
    // SAFETY: Guaranteed by the caller.
    unsafe { ntp_data(tkid).tick_length }
}

/// The slew of each tick of this second.
///
/// # Safety
/// The lock of the timekeeper is held.
#[no_mangle]
pub unsafe extern "C" fn ntp_get_skew_delta(tkid: u32) -> i64 {
    // SAFETY: Guaranteed by the caller.
    unsafe { ntp_data(tkid).skew_delta }
}

/// Drain one accumulation's worth of intentional skew as it is delivered.
///
/// `amount` is the total intentional per-tick skew for this accumulation
/// (skew_delta << shift), in time_offset units (shifted_ns / HZ). The
/// adjtime() linear share is taken from time_adjust first (capped at the
/// MAX_TICKADJ rate, hence `shift`), then the exponential remainder from
/// time_offset. Returns the amount actually claimed (same ÷HZ units).
///
/// # Safety
/// The lock of the timekeeper is held.
#[no_mangle]
pub unsafe extern "C" fn ntp_drain_skew(tkid: u32, amount: i64, shift: u32) -> i64 {
    // SAFETY: Guaranteed by the caller.
    let ntpdata = unsafe { ntp_data(tkid) };
    let unclaimed = ntpdata.drain_time_adjust(amount, shift);
    let unclaimed = ntpdata.drain_time_offset(unclaimed);

    // Return the amount actually drained from the intentional
    // phase offset in time_offset and/or time_adjust.
    amount.wrapping_sub(unclaimed)
}

/// The time of the next leap second against CLOCK_REALTIME in a ktime_t format if a
/// leap second is pending for the core timekeeper. KTIME_MAX otherwise.
///
/// # Safety
/// The lock of the timekeeper is held.
#[no_mangle]
pub unsafe extern "C" fn ntp_get_next_leap(tkid: u32) -> i64 {
    if tkid != TIMEKEEPER_CORE {
        return KTIME_MAX;
    }

    // SAFETY: Guaranteed by the caller.
    let ntpdata = unsafe { ntp_data(TIMEKEEPER_CORE) };
    if ntpdata.time_state == TIME_INS && ntpdata.time_status & STA_INS != 0 {
        return ktime_set(ntpdata.ntp_next_leap_sec);
    }

    KTIME_MAX
}

/// This routine handles the overflow of the microsecond field
///
/// The tricky bits of code to handle the accurate clock support
/// were provided by Dave Mills (Mills@UDEL.EDU) of NTP fame.
/// They were originally developed for SUN and DEC kernels.
/// All the kudos should go to Dave for this stuff.
///
/// Also handles leap second processing, and returns leap offset
///
/// # Safety
/// The lock of the timekeeper is held.
#[no_mangle]
pub unsafe extern "C" fn second_overflow(tkid: u32, secs: i64) -> c_int {
    // SAFETY: Guaranteed by the caller.
    let ntpdata = unsafe { ntp_data(tkid) };
    let leap = ntpdata.leap(secs);

    // Bump the maxerror field
    ntpdata.time_maxerror += MAXFREQ / NSEC_PER_USEC;
    if ntpdata.time_maxerror > NTP_PHASE_LIMIT {
        ntpdata.time_maxerror = NTP_PHASE_LIMIT;
        ntpdata.time_status |= STA_UNSYNC;
    }

    // Check PPS signal
    ntpdata.pps_dec_valid();

    // Compute the phase adjustment for the next second
    ntpdata.update_skew();

    leap
}

/// adjtimex() mainly allows reading (and writing, if superuser) of
/// kernel time-keeping variables. used by xntpd.
///
/// # Safety
/// The lock of the timekeeper is held, and the pointers are valid.
#[no_mangle]
pub unsafe extern "C" fn ntp_adjtimex(
    tkid: u32,
    txc: *mut __kernel_timex,
    ts: *const timespec64,
    time_tai: *mut i32,
    ad: *mut audit_ntp_data,
) -> c_int {
    // SAFETY: Guaranteed by the caller.
    let (ntpdata, txc, ts, time_tai) = unsafe { (ntp_data(tkid), &mut *txc, &*ts, &mut *time_tai) };

    if txc.modes & ADJ_ADJTIME != 0 {
        let save_adjust = ntpdata.time_adjust;

        if txc.modes & ADJ_OFFSET_READONLY == 0 {
            // adjtime() is independent from ntp_adjtime()
            ntpdata.time_adjust = txc.offset;
            ntpdata.time_adjust_frac = 0;
            ntpdata.update_frequency();

            // SAFETY: Guaranteed by the caller.
            unsafe {
                lupos_ntp_audit(ad, AUDIT_NTP_ADJUST, save_adjust, false);
                lupos_ntp_audit(ad, AUDIT_NTP_ADJUST, ntpdata.time_adjust, true);
            }
        }
        txc.offset = save_adjust;
    } else {
        // If there are input parameters, then process them:
        if txc.modes != 0 {
            // SAFETY: Guaranteed by the caller.
            unsafe { ntpdata.audit(ad, *time_tai, false) };

            ntpdata.process_adjtimex_modes(tkid, txc, time_tai);

            // SAFETY: Guaranteed by the caller.
            unsafe { ntpdata.audit(ad, *time_tai, true) };
        }

        txc.offset = shift_right(
            ntpdata.time_offset.wrapping_mul(NTP_INTERVAL_FREQ),
            NTP_SCALE_SHIFT,
        );
        if ntpdata.time_status & STA_NANO == 0 {
            txc.offset /= NSEC_PER_USEC;
        }
    }

    let mut result = ntpdata.time_state;
    if ntpdata.is_error_status() {
        result = TIME_ERROR;
    }

    txc.freq = shift_right(
        (ntpdata.time_freq >> PPM_SCALE_INV_SHIFT).wrapping_mul(PPM_SCALE_INV),
        NTP_SCALE_SHIFT,
    );
    txc.maxerror = ntpdata.time_maxerror;
    txc.esterror = ntpdata.time_esterror;
    txc.status = ntpdata.time_status;
    txc.constant = ntpdata.time_constant;
    txc.precision = 1;
    txc.tolerance = MAXFREQ_SCALED / PPM_SCALE;
    txc.tick = ntpdata.tick_usec as i64;
    txc.tai = *time_tai;

    // Fill PPS status fields
    ntpdata.pps_fill_timex(txc);

    txc.time.tv_sec = ts.tv_sec;
    txc.time.tv_usec = ts.tv_nsec as i64;
    if ntpdata.time_status & STA_NANO == 0 {
        txc.time.tv_usec = ts.tv_nsec as i64 / NSEC_PER_USEC;
    }

    // Handle leapsec adjustments
    if ts.tv_sec >= ntpdata.ntp_next_leap_sec {
        if ntpdata.time_state == TIME_INS && ntpdata.time_status & STA_INS != 0 {
            result = TIME_OOP;
            txc.tai = txc.tai.wrapping_add(1);
            txc.time.tv_sec = txc.time.tv_sec.wrapping_sub(1);
        }
        if ntpdata.time_state == TIME_DEL && ntpdata.time_status & STA_DEL != 0 {
            result = TIME_WAIT;
            txc.tai = txc.tai.wrapping_sub(1);
            txc.time.tv_sec = txc.time.tv_sec.wrapping_add(1);
        }
        if ntpdata.time_state == TIME_OOP && ts.tv_sec == ntpdata.ntp_next_leap_sec {
            result = TIME_WAIT;
        }
    }

    result
}

/// Set the adjustment of the tick from the parameter "ntp_tick_adj=".
///
/// # Safety
/// Only called at boot.
#[no_mangle]
#[link_section = ".init.text"]
pub unsafe extern "C" fn lupos_ntp_set_tick_adj(adj: i64) {
    // SAFETY: Guaranteed by the caller.
    unsafe { ntp_data(TIMEKEEPER_CORE).ntp_tick_adj = adj << NTP_SCALE_SHIFT };
}

/// Initialize the NTP state.
///
/// # Safety
/// Only called at boot.
#[no_mangle]
#[link_section = ".init.text"]
pub unsafe extern "C" fn ntp_init() {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        for id in 0..TIMEKEEPERS_MAX {
            ntp_data(id as u32).clear();
        }
        lupos_ntp_init_sync();
    }
}

/// The update of the hardware clock.
#[cfg(any(CONFIG_GENERIC_CMOS_UPDATE, CONFIG_RTC_SYSTOHC))]
mod sync {
    use core::ffi::{c_int, c_ulong, c_void};
    use core::ptr::addr_of;
    use core::sync::atomic::{AtomicU64, Ordering::Relaxed};

    use super::{ktime_set, NtpData, CONFIG_HZ, NSEC_PER_SEC, STA_UNSYNC, TK_NTP_DATA};
    use crate::layout::{timespec64, timezone};

    const EAGAIN: c_int = 11;
    const ENODEV: c_int = 19;
    const SYNC_PERIOD_NS: u64 = 11 * 60 * NSEC_PER_SEC as u64;

    #[allow(improper_ctypes)]
    extern "C" {
        static persistent_clock_is_local: c_int;
        static sys_tz: timezone;

        fn ktime_get_real_seconds() -> i64;
        fn ktime_get_real_ts64(ts: *mut timespec64);

        // In ntp_helpers.c.
        fn lupos_ntp_timer_start(expires: i64);
        fn lupos_ntp_timer_queued() -> bool;
        fn lupos_ntp_timer_cancel();
        fn lupos_ntp_queue_work();
        fn lupos_ntp_update_persistent_clock(to_set: *const timespec64) -> c_int;
        fn lupos_ntp_update_rtc(to_set: *const timespec64, offset_nsec: *mut c_ulong) -> c_int;
    }

    fn sched_sync_hw_clock(offset_nsec: u64, retry: bool) {
        let period = if retry {
            2 * NSEC_PER_SEC as u64
        } else {
            SYNC_PERIOD_NS
        };

        // SAFETY: The functions have no requirements.
        unsafe {
            let exp = ktime_set(ktime_get_real_seconds());
            lupos_ntp_timer_start(exp.wrapping_add(period.wrapping_sub(offset_nsec) as i64));
        }
    }

    /// Check whether `now` is correct versus the required time to update the RTC
    /// and calculate the value which needs to be written to the RTC so that the
    /// next seconds increment of the RTC after the write is aligned with the next
    /// seconds increment of clock REALTIME.
    ///
    /// ```text
    /// tsched     t1 write(t2.tv_sec - 1sec))	t2 RTC increments seconds
    ///
    /// t2.tv_nsec == 0
    /// tsched = t2 - set_offset_nsec
    /// newval = t2 - NSEC_PER_SEC
    ///
    /// ==> neval = tsched + set_offset_nsec - NSEC_PER_SEC
    /// ```
    ///
    /// As the execution of this code is not guaranteed to happen exactly at
    /// tsched this allows it to happen within a fuzzy region:
    ///
    /// ```text
    ///	abs(now - tsched) < FUZZ
    /// ```
    ///
    /// If `now` is not inside the allowed window the function returns None.
    fn rtc_tv_nsec_ok(set_offset_nsec: u64, now: &timespec64) -> Option<timespec64> {
        const NSEC: u64 = NSEC_PER_SEC as u64;
        /// Allowed error in tv_nsec, arbitrarily set to 5 jiffies in ns.
        const TIME_SET_NSEC_FUZZ: u64 = (NSEC + CONFIG_HZ as u64 / 2) / CONFIG_HZ as u64 * 5;

        let total = (now.tv_nsec as u64).wrapping_add(set_offset_nsec);
        let nsec = total % NSEC;
        let mut sec = now
            .tv_sec
            .wrapping_sub(1)
            .wrapping_add((total / NSEC) as i64);

        if nsec > NSEC - TIME_SET_NSEC_FUZZ {
            sec = sec.wrapping_add(1);
        } else if nsec >= TIME_SET_NSEC_FUZZ {
            return None;
        }
        Some(timespec64 {
            tv_sec: sec,
            tv_nsec: 0,
        })
    }

    /// Tells whether the NTP status is not UNSYNC. Without the lock, as in C.
    fn ntp_synced() -> bool {
        let core: *const NtpData = TK_NTP_DATA.0.get().cast();
        // SAFETY: The core timekeeper is the first one, and always there.
        unsafe { addr_of!((*core).time_status).read_volatile() & STA_UNSYNC == 0 }
    }

    /// If we have an externally synchronized Linux clock, then update RTC clock
    /// accordingly every ~11 minutes. Generally RTCs can only store second
    /// precision, but many RTCs will adjust the phase of their second tick to
    /// match the moment of update. This infrastructure arranges to call to the RTC
    /// set at the correct moment to phase synchronize the RTC second tick over
    /// with the kernel clock.
    ///
    /// # Safety
    /// Only called by the work.
    #[no_mangle]
    pub unsafe extern "C" fn lupos_ntp_sync_hw_clock(_work: *mut c_void) {
        /// The default synchronization offset is 500ms for the deprecated
        /// update_persistent_clock64() under the assumption that it uses
        /// the infamous CMOS clock (MC146818). Only the work uses it.
        static OFFSET_NSEC: AtomicU64 = AtomicU64::new(NSEC_PER_SEC as u64 / 2);

        // SAFETY: The leaves have no requirements, and the pointers are valid.
        unsafe {
            // Don't update if STA_UNSYNC is set and if ntp_notify_cmos_timer()
            // managed to schedule the work between the timer firing and the
            // work being able to rearm the timer. Wait for the timer to expire.
            if !ntp_synced() || lupos_ntp_timer_queued() {
                return;
            }

            let mut offset_nsec = OFFSET_NSEC.load(Relaxed) as c_ulong;
            let mut res = -EAGAIN;
            let mut now = timespec64 {
                tv_sec: 0,
                tv_nsec: 0,
            };

            ktime_get_real_ts64(&mut now);
            // If `now` is not in the allowed window, try again
            if let Some(mut to_set) = rtc_tv_nsec_ok(offset_nsec as u64, &now) {
                // Take timezone adjusted RTCs into account
                if persistent_clock_is_local != 0 {
                    to_set.tv_sec -= i64::from(sys_tz.tz_minuteswest.wrapping_mul(60));
                }

                // Try the legacy RTC first.
                res = lupos_ntp_update_persistent_clock(&to_set);
                if res == -ENODEV {
                    // Try the RTC class
                    res = lupos_ntp_update_rtc(&to_set, &mut offset_nsec);
                    OFFSET_NSEC.store(offset_nsec as u64, Relaxed);
                    if res == -ENODEV {
                        return;
                    }
                }
            }
            sched_sync_hw_clock(offset_nsec as u64, res != 0);
        }
    }

    /// The time or the status changed: update the hardware clock if it is time.
    ///
    /// # Safety
    /// The caller can sleep if `offset_set`.
    #[no_mangle]
    pub unsafe extern "C" fn ntp_notify_cmos_timer(offset_set: bool) {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            // If the time jumped (using ADJ_SETOFFSET) cancels sync timer,
            // which may have been running if the time was synchronized
            // prior to the ADJ_SETOFFSET call.
            if offset_set {
                lupos_ntp_timer_cancel();
            }

            // When the work is currently executed but has not yet the timer
            // rearmed this queues the work immediately again. No big issue,
            // just a pointless work scheduled.
            if ntp_synced() && !lupos_ntp_timer_queued() {
                lupos_ntp_queue_work();
            }
        }
    }
}

#[cfg(any(CONFIG_GENERIC_CMOS_UPDATE, CONFIG_RTC_SYSTOHC))]
pub use sync::*;

/// The discipline of the clock by a pulse-per-second (PPS) signal.
#[cfg(CONFIG_NTP_PPS)]
mod pps {
    use super::*;

    const STA_PPSFREQ: c_int = 0x0002;
    const STA_PPSTIME: c_int = 0x0004;
    const STA_PPSSIGNAL: c_int = 0x0100;
    const STA_PPSJITTER: c_int = 0x0200;
    const STA_PPSWANDER: c_int = 0x0400;
    const STA_PPSERROR: c_int = 0x0800;

    // The following variables are used when a pulse-per-second (PPS) signal
    // is available. They establish the engineering parameters of the clock
    // discipline loop when controlled by the PPS signal.

    /// PPS signal watchdog max (s)
    const PPS_VALID: c_int = 10;
    /// popcorn spike threshold (shift)
    const PPS_POPCORN: u32 = 4;
    /// min freq interval (s) (shift)
    const PPS_INTMIN: c_int = 2;
    /// max freq interval (s) (shift)
    const PPS_INTMAX: c_int = 8;
    /// number of consecutive good intervals to increase pps_shift or consecutive bad
    /// intervals to decrease it
    const PPS_INTCOUNT: c_int = 4;
    /// max PPS freq wander (ns/s)
    const PPS_MAXWANDER: i64 = 100_000;

    extern "C" {
        fn lupos_ntp_print_too_long(sec: i64);
        fn lupos_ntp_print_wander(delta: i64);
        fn lupos_ntp_print_jitter(jitter: i64, limit: i64);
        fn lupos_ntp_print_bad_pulse();
    }

    /// The state for the PPS signal.
    pub(super) struct Pps {
        /// PPS signal watchdog counter
        valid: c_int,
        /// PPS phase median filter
        tf: [i64; 3],
        /// PPS current jitter in nanoseconds
        jitter: i64,
        /// PPS beginning of the last freq interval
        fbase: timespec64,
        /// PPS current interval duration in seconds (shift value)
        shift: c_int,
        /// PPS interval counter
        intcnt: c_int,
        /// PPS frequency offset in scaled ns/s
        freq: i64,
        /// PPS current stability in scaled ns/s
        stabil: i64,
        /// PPS monitor: calibration intervals
        calcnt: i64,
        /// PPS monitor: jitter limit exceeded
        jitcnt: i64,
        /// PPS monitor: stability limit exceeded
        stbcnt: i64,
        /// PPS monitor: calibration errors
        errcnt: i64,
    }

    impl Pps {
        pub(super) const NEW: Self = Self {
            valid: 0,
            tf: [0; 3],
            jitter: 0,
            fbase: timespec64 {
                tv_sec: 0,
                tv_nsec: 0,
            },
            shift: 0,
            intcnt: 0,
            freq: 0,
            stabil: 0,
            calcnt: 0,
            jitcnt: 0,
            stbcnt: 0,
            errcnt: 0,
        };

        /// Decrease frequency calibration interval length. It is halved after four
        /// consecutive unstable intervals.
        fn dec_freq_interval(&mut self) {
            self.intcnt -= 1;
            if self.intcnt <= -PPS_INTCOUNT {
                self.intcnt = -PPS_INTCOUNT;
                if self.shift > PPS_INTMIN {
                    self.shift -= 1;
                    self.intcnt = 0;
                }
            }
        }

        /// Increase frequency calibration interval length. It is doubled after
        /// four consecutive stable intervals.
        fn inc_freq_interval(&mut self) {
            self.intcnt += 1;
            if self.intcnt >= PPS_INTCOUNT {
                self.intcnt = PPS_INTCOUNT;
                if self.shift < PPS_INTMAX {
                    self.shift += 1;
                    self.intcnt = 0;
                }
            }
        }
    }

    /// This is basically a struct timespec, but it is
    /// semantically different (and it is the reason why it was invented):
    /// `nsec` has a range of ( -NSEC_PER_SEC / 2, NSEC_PER_SEC / 2 ]
    /// while timespec.tv_nsec has a range of [0, NSEC_PER_SEC)
    struct Normtime {
        sec: i64,
        nsec: i64,
    }

    /// Normalize the timestamp so that nsec is in the
    /// [ -NSEC_PER_SEC / 2, NSEC_PER_SEC / 2 ] interval
    fn normalize(ts: &timespec64) -> Normtime {
        let mut norm = Normtime {
            sec: ts.tv_sec,
            nsec: ts.tv_nsec as i64,
        };

        if norm.nsec > NSEC_PER_SEC >> 1 {
            norm.nsec -= NSEC_PER_SEC;
            norm.sec = norm.sec.wrapping_add(1);
        }

        norm
    }

    /// `timespec64_sub()`
    fn sub(a: &timespec64, b: &timespec64) -> timespec64 {
        let nsec = a.tv_nsec as i64 - b.tv_nsec as i64;
        timespec64 {
            tv_sec: a
                .tv_sec
                .wrapping_sub(b.tv_sec)
                .wrapping_add(nsec.div_euclid(NSEC_PER_SEC)),
            tv_nsec: nsec.rem_euclid(NSEC_PER_SEC) as _,
        }
    }

    impl NtpData {
        /// PPS kernel consumer compensates the whole phase error immediately.
        /// Otherwise, reduce the offset by a fixed factor times the time constant.
        pub(super) fn offset_chunk(&self) -> i64 {
            const BOTH: c_int = STA_PPSTIME | STA_PPSSIGNAL;

            if self.time_status & BOTH == BOTH {
                self.time_offset
            } else {
                shift_right(self.time_offset, SHIFT_PLL + self.time_constant as u32)
            }
        }

        pub(super) fn pps_reset_freq_interval(&mut self) {
            // The PPS calibration interval may end surprisingly early
            self.pps.shift = PPS_INTMIN;
            self.pps.intcnt = 0;
        }

        /// Clears the PPS state variables
        pub(super) fn pps_clear(&mut self) {
            self.pps_reset_freq_interval();
            self.pps.tf = [0; 3];
            self.pps.fbase.tv_sec = 0;
            self.pps.fbase.tv_nsec = 0;
            self.pps.freq = 0;
        }

        /// Decrease pps_valid to indicate that another second has passed since the
        /// last PPS signal. When it reaches 0, indicate that PPS signal is missing.
        pub(super) fn pps_dec_valid(&mut self) {
            if self.pps.valid > 0 {
                self.pps.valid -= 1;
            } else {
                self.time_status &= !(STA_PPSSIGNAL | STA_PPSJITTER | STA_PPSWANDER | STA_PPSERROR);
                self.pps_clear();
            }
        }

        pub(super) fn pps_set_freq(&mut self) {
            self.pps.freq = self.time_freq;
        }

        pub(super) fn is_error_status(&self) -> bool {
            let status = self.time_status;

            status & (STA_UNSYNC | STA_CLOCKERR) != 0
                // PPS signal lost when either PPS time or PPS frequency
                // synchronization requested
                || (status & (STA_PPSFREQ | STA_PPSTIME) != 0 && status & STA_PPSSIGNAL == 0)
                // PPS jitter exceeded when PPS time synchronization
                // requested
                || status & (STA_PPSTIME | STA_PPSJITTER) == STA_PPSTIME | STA_PPSJITTER
                // PPS wander exceeded or calibration error when PPS
                // frequency synchronization requested
                || (status & STA_PPSFREQ != 0 && status & (STA_PPSWANDER | STA_PPSERROR) != 0)
        }

        pub(super) fn pps_fill_timex(&self, txc: &mut __kernel_timex) {
            txc.ppsfreq = shift_right(
                (self.pps.freq >> PPM_SCALE_INV_SHIFT).wrapping_mul(PPM_SCALE_INV),
                NTP_SCALE_SHIFT,
            );
            txc.jitter = self.pps.jitter;
            if self.time_status & STA_NANO == 0 {
                txc.jitter = self.pps.jitter / NSEC_PER_USEC;
            }
            txc.shift = self.pps.shift;
            txc.stabil = self.pps.stabil;
            txc.jitcnt = self.pps.jitcnt;
            txc.calcnt = self.pps.calcnt;
            txc.errcnt = self.pps.errcnt;
            txc.stbcnt = self.pps.stbcnt;
        }

        /// Update clock frequency based on MONOTONIC_RAW clock PPS signal
        /// timestamps
        ///
        /// At the end of the calibration interval the difference between the
        /// first and last MONOTONIC_RAW clock timestamps divided by the length
        /// of the interval becomes the frequency update. If the interval was
        /// too long, the data are discarded.
        fn hardpps_update_freq(&mut self, norm: &Normtime) {
            // Check if the frequency interval was too long
            if norm.sec > 2 << self.pps.shift {
                self.time_status |= STA_PPSERROR;
                self.pps.errcnt += 1;
                self.pps.dec_freq_interval();
                // SAFETY: The leaf has no requirements.
                unsafe { lupos_ntp_print_too_long(norm.sec) };
                return;
            }

            // Here the raw frequency offset and wander (stability) is
            // calculated. If the wander is less than the wander threshold the
            // interval is increased; otherwise it is decreased.
            let ftemp = (-norm.nsec << NTP_SCALE_SHIFT) / norm.sec;
            let delta = shift_right(ftemp.wrapping_sub(self.pps.freq), NTP_SCALE_SHIFT);
            self.pps.freq = ftemp;
            if !(-PPS_MAXWANDER..=PPS_MAXWANDER).contains(&delta) {
                // SAFETY: The leaf has no requirements.
                unsafe { lupos_ntp_print_wander(delta) };
                self.time_status |= STA_PPSWANDER;
                self.pps.stbcnt += 1;
                self.pps.dec_freq_interval();
            } else {
                // Good sample
                self.pps.inc_freq_interval();
            }

            // The stability metric is calculated as the average of recent
            // frequency changes, but is used only for performance monitoring
            let stabil = (delta.wrapping_abs() << (NTP_SCALE_SHIFT - SHIFT_USEC)) / NSEC_PER_USEC;
            self.pps.stabil += (stabil - self.pps.stabil) >> PPS_INTMIN;

            // If enabled, the system clock frequency is updated
            if self.time_status & STA_PPSFREQ != 0 && self.time_status & STA_FREQHOLD == 0 {
                self.time_freq = self.pps.freq;
                self.update_frequency();
            }
        }

        /// Correct REALTIME clock phase error against PPS signal
        fn hardpps_update_phase(&mut self, error: i64) {
            // Add the sample to the median filter
            self.pps.tf = [-error, self.pps.tf[0], self.pps.tf[1]];
            // Get current phase correction and jitter
            // TODO: test various filters
            let correction = self.pps.tf[0];
            let jitter = (self.pps.tf[0] - self.pps.tf[1]).abs();

            // Nominal jitter is due to PPS signal noise. If it exceeds the
            // threshold, the sample is discarded; otherwise, if so enabled,
            // the time offset is updated.
            let limit = self.pps.jitter << PPS_POPCORN;
            if jitter > limit {
                // SAFETY: The leaf has no requirements.
                unsafe { lupos_ntp_print_jitter(jitter, limit) };
                self.time_status |= STA_PPSJITTER;
                self.pps.jitcnt += 1;
            } else if self.time_status & STA_PPSTIME != 0 {
                // Correct the time using the phase offset
                self.time_offset = (correction << NTP_SCALE_SHIFT) / NTP_INTERVAL_FREQ;
                // Cancel running adjtime()
                self.time_adjust = 0;
                self.time_adjust_frac = 0;
            }
            // Update jitter
            self.pps.jitter += (jitter - self.pps.jitter) >> PPS_INTMIN;
        }
    }

    /// Discipline CPU clock oscillator to external PPS signal
    ///
    /// This routine is called at each PPS signal arrival in order to
    /// discipline the CPU clock oscillator to the PPS signal. It takes two
    /// parameters: REALTIME and MONOTONIC_RAW clock timestamps. The former
    /// is used to correct clock phase error and the latter is used to
    /// correct the frequency.
    ///
    /// This code is based on David Mills's reference nanokernel
    /// implementation. It was mostly rewritten but keeps the same idea.
    ///
    /// # Safety
    /// The lock of the core timekeeper is held, and the times are valid.
    #[no_mangle]
    pub unsafe extern "C" fn __hardpps(phase_ts: *const timespec64, raw_ts: *const timespec64) {
        // SAFETY: Guaranteed by the caller.
        let (ntpdata, phase_ts, raw_ts) =
            unsafe { (ntp_data(TIMEKEEPER_CORE), &*phase_ts, &*raw_ts) };

        // Clear the error bits, they will be set again if needed
        ntpdata.time_status &= !(STA_PPSJITTER | STA_PPSWANDER | STA_PPSERROR);

        // indicate signal presence
        ntpdata.time_status |= STA_PPSSIGNAL;
        ntpdata.pps.valid = PPS_VALID;

        // When called for the first time, just start the frequency
        // interval
        if ntpdata.pps.fbase.tv_sec == 0 {
            ntpdata.pps.fbase = *raw_ts;
            return;
        }

        // Ok, now we have a base for frequency calculation
        let freq_norm = normalize(&sub(raw_ts, &ntpdata.pps.fbase));

        // Check that the signal is in the range
        // [1s - MAXFREQ us, 1s + MAXFREQ us], otherwise reject it
        let limit = MAXFREQ.wrapping_mul(freq_norm.sec);
        if freq_norm.sec == 0
            || freq_norm.nsec > limit
            || freq_norm.nsec < (-MAXFREQ).wrapping_mul(freq_norm.sec)
        {
            ntpdata.time_status |= STA_PPSJITTER;
            // Restart the frequency calibration interval
            ntpdata.pps.fbase = *raw_ts;
            // SAFETY: The leaf has no requirements.
            unsafe { lupos_ntp_print_bad_pulse() };
            return;
        }

        // Signal is ok. Check if the current frequency interval is finished
        if freq_norm.sec >= 1 << ntpdata.pps.shift {
            ntpdata.pps.calcnt += 1;
            // Restart the frequency calibration interval
            ntpdata.pps.fbase = *raw_ts;
            ntpdata.hardpps_update_freq(&freq_norm);
        }

        ntpdata.hardpps_update_phase(normalize(phase_ts).nsec);
    }
}

#[cfg(CONFIG_NTP_PPS)]
pub use pps::__hardpps;
