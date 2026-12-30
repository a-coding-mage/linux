// SPDX-License-Identifier: GPL-2.0
/*
 * Native leaves for the Rust tick broadcast code: the lock, the CPU masks, per CPU data and
 * messages. The functions are in kernel/time/tick-broadcast.rs.
 */

#include <linux/build_bug.h>
#include <linux/cpu.h>
#include <linux/hrtimer.h>
#include <linux/interrupt.h>
#include <linux/module.h>
#include <linux/percpu.h>
#include <linux/smp.h>

#include "tick-internal.h"

static_assert(CLOCK_EVT_FEAT_DYNIRQ == 0x20 && CLOCK_EVT_FEAT_PERCPU == 0x40);
static_assert(CLOCK_EVT_FEAT_HRTIMER == 0x80 && HRTIMER_MODE_ABS_PINNED_HARD == 0x0a);
static_assert(TICK_BROADCAST_OFF == 0 && TICK_BROADCAST_ON == 1 && TICK_BROADCAST_FORCE == 2);
static_assert(TICK_BROADCAST_EXIT == 0 && TICK_BROADCAST_ENTER == 1);

static __cacheline_aligned_in_smp DEFINE_RAW_SPINLOCK(tick_broadcast_lock);

/* In the order of the Mask enum in tick-broadcast.rs. */
enum { MASK_PERIODIC, MASK_ON, MASK_TMP, MASK_ONESHOT, MASK_PENDING, MASK_FORCE, NR_MASKS };
static cpumask_var_t broadcast_masks[NR_MASKS] __cpumask_var_read_mostly;

static DEFINE_PER_CPU(struct clock_event_device *, tick_oneshot_wakeup_device);

void lupos_bc_lock(void);
void lupos_bc_unlock(void);
unsigned long lupos_bc_lock_irqsave(void);
void lupos_bc_unlock_irqrestore(unsigned long flags);
void lupos_bc_jiffies_lock(void);
void lupos_bc_jiffies_unlock(void);
struct cpumask *lupos_bc_mask(unsigned int mask);
const struct cpumask *lupos_bc_online_mask(void);
const struct cpumask *lupos_bc_cpumask_of(int cpu);
struct tick_device *lupos_bc_this_device(void);
int lupos_bc_smp_processor_id(void);
struct clock_event_device **lupos_bc_wakeup_device(int cpu);
bool lupos_bc_try_module_get(struct module *module);
void lupos_bc_setup_func(struct clock_event_device *dev);
void lupos_bc_set(int cpu, struct cpumask *mask);
void lupos_bc_clear(int cpu, struct cpumask *mask);
bool lupos_bc_test(int cpu, const struct cpumask *mask);
bool lupos_bc_test_and_set(int cpu, struct cpumask *mask);
bool lupos_bc_test_and_clear(int cpu, struct cpumask *mask);
bool lupos_bc_empty(const struct cpumask *mask);
int lupos_bc_next(int cpu, const struct cpumask *mask);
void lupos_bc_zero(struct cpumask *mask);
void lupos_bc_copy(struct cpumask *to, const struct cpumask *from);
void lupos_bc_and(struct cpumask *to, const struct cpumask *a, const struct cpumask *b);
void lupos_bc_or(struct cpumask *to, const struct cpumask *a, const struct cpumask *b);
bool lupos_bc_subset(const struct cpumask *a, const struct cpumask *b);
bool lupos_bc_equal(const struct cpumask *a, const struct cpumask *b);
int lupos_bc_timer_cpu(const struct hrtimer *timer);

static void err_broadcast(const struct cpumask *mask)
{
	pr_crit_once("Failed to broadcast timer tick. Some CPUs may be unresponsive.\n");
}

/*
 * Called before going idle with interrupts disabled. Checks whether a
 * broadcast event from the other core is about to happen. We detected
 * that in tick_broadcast_oneshot_control(). The callsite can use this
 * to avoid a deep idle transition as we are about to get the
 * broadcast IPI right away.
 */
noinstr int tick_check_broadcast_expired(void)
{
#ifdef _ASM_GENERIC_BITOPS_INSTRUMENTED_NON_ATOMIC_H
	return arch_test_bit(smp_processor_id(), cpumask_bits(broadcast_masks[MASK_FORCE]));
#else
	return cpumask_test_cpu(smp_processor_id(), broadcast_masks[MASK_FORCE]);
#endif
}

