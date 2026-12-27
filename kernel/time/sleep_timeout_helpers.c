// SPDX-License-Identifier: GPL-2.0
/*
 * Native leaves for the Rust sleeping functions: macros and inline functions of tasks and
 * timers. The functions are in kernel/time/sleep_timeout.rs.
 */

#include <linux/build_bug.h>
#include <linux/delay.h>
#include <linux/hrtimer.h>
#include <linux/jiffies.h>
#include <linux/sched/signal.h>
#include <linux/timer.h>

static_assert(TASK_RUNNING == 0 && TASK_INTERRUPTIBLE == 1 && TASK_UNINTERRUPTIBLE == 2);
static_assert(TASK_KILLABLE == 0x102 && TASK_IDLE == 0x402);
static_assert(MAX_SCHEDULE_TIMEOUT == LONG_MAX && NSEC_PER_USEC == 1000);
static_assert(HRTIMER_MODE_ABS == 0 && CLOCK_MONOTONIC == 1);
static_assert(sizeof(ktime_t) == 8);

struct task_struct *lupos_sleep_current(void);
void lupos_sleep_set_state(unsigned int state);
bool lupos_sleep_signal_pending(void);
unsigned long lupos_sleep_msecs_to_jiffies(unsigned int msecs);
unsigned int lupos_sleep_jiffies_to_msecs(unsigned long j);
void lupos_sleep_print_wrong(long timeout);
void lupos_sleep_timer_setup(struct timer_list *timer, void (*function)(struct timer_list *));
void lupos_sleep_timer_destroy(struct timer_list *timer);
void lupos_sleep_set_expires(struct hrtimer *timer, ktime_t expires, u64 delta);
void lupos_sleep_hrtimer_destroy(struct hrtimer *timer);

struct task_struct *lupos_sleep_current(void)
{
	return current;
}

void lupos_sleep_set_state(unsigned int state)
{
	__set_current_state(state);
}

bool lupos_sleep_signal_pending(void)
{
	return signal_pending(current);
}

unsigned long lupos_sleep_msecs_to_jiffies(unsigned int msecs)
{
	return msecs_to_jiffies(msecs);
}

unsigned int lupos_sleep_jiffies_to_msecs(unsigned long j)
{
	return jiffies_to_msecs(j);
}

void lupos_sleep_print_wrong(long timeout)
{
	pr_err("%s: wrong timeout value %lx\n", "schedule_timeout", timeout);
}

/* The timer is on the stack of the Rust caller. */
void lupos_sleep_timer_setup(struct timer_list *timer, void (*function)(struct timer_list *))
{
	timer_setup_on_stack(timer, function, 0);
}

void lupos_sleep_timer_destroy(struct timer_list *timer)
{
	timer_destroy_on_stack(timer);
}

void lupos_sleep_set_expires(struct hrtimer *timer, ktime_t expires, u64 delta)
{
	hrtimer_set_expires_range_ns(timer, expires, delta);
}

void lupos_sleep_hrtimer_destroy(struct hrtimer *timer)
{
	destroy_hrtimer_on_stack(timer);
}
