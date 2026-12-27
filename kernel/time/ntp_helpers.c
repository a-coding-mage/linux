// SPDX-License-Identifier: GPL-2.0
/*
 * Native leaves for the Rust NTP state machine: messages, records for audit, the hardware
 * clock with its timer and work, and the boot parameter. The logic is in kernel/time/ntp.rs.
 */
#include <linux/build_bug.h>
#include <linux/capability.h>
#include <linux/clocksource.h>
#include <linux/workqueue.h>
#include <linux/hrtimer.h>
#include <linux/jiffies.h>
#include <linux/math64.h>
#include <linux/timex.h>
#include <linux/time.h>
#include <linux/mm.h>
#include <linux/module.h>
#include <linux/rtc.h>
#include <linux/audit.h>
#include <linux/timekeeper_internal.h>

#include "ntp_internal.h"
#include "timekeeping_internal.h"

static_assert(USER_HZ == 100 && NTP_INTERVAL_FREQ == CONFIG_HZ && NTP_SCALE_SHIFT == 32);
static_assert(TIMEKEEPER_CORE == 0);
static_assert(TIMEKEEPERS_MAX == (IS_ENABLED(CONFIG_POSIX_AUX_CLOCKS) ? 9 : 1));
static_assert(SHIFT_PLL == 2 && SHIFT_FLL == 2 && SHIFT_USEC == 16 && MAXTC == 10);
static_assert(PPM_SCALE_INV_SHIFT == 19 && MAXPHASE == 500000000 && MAXFREQ == 500000);
static_assert(MINSEC == 256 && MAXSEC == 2048 && NTP_PHASE_LIMIT == 16000000);
static_assert(TIME_OK == 0 && TIME_INS == 1 && TIME_DEL == 2 && TIME_OOP == 3);
static_assert(TIME_WAIT == 4 && TIME_ERROR == 5);
static_assert(STA_PLL == 0x0001 && STA_FLL == 0x0008 && STA_INS == 0x0010 && STA_DEL == 0x0020);
static_assert(STA_UNSYNC == 0x0040 && STA_FREQHOLD == 0x0080 && STA_CLOCKERR == 0x1000);
static_assert(STA_NANO == 0x2000 && STA_MODE == 0x4000 && STA_RONLY == 0xff00);
static_assert(STA_PPSFREQ == 0x0002 && STA_PPSTIME == 0x0004 && STA_PPSSIGNAL == 0x0100);
static_assert(STA_PPSJITTER == 0x0200 && STA_PPSWANDER == 0x0400 && STA_PPSERROR == 0x0800);
static_assert(ADJ_OFFSET == 0x0001 && ADJ_FREQUENCY == 0x0002 && ADJ_MAXERROR == 0x0004);
static_assert(ADJ_ESTERROR == 0x0008 && ADJ_STATUS == 0x0010 && ADJ_TIMECONST == 0x0020);
static_assert(ADJ_TAI == 0x0080 && ADJ_MICRO == 0x1000 && ADJ_NANO == 0x2000);
static_assert(ADJ_TICK == 0x4000 && ADJ_ADJTIME == 0x8000 && ADJ_OFFSET_READONLY == 0x2000);
static_assert(AUDIT_NTP_OFFSET == 0 && AUDIT_NTP_FREQ == 1 && AUDIT_NTP_STATUS == 2);
static_assert(AUDIT_NTP_TAI == 3 && AUDIT_NTP_TICK == 4 && AUDIT_NTP_ADJUST == 5);

void lupos_ntp_init_sync(void);
void lupos_ntp_print_leap(bool inserting);
void lupos_ntp_audit(struct audit_ntp_data *ad, u32 kind, s64 value, bool new);

/* In ntp.rs */
void lupos_ntp_set_tick_adj(s64 adj);

void lupos_ntp_print_leap(bool inserting)
{
	if (inserting)
		pr_notice("Clock: inserting leap second 23:59:60 UTC\n");
	else
		pr_notice("Clock: deleting leap second 23:59:59 UTC\n");
}

void lupos_ntp_audit(struct audit_ntp_data *ad, u32 kind, s64 value, bool new)
{
	if (new)
		audit_ntp_set_new(ad, kind, value);
	else
		audit_ntp_set_old(ad, kind, value);
}