void __init tick_broadcast_init(void)
{
	int i;

	for (i = 0; i < NR_MASKS; i++)
		zalloc_cpumask_var(&broadcast_masks[i], GFP_NOWAIT);
}

void lupos_bc_lock(void)
{
	raw_spin_lock(&tick_broadcast_lock);
}

void lupos_bc_unlock(void)
{
	raw_spin_unlock(&tick_broadcast_lock);
}

unsigned long lupos_bc_lock_irqsave(void)
{
	unsigned long flags;

	raw_spin_lock_irqsave(&tick_broadcast_lock, flags);
	return flags;
}

void lupos_bc_unlock_irqrestore(unsigned long flags)
{
	raw_spin_unlock_irqrestore(&tick_broadcast_lock, flags);
}

void lupos_bc_jiffies_lock(void)
{
	raw_spin_lock(&jiffies_lock);
}

void lupos_bc_jiffies_unlock(void)
{
	raw_spin_unlock(&jiffies_lock);
}

struct cpumask *lupos_bc_mask(unsigned int mask)
{
	return broadcast_masks[mask];
}

const struct cpumask *lupos_bc_online_mask(void)
{
	return cpu_online_mask;
}

const struct cpumask *lupos_bc_cpumask_of(int cpu)
{
	return cpumask_of(cpu);
}

struct tick_device *lupos_bc_this_device(void)
{
	return this_cpu_ptr(&tick_cpu_device);
}

int lupos_bc_smp_processor_id(void)
{
	return smp_processor_id();
}

struct clock_event_device **lupos_bc_wakeup_device(int cpu)
{
	return &per_cpu(tick_oneshot_wakeup_device, cpu);
}

bool lupos_bc_try_module_get(struct module *module)
{
	return try_module_get(module);
}

void lupos_bc_setup_func(struct clock_event_device *dev)
{
	if (!dev->broadcast)
		dev->broadcast = tick_broadcast;
	if (!dev->broadcast) {
		pr_warn_once("%s depends on broadcast, but no broadcast function available\n",
			     dev->name);
		dev->broadcast = err_broadcast;
	}
}

void lupos_bc_set(int cpu, struct cpumask *mask)
{
	cpumask_set_cpu(cpu, mask);
}

void lupos_bc_clear(int cpu, struct cpumask *mask)
{
	cpumask_clear_cpu(cpu, mask);
}

bool lupos_bc_test(int cpu, const struct cpumask *mask)
{
	return cpumask_test_cpu(cpu, mask);
}

bool lupos_bc_test_and_set(int cpu, struct cpumask *mask)
{
	return cpumask_test_and_set_cpu(cpu, mask);
}

bool lupos_bc_test_and_clear(int cpu, struct cpumask *mask)
{
	return cpumask_test_and_clear_cpu(cpu, mask);
}

bool lupos_bc_empty(const struct cpumask *mask)
{
	return cpumask_empty(mask);
}

int lupos_bc_next(int cpu, const struct cpumask *mask)
{
	unsigned int next = cpumask_next(cpu, mask);

	return next < nr_cpu_ids ? next : -1;
}

void lupos_bc_zero(struct cpumask *mask)
{
	cpumask_clear(mask);
}

void lupos_bc_copy(struct cpumask *to, const struct cpumask *from)
{
	cpumask_copy(to, from);
}

void lupos_bc_and(struct cpumask *to, const struct cpumask *a, const struct cpumask *b)
{
	cpumask_and(to, a, b);
}

void lupos_bc_or(struct cpumask *to, const struct cpumask *a, const struct cpumask *b)
{
	cpumask_or(to, a, b);
}

bool lupos_bc_subset(const struct cpumask *a, const struct cpumask *b)
{
	return cpumask_subset(a, b);
}

bool lupos_bc_equal(const struct cpumask *a, const struct cpumask *b)
{
	return cpumask_equal(a, b);
}

/* The CPU that a started timer is on. */
int lupos_bc_timer_cpu(const struct hrtimer *timer)
{
	return timer->base->cpu_base->cpu;
}
