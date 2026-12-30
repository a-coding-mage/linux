# SPDX-License-Identifier: GPL-2.0

# Branch profiling isn't noinstr-safe
ifdef CONFIG_TRACE_BRANCH_PROFILING
CFLAGS_sched_clock.o += -DDISABLE_BRANCH_PROFILING
endif

obj-y += time.o timer.o hrtimer.o $(if $(CONFIG_RUST_SLEEP_TIMEOUT),sleep_timeout_rust.o sleep_timeout_helpers.o,sleep_timeout.o)
obj-y += timekeeping.o $(if $(CONFIG_RUST_NTP),ntp_rust.o ntp_helpers.o,ntp.o) clocksource.o timer_list.o
obj-y += $(if $(CONFIG_RUST_JIFFIES),jiffies_rust.o jiffies_helpers.o,jiffies.o)
ifeq ($(CONFIG_RUST_TIMECONV),y)
timeconv-provider := timeconv_rust.o
$(obj)/timeconv_rust.o: modfile := kernel/time/timeconv
else
timeconv-provider := timeconv.o
endif
ifeq ($(CONFIG_RUST_TIMECOUNTER),y)
timecounter-provider := timecounter_rust.o timecounter_helpers.o
$(obj)/timecounter_rust.o: modfile := kernel/time/timecounter
else
timecounter-provider := timecounter.o
endif
obj-y += $(timeconv-provider) $(timecounter-provider) alarmtimer.o

ifeq ($(CONFIG_POSIX_TIMERS),y)
 obj-y += posix-timers.o posix-cpu-timers.o $(if $(CONFIG_RUST_POSIX_CLOCK),posix-clock_rust.o posix-clock_helpers.o,posix-clock.o) $(if $(CONFIG_RUST_ITIMER),itimer_rust.o itimer_helpers.o,itimer.o)
else
 obj-y += posix-stubs.o
endif

obj-$(CONFIG_GENERIC_CLOCKEVENTS)		+= $(if $(CONFIG_RUST_CLOCKEVENTS),clockevents_rust.o clockevents_helpers.o tick-common_rust.o tick-common_helpers.o,clockevents.o tick-common.o)
ifeq ($(CONFIG_GENERIC_CLOCKEVENTS_BROADCAST),y)
 obj-y						+= $(if $(CONFIG_RUST_TICK_BROADCAST),tick-broadcast_rust.o tick-broadcast_helpers.o,tick-broadcast.o)
 obj-$(CONFIG_TICK_ONESHOT)			+= $(if $(CONFIG_RUST_TICK_BROADCAST),tick-broadcast-hrtimer_rust.o,tick-broadcast-hrtimer.o)
endif
obj-$(CONFIG_GENERIC_SCHED_CLOCK)		+= sched_clock.o
obj-$(CONFIG_TICK_ONESHOT)			+= $(if $(CONFIG_RUST_CLOCKEVENTS),tick-oneshot_rust.o tick-oneshot_helpers.o,tick-oneshot.o) $(if $(CONFIG_RUST_TICK_SCHED),tick-sched_rust.o tick-sched_helpers.o,tick-sched.o)
obj-$(CONFIG_LEGACY_TIMER_TICK)			+= tick-legacy.o
ifeq ($(CONFIG_SMP),y)
 obj-$(CONFIG_NO_HZ_COMMON)			+= timer_migration.o
endif
obj-$(CONFIG_GENERIC_GETTIMEOFDAY)		+= vsyscall.o
obj-$(CONFIG_DEBUG_FS)				+= timekeeping_debug.o
obj-$(CONFIG_TEST_UDELAY)			+= test_udelay.o
obj-$(CONFIG_TIME_NS)				+= namespace.o
obj-$(CONFIG_TIME_NS_VDSO)			+= namespace_vdso.o
obj-$(CONFIG_TEST_CLOCKSOURCE_WATCHDOG)		+= clocksource-wdtest.o
obj-$(CONFIG_TIME_KUNIT_TEST)			+= time_test.o
