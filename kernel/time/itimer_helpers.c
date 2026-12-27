// SPDX-License-Identifier: GPL-2.0
/*
 * Native leaves for the Rust interval timers: the entries of the system calls, the current
 * task, locks, inline functions of timers, the signal and tracepoints. The timers are in
 * kernel/time/itimer.rs.
 */

#include <linux/build_bug.h>
#include <linux/kernel.h>
#include <linux/interrupt.h>
#include <linux/syscalls.h>
#include <linux/time.h>
#include <linux/sched/signal.h>
#include <linux/sched/cputime.h>
#include <linux/posix-timers.h>
#include <linux/hrtimer.h>
#include <trace/events/timer.h>
#include <linux/compat.h>

#include <linux/uaccess.h>

static_assert(ITIMER_REAL == 0 && ITIMER_VIRTUAL == 1 && ITIMER_PROF == 2);
static_assert(CPUCLOCK_PROF == 0 && CPUCLOCK_VIRT == 1 && CPUCLOCK_MAX == 3);
static_assert(PIDTYPE_TGID == 1 && HRTIMER_NORESTART == 0);
static_assert(sizeof(struct __kernel_old_itimerval) == 4 * sizeof(s64));
static_assert(offsetof(struct __kernel_old_itimerval, it_value) == 2 * sizeof(s64));
static_assert(offsetof(struct __kernel_old_timeval, tv_usec) == sizeof(s64));
static_assert(sizeof(struct old_timeval32) == 2 * sizeof(s32));

extern const u64 lupos_itimer_tick_nsec;
struct task_struct *lupos_itimer_current(void);
void lupos_itimer_lock(struct task_struct *tsk);
void lupos_itimer_unlock(struct task_struct *tsk);
bool lupos_itimer_queued(struct hrtimer *timer);
void lupos_itimer_restart(struct hrtimer *timer, ktime_t interval);
void lupos_itimer_start(struct hrtimer *timer, ktime_t expires);
void lupos_itimer_wait_running(struct hrtimer *timer);
void lupos_itimer_expire(struct pid *leader);
void lupos_itimer_trace(int which, const struct itimerspec64 *value, u64 expires);
void lupos_itimer_warn_null(bool compat);

/* In itimer.rs */
long lupos_getitimer(int which, void __user *value, bool compat);
long lupos_setitimer(int which, const void __user *value, void __user *ovalue, bool compat);
unsigned int lupos_alarm(unsigned int seconds);

const u64 lupos_itimer_tick_nsec = TICK_NSEC;

struct task_struct *lupos_itimer_current(void)
{
	return current;
}

void lupos_itimer_lock(struct task_struct *tsk)
	__context_unsafe(/* conditional on the caller */)
{
	spin_lock_irq(&tsk->sighand->siglock);
}

void lupos_itimer_unlock(struct task_struct *tsk)
	__context_unsafe(/* conditional on the caller */)
{
	spin_unlock_irq(&tsk->sighand->siglock);
}

bool lupos_itimer_queued(struct hrtimer *timer)
{
	return hrtimer_is_queued(timer);
}

void lupos_itimer_restart(struct hrtimer *timer, ktime_t interval)
{
	hrtimer_forward_now(timer, interval);
	hrtimer_restart(timer);
}

void lupos_itimer_start(struct hrtimer *timer, ktime_t expires)
{
	hrtimer_start(timer, expires, HRTIMER_MODE_REL);
}

void lupos_itimer_wait_running(struct hrtimer *timer)
{
	hrtimer_cancel_wait_running(timer);
}

void lupos_itimer_expire(struct pid *leader)
{
	trace_itimer_expire(ITIMER_REAL, leader, 0);
	kill_pid_info(SIGALRM, SEND_SIG_PRIV, leader);
}

void lupos_itimer_trace(int which, const struct itimerspec64 *value, u64 expires)
{
	trace_itimer_state(which, value, expires);
}

/* Both kinds of system calls warn once */
void lupos_itimer_warn_null(bool compat)
{
	if (compat)
		printk_once(KERN_WARNING "%s calls setitimer() with new_value NULL pointer."
			    " Misfeature support will be removed\n",
			    current->comm);
	else
		printk_once(KERN_WARNING "%s calls setitimer() with new_value NULL pointer."
			    " Misfeature support will be removed\n",
			    current->comm);
}

SYSCALL_DEFINE2(getitimer, int, which, struct __kernel_old_itimerval __user *, value)
{
	return lupos_getitimer(which, value, false);
}

SYSCALL_DEFINE3(setitimer, int, which, struct __kernel_old_itimerval __user *, value,
		struct __kernel_old_itimerval __user *, ovalue)
{
	return lupos_setitimer(which, value, ovalue, false);
}

#ifdef __ARCH_WANT_SYS_ALARM
/*
 * For backwards compatibility?  This can be done in libc so Alpha
 * and all newer ports shouldn't need it.
 */
SYSCALL_DEFINE1(alarm, unsigned int, seconds)
{
	return lupos_alarm(seconds);
}
#endif

#ifdef CONFIG_COMPAT
struct old_itimerval32 {
	struct old_timeval32	it_interval;
	struct old_timeval32	it_value;
};

COMPAT_SYSCALL_DEFINE2(getitimer, int, which,
		       struct old_itimerval32 __user *, value)
{
	return lupos_getitimer(which, value, true);
}

COMPAT_SYSCALL_DEFINE3(setitimer, int, which,
		       struct old_itimerval32 __user *, value,
		       struct old_itimerval32 __user *, ovalue)
{
	return lupos_setitimer(which, value, ovalue, true);
}
#endif
