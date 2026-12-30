// SPDX-License-Identifier: GPL-2.0
/*
 * Native leaves for the Rust tick that stops when a CPU is idle: per CPU data, locks, boot
 * parameters, messages, trace points and inline functions. The functions are in
 * kernel/time/tick-sched.rs.
 */

#include <linux/bottom_half.h>
#include <linux/build_bug.h>
#include <linux/context_tracking.h>
#include <linux/cpu.h>
#include <linux/hrtimer.h>
#include <linux/interrupt.h>
#include <linux/irq_work.h>
#include <linux/kernel_stat.h>
#include <linux/memblock.h>
#include <linux/module.h>
#include <linux/nmi.h>
#include <linux/percpu.h>
#include <linux/profile.h>
#include <linux/rcupdate.h>
#include <linux/sched/clock.h>
#include <linux/sched/isolation.h>
#include <linux/sched/signal.h>

#include <asm/irq_regs.h>

#include "tick-internal.h"

#include <trace/events/timer.h>

static_assert(TS_FLAG_INIDLE == 1 && TS_FLAG_STOPPED == 2 && TS_FLAG_IDLE_ACTIVE == 4);
static_assert(TS_FLAG_DO_TIMER_LAST == 8 && TS_FLAG_NOHZ == 16 && TS_FLAG_HIGHRES == 32);
static_assert(TICK_DO_TIMER_NONE == -1 && CLOCK_MONOTONIC == 1 && CPU_PROFILING == 1);
static_assert(HRTIMER_MODE_ABS_HARD == 0x08 && HRTIMER_MODE_ABS_PINNED_HARD == 0x0a);
static_assert(SOFTIRQ_HOTPLUG_SAFE_MASK == 0x322 && TIMER_SOFTIRQ == 1);
static_assert(TICK_DEP_MASK_NONE == 0 && TICK_DEP_BIT_POSIX_TIMER == 0 && TICK_DEP_BIT_MAX == 5);

/*
 * Per-CPU nohz control structure
 */
static DEFINE_PER_CPU(struct tick_sched, tick_cpu_sched);

/*
 * NO HZ enabled ?
 */
bool tick_nohz_enabled __read_mostly = true;

/* Whether the ticks of the CPUs are spread out. */
extern int lupos_ts_skew_tick;
int lupos_ts_skew_tick __read_mostly;

struct tick_sched *lupos_ts_this(void);
struct clock_event_device *lupos_ts_this_event_device(void);
int lupos_ts_smp_processor_id(void);
int lupos_ts_next_possible(int cpu);
unsigned int lupos_ts_num_possible(void);
bool lupos_ts_cpu_online(int cpu);
bool lupos_ts_cpu_active(int cpu);
void lupos_ts_jiffies_lock(void);
void lupos_ts_jiffies_unlock(void);
void lupos_ts_jiffies_write_begin(void);
void lupos_ts_jiffies_write_end(void);
unsigned int lupos_ts_jiffies_read_begin(void);
bool lupos_ts_jiffies_read_retry(unsigned int seq);
void lupos_ts_irq_disable(void);
void lupos_ts_irq_enable(void);
unsigned long lupos_ts_irq_save(void);
void lupos_ts_irq_restore(unsigned long flags);
struct pt_regs *lupos_ts_irq_regs(void);
void lupos_ts_account(struct pt_regs *regs);
void lupos_ts_touch_watchdog(void);
void lupos_ts_clock_sleep(void);
void lupos_ts_clock_wakeup(void);
bool lupos_ts_need_resched(void);
bool lupos_ts_needs_cpu(void);
unsigned int lupos_ts_softirq_pending(void);
unsigned int lupos_ts_timers_pending(void);
bool lupos_ts_bh_blocked(void);
void lupos_ts_print_softirq(unsigned int pending);
void lupos_ts_warn_event(u64 base, ktime_t next_tick, ktime_t next_event,
			 const struct hrtimer *timer);
