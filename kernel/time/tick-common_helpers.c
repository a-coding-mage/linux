// SPDX-License-Identifier: GPL-2.0
/*
 * Native leaves for the Rust periodic tick code: the tick devices, locks, macros and inline
 * functions. The functions are in kernel/time/tick-common.rs.
 */

#include <linux/build_bug.h>
#include <linux/cpu.h>
#include <linux/hrtimer.h>
#include <linux/interrupt.h>
#include <linux/kernel.h>
#include <linux/module.h>
#include <linux/nmi.h>
#include <linux/percpu.h>
#include <linux/profile.h>
#include <linux/sched.h>
#include <trace/events/power.h>

#include <asm/irq_regs.h>

#include "tick-internal.h"

static_assert(TICK_DO_TIMER_NONE == -1 && TICK_DO_TIMER_BOOT == -2 && CPU_PROFILING == 1);
static_assert(SYSTEM_RUNNING == 3 && SYSTEM_SUSPEND == 7 && sizeof(system_state) == 4);
static_assert(sizeof(enum tick_broadcast_state) == 4);

/*
 * Tick devices
 */
DEFINE_PER_CPU(struct tick_device, tick_cpu_device);

struct tick_device *lupos_tick_this_device(void);
struct tick_device *lupos_tick_device(int cpu);
int lupos_tick_smp_processor_id(void);
void lupos_tick_jiffies_lock(void);
void lupos_tick_jiffies_unlock(void);
unsigned int lupos_tick_read_begin(void);
bool lupos_tick_read_retry(unsigned int seq);
int lupos_tick_user_mode(void);
const struct cpumask *lupos_tick_cpumask_of(int cpu);
bool lupos_tick_cpumask_equal(const struct cpumask *a, const struct cpumask *b);
bool lupos_tick_cpumask_test(int cpu, const struct cpumask *mask);
bool lupos_tick_try_module_get(struct module *module);
bool lupos_tick_oneshot_available(void);
bool lupos_tick_oneshot_active(void);
int lupos_tick_oneshot_control(unsigned int state);
void lupos_tick_set_handler(struct clock_event_device *dev, int broadcast);
bool lupos_tick_uses_broadcast(struct clock_event_device *dev, int cpu);
bool lupos_tick_is_broadcast(struct clock_event_device *dev);
void lupos_tick_install_broadcast(struct clock_event_device *dev, int cpu);
void lupos_tick_suspend_broadcast(void);
void lupos_tick_resume_broadcast(void);
bool lupos_tick_resume_check_broadcast(void);
#ifdef CONFIG_NO_HZ_FULL
bool lupos_tick_nohz_full_cpu(int cpu);
#endif
#ifdef CONFIG_HOTPLUG_CPU
int lupos_tick_first_online(void);
void lupos_tick_sched_timer_dying(unsigned int cpu);
#endif
#ifdef CONFIG_SUSPEND
void lupos_tick_sched_clock_suspend(void);
void lupos_tick_sched_clock_resume(void);
void lupos_tick_freeze_lock(void);
void lupos_tick_freeze_unlock(void);
void lupos_tick_freeze_map_acquire(void);
void lupos_tick_freeze_map_release(void);
unsigned int lupos_tick_num_online(void);
void lupos_tick_trace_freeze(bool start);
void lupos_tick_touch_watchdog(void);
#endif

struct tick_device *lupos_tick_this_device(void)
{
	return this_cpu_ptr(&tick_cpu_device);
}

struct tick_device *lupos_tick_device(int cpu)
{
	return &per_cpu(tick_cpu_device, cpu);
}

int lupos_tick_smp_processor_id(void)
{
	return smp_processor_id();
}

void lupos_tick_jiffies_lock(void)
{
	raw_spin_lock(&jiffies_lock);
	write_seqcount_begin(&jiffies_seq);
}

void lupos_tick_jiffies_unlock(void)
{
	write_seqcount_end(&jiffies_seq);
	raw_spin_unlock(&jiffies_lock);
}

unsigned int lupos_tick_read_begin(void)
{
	return read_seqcount_begin(&jiffies_seq);
}

bool lupos_tick_read_retry(unsigned int seq)
{
	return read_seqcount_retry(&jiffies_seq, seq);
}

int lupos_tick_user_mode(void)
{
	return user_mode(get_irq_regs());
}

const struct cpumask *lupos_tick_cpumask_of(int cpu)
{
	return cpumask_of(cpu);
}

bool lupos_tick_cpumask_equal(const struct cpumask *a, const struct cpumask *b)
{
	return cpumask_equal(a, b);
}

bool lupos_tick_cpumask_test(int cpu, const struct cpumask *mask)
{
	return cpumask_test_cpu(cpu, mask);
}

bool lupos_tick_try_module_get(struct module *module)
{
	return try_module_get(module);
}

bool lupos_tick_oneshot_available(void)
{
	return tick_broadcast_oneshot_available();
}

bool lupos_tick_oneshot_active(void)
{
	return tick_broadcast_oneshot_active();
}

int lupos_tick_oneshot_control(unsigned int state)
{
	return __tick_broadcast_oneshot_control(state);
}

void lupos_tick_set_handler(struct clock_event_device *dev, int broadcast)
{
	tick_set_periodic_handler(dev, broadcast);
}

bool lupos_tick_uses_broadcast(struct clock_event_device *dev, int cpu)
{
	return tick_device_uses_broadcast(dev, cpu);
}

bool lupos_tick_is_broadcast(struct clock_event_device *dev)
{
	return tick_is_broadcast_device(dev);
}

void lupos_tick_install_broadcast(struct clock_event_device *dev, int cpu)
{
	tick_install_broadcast_device(dev, cpu);
}

void lupos_tick_suspend_broadcast(void)
{
	tick_suspend_broadcast();
}

void lupos_tick_resume_broadcast(void)
{
	tick_resume_broadcast();
}

bool lupos_tick_resume_check_broadcast(void)
{
	return tick_resume_check_broadcast();
}

#ifdef CONFIG_NO_HZ_FULL

bool lupos_tick_nohz_full_cpu(int cpu)
{
	return tick_nohz_full_cpu(cpu);
}
#endif

#ifdef CONFIG_HOTPLUG_CPU

int lupos_tick_first_online(void)
{
	return cpumask_first(cpu_online_mask);
}

void lupos_tick_sched_timer_dying(unsigned int cpu)
{
	tick_sched_timer_dying(cpu);
}
#endif

#ifdef CONFIG_SUSPEND
static DEFINE_RAW_SPINLOCK(tick_freeze_lock);
static DEFINE_WAIT_OVERRIDE_MAP(tick_freeze_map, LD_WAIT_SLEEP);

void lupos_tick_sched_clock_suspend(void)
{
	sched_clock_suspend();
}

void lupos_tick_sched_clock_resume(void)
{
	sched_clock_resume();
}

void lupos_tick_freeze_lock(void)
{
	raw_spin_lock(&tick_freeze_lock);
}

void lupos_tick_freeze_unlock(void)
{
	raw_spin_unlock(&tick_freeze_lock);
}

void lupos_tick_freeze_map_acquire(void)
{
	lock_map_acquire_try(&tick_freeze_map);
}

void lupos_tick_freeze_map_release(void)
{
	lock_map_release(&tick_freeze_map);
}

unsigned int lupos_tick_num_online(void)
{
	return num_online_cpus();
}

void lupos_tick_trace_freeze(bool start)
{
	trace_suspend_resume(TPS("timekeeping_freeze"), smp_processor_id(), start);
}

void lupos_tick_touch_watchdog(void)
{
	touch_softlockup_watchdog();
}
#endif