#if defined(CONFIG_GENERIC_CMOS_UPDATE) || defined(CONFIG_RTC_SYSTOHC)
void lupos_ntp_timer_start(ktime_t expires);
bool lupos_ntp_timer_queued(void);
void lupos_ntp_timer_cancel(void);
void lupos_ntp_queue_work(void);
int lupos_ntp_update_persistent_clock(const struct timespec64 *to_set);
int lupos_ntp_update_rtc(struct timespec64 *to_set, unsigned long *offset_nsec);

/* In ntp.rs */
void lupos_ntp_sync_hw_clock(struct work_struct *work);

static DECLARE_WORK(sync_work, lupos_ntp_sync_hw_clock);
static struct hrtimer sync_hrtimer;

void lupos_ntp_queue_work(void)
{
	queue_work(system_freezable_power_efficient_wq, &sync_work);
}

static enum hrtimer_restart sync_timer_callback(struct hrtimer *timer)
{
	lupos_ntp_queue_work();

	return HRTIMER_NORESTART;
}

void lupos_ntp_timer_start(ktime_t expires)
{
	hrtimer_start(&sync_hrtimer, expires, HRTIMER_MODE_ABS);
}

bool lupos_ntp_timer_queued(void)
{
	return hrtimer_is_queued(&sync_hrtimer);
}

void lupos_ntp_timer_cancel(void)
{
	hrtimer_cancel(&sync_hrtimer);
}

#ifdef CONFIG_GENERIC_CMOS_UPDATE
int __weak update_persistent_clock64(struct timespec64 now64)
{
	return -ENODEV;
}
#else
static inline int update_persistent_clock64(struct timespec64 now64)
{
	return -ENODEV;
}
#endif

#ifdef CONFIG_RTC_SYSTOHC
/* Save NTP synchronized time to the RTC */
int lupos_ntp_update_rtc(struct timespec64 *to_set, unsigned long *offset_nsec)
{
	struct rtc_device *rtc;
	struct rtc_time tm;
	int err = -ENODEV;

	rtc = rtc_class_open(CONFIG_RTC_SYSTOHC_DEVICE);
	if (!rtc)
		return -ENODEV;

	if (!rtc->ops || !rtc->ops->set_time)
		goto out_close;

	/* First call might not have the correct offset */
	if (*offset_nsec == rtc->set_offset_nsec) {
		rtc_time64_to_tm(to_set->tv_sec, &tm);
		err = rtc_set_time(rtc, &tm);
	} else {
		/* Store the update offset and let the caller try again */
		*offset_nsec = rtc->set_offset_nsec;
		err = -EAGAIN;
	}
out_close:
	rtc_class_close(rtc);
	return err;
}
#else
int lupos_ntp_update_rtc(struct timespec64 *to_set, unsigned long *offset_nsec)
{
	return -ENODEV;
}
#endif

int lupos_ntp_update_persistent_clock(const struct timespec64 *to_set)
{
	return update_persistent_clock64(*to_set);
}

void __init lupos_ntp_init_sync(void)
{
	hrtimer_setup(&sync_hrtimer, sync_timer_callback, CLOCK_REALTIME, HRTIMER_MODE_ABS);
}
#else
void __init lupos_ntp_init_sync(void)
{
}
#endif

#ifdef CONFIG_NTP_PPS
void lupos_ntp_print_too_long(s64 sec);
void lupos_ntp_print_wander(s64 delta);
void lupos_ntp_print_jitter(s64 jitter, s64 limit);
void lupos_ntp_print_bad_pulse(void);

void lupos_ntp_print_too_long(s64 sec)
{
	printk_deferred(KERN_ERR "hardpps: PPSERROR: interval too long - %lld s\n", sec);
}

void lupos_ntp_print_wander(s64 delta)
{
	printk_deferred(KERN_WARNING "hardpps: PPSWANDER: change=%lld\n", delta);
}

void lupos_ntp_print_jitter(s64 jitter, s64 limit)
{
	printk_deferred(KERN_WARNING "hardpps: PPSJITTER: jitter=%lld, limit=%lld\n", jitter, limit);
}

void lupos_ntp_print_bad_pulse(void)
{
	printk_deferred(KERN_ERR "hardpps: PPSJITTER: bad pulse\n");
}
#endif

static int __init ntp_tick_adj_setup(char *str)
{
	s64 adj;
	int rc = kstrtos64(str, 0, &adj);

	if (rc)
		return rc;

	lupos_ntp_set_tick_adj(adj);
	return 1;
}
__setup("ntp_tick_adj=", ntp_tick_adj_setup);