void lupos_ts_trace_stop(int success, int dependency);
#ifdef CONFIG_PROVE_LOCKING
void lupos_ts_assert_irqs(bool enabled);
#endif
#ifdef CONFIG_NO_HZ_FULL
bool lupos_ts_full_enabled(void);
bool lupos_ts_full_cpu(int cpu);
int lupos_ts_next_full_online(int cpu);
void lupos_ts_kick_func(struct irq_work *work);	/* In tick-sched.rs. */
void lupos_ts_kick_this(void);
void lupos_ts_kick(int cpu);
bool lupos_ts_in_hardirq(void);
bool lupos_ts_in_nmi(void);
void lupos_ts_preempt_disable(void);
void lupos_ts_preempt_enable(void);
struct task_struct *lupos_ts_current(void);
int lupos_ts_task_cpu(struct task_struct *task);
int lupos_ts_fetch_or(int bits, atomic_t *mask);
void lupos_ts_andnot(int bits, atomic_t *mask);
bool lupos_ts_trace_enabled(void);
#ifdef CONFIG_LOCKDEP
void lupos_ts_assert_siglock(struct task_struct *task);
#endif
bool lupos_ts_irq_work_works(void);
void lupos_ts_no_irq_work(void);
bool lupos_ts_clear_cpu(int cpu);
int lupos_ts_cpu_down(unsigned int cpu);	/* In tick-sched.rs. */
int lupos_ts_start_full(void);
#endif

struct tick_sched *tick_get_tick_sched(int cpu)
{
	return &per_cpu(tick_cpu_sched, cpu);
}

struct tick_sched *lupos_ts_this(void)
{
	return this_cpu_ptr(&tick_cpu_sched);
}

struct clock_event_device *lupos_ts_this_event_device(void)
{
	return __this_cpu_read(tick_cpu_device.evtdev);
}

int lupos_ts_smp_processor_id(void)
{
	return smp_processor_id();
}

int lupos_ts_next_possible(int cpu)
{
	cpu = cpumask_next(cpu, cpu_possible_mask);
	return cpu < nr_cpu_ids ? cpu : -1;
}

unsigned int lupos_ts_num_possible(void)
{
	return num_possible_cpus();
}

bool lupos_ts_cpu_online(int cpu)
{
	return cpu_online(cpu);
}

bool lupos_ts_cpu_active(int cpu)
{
	return cpu_active(cpu);
}

void lupos_ts_jiffies_lock(void)
{
	raw_spin_lock(&jiffies_lock);
}

void lupos_ts_jiffies_unlock(void)
{
	raw_spin_unlock(&jiffies_lock);
}

void lupos_ts_jiffies_write_begin(void)
{
	write_seqcount_begin(&jiffies_seq);
}

void lupos_ts_jiffies_write_end(void)
{
	write_seqcount_end(&jiffies_seq);
}

unsigned int lupos_ts_jiffies_read_begin(void)
{
	return read_seqcount_begin(&jiffies_seq);
}

bool lupos_ts_jiffies_read_retry(unsigned int seq)
{
	return read_seqcount_retry(&jiffies_seq, seq);
}

void lupos_ts_irq_disable(void)
{
	local_irq_disable();
}

void lupos_ts_irq_enable(void)
{
	local_irq_enable();
}

unsigned long lupos_ts_irq_save(void)
{
	unsigned long flags;

	local_irq_save(flags);
	return flags;
}

void lupos_ts_irq_restore(unsigned long flags)
{
	local_irq_restore(flags);
}

struct pt_regs *lupos_ts_irq_regs(void)
{
	return get_irq_regs();
}

void lupos_ts_account(struct pt_regs *regs)
{
	update_process_times(user_mode(regs));
	profile_tick(CPU_PROFILING);
}

void lupos_ts_touch_watchdog(void)
{
	touch_softlockup_watchdog_sched();
}

void lupos_ts_clock_sleep(void)
{
	sched_clock_idle_sleep_event();
}

void lupos_ts_clock_wakeup(void)
{
	sched_clock_idle_wakeup_event();
}

bool lupos_ts_need_resched(void)
{
	return need_resched();
}

/* Whether RCU or irq_work requests the periodic tick. */
bool lupos_ts_needs_cpu(void)
{
	return rcu_needs_cpu() || irq_work_needs_cpu();
}

unsigned int lupos_ts_softirq_pending(void)
{
	return local_softirq_pending();
}

unsigned int lupos_ts_timers_pending(void)
{
	return local_timers_pending();
}

bool lupos_ts_bh_blocked(void)
{
	return local_bh_blocked();
}

void lupos_ts_print_softirq(unsigned int pending)
{
	pr_warn("NOHZ tick-stop error: local softirq work is pending, handler #%02x!!!\n",
		pending);
}

void lupos_ts_warn_event(u64 base, ktime_t next_tick, ktime_t next_event,
			 const struct hrtimer *timer)
{
	WARN_ONCE(1, "basemono: %llu ts->next_tick: %llu dev->next_event: %llu "
		  "timer->active: %d timer->expires: %llu\n", base, next_tick,
		  next_event, hrtimer_active(timer), hrtimer_get_expires(timer));
}

void lupos_ts_trace_stop(int success, int dependency)
{
	trace_tick_stop(success, dependency);
}

#ifdef CONFIG_PROVE_LOCKING
void lupos_ts_assert_irqs(bool enabled)
{
	if (enabled)
		lockdep_assert_irqs_enabled();
	else
		lockdep_assert_irqs_disabled();
}
#endif

#ifdef CONFIG_NO_HZ_FULL
cpumask_var_t tick_nohz_full_mask;
EXPORT_SYMBOL_GPL(tick_nohz_full_mask);
bool tick_nohz_full_running;
EXPORT_SYMBOL_GPL(tick_nohz_full_running);

static DEFINE_PER_CPU(struct irq_work, nohz_full_kick_work) =
	IRQ_WORK_INIT_HARD(lupos_ts_kick_func);

bool lupos_ts_full_enabled(void)
{
	return tick_nohz_full_enabled();
}

bool lupos_ts_full_cpu(int cpu)
{
	return tick_nohz_full_cpu(cpu);
}

int lupos_ts_next_full_online(int cpu)
{
	cpu = cpumask_next_and(cpu, tick_nohz_full_mask, cpu_online_mask);
	return cpu < nr_cpu_ids ? cpu : -1;
}

void lupos_ts_kick_this(void)
{
	irq_work_queue(this_cpu_ptr(&nohz_full_kick_work));
}

void lupos_ts_kick(int cpu)
{
	irq_work_queue_on(&per_cpu(nohz_full_kick_work, cpu), cpu);
}

bool lupos_ts_in_hardirq(void)
{
	return in_hardirq();
}

bool lupos_ts_in_nmi(void)
{
	return in_nmi();
}

void lupos_ts_preempt_disable(void)
{
	preempt_disable();
}

void lupos_ts_preempt_enable(void)
{
	preempt_enable();
}

struct task_struct *lupos_ts_current(void)
{
	return current;
}

int lupos_ts_task_cpu(struct task_struct *task)
{
	return task_cpu(task);
}

int lupos_ts_fetch_or(int bits, atomic_t *mask)
{
	return atomic_fetch_or(bits, mask);
}

void lupos_ts_andnot(int bits, atomic_t *mask)
{
	atomic_andnot(bits, mask);
}

bool lupos_ts_trace_enabled(void)
{
	return tracepoint_enabled(tick_stop);
}

#ifdef CONFIG_LOCKDEP
void lupos_ts_assert_siglock(struct task_struct *task)
{
	lockdep_assert_held(&task->sighand->siglock);
}
#endif

/* Get the boot-time nohz CPU list from the kernel parameters. */
void __init tick_nohz_full_setup(cpumask_var_t cpumask)
{
	alloc_bootmem_cpumask_var(&tick_nohz_full_mask);
	cpumask_copy(tick_nohz_full_mask, cpumask);
	tick_nohz_full_running = true;
}

bool __init lupos_ts_irq_work_works(void)
{
	return arch_irq_work_has_interrupt();
}

void __init lupos_ts_no_irq_work(void)
{
	pr_warn("NO_HZ: Can't run full dynticks because arch doesn't support IRQ work self-IPIs\n");
	cpumask_clear(tick_nohz_full_mask);
}

/* Give this CPU its tick back. Returns whether no other full dynticks CPU is left. */
bool __init lupos_ts_clear_cpu(int cpu)
{
	if (!cpumask_test_cpu(cpu, tick_nohz_full_mask))
		return false;

	pr_warn("NO_HZ: Clearing %d from nohz_full range for timekeeping\n", cpu);
	cpumask_clear_cpu(cpu, tick_nohz_full_mask);
	housekeeping_set_cpu(cpu, HK_TYPE_KERNEL_NOISE);
	return cpumask_empty(tick_nohz_full_mask);
}

int __init lupos_ts_start_full(void)
{
	int cpu, ret;

	for_each_cpu(cpu, tick_nohz_full_mask)
		ct_cpu_track_user(cpu);

	ret = cpuhp_setup_state_nocalls(CPUHP_AP_ONLINE_DYN,
					"kernel/nohz:predown", NULL,
					lupos_ts_cpu_down);
	pr_info("NO_HZ: Full dynticks CPUs: %*pbl.\n",
		cpumask_pr_args(tick_nohz_full_mask));
	return ret;
}
#endif /* CONFIG_NO_HZ_FULL */

/*
 * Enable / Disable tickless mode
 */
static int __init setup_tick_nohz(char *str)
{
	return (kstrtobool(str, &tick_nohz_enabled) == 0);
}

__setup("nohz=", setup_tick_nohz);

static int __init skew_tick(char *str)
{
	get_option(&str, &lupos_ts_skew_tick);

	return 0;
}
early_param("skew_tick", skew_tick);
