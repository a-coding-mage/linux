// SPDX-License-Identifier: GPL-2.0
/*
 * Native leaves for the Rust spreading of interrupts: the allocator, masks and the warning.
 * The spreading is in kernel/irq/affinity.rs.
 */

#include <linux/build_bug.h>
#include <linux/cpu.h>
#include <linux/cpumask.h>
#include <linux/interrupt.h>
#include <linux/kernel.h>
#include <linux/slab.h>

static_assert(IRQ_AFFINITY_MAX_SETS == 4);

struct irq_affinity_desc *lupos_affinity_alloc(unsigned int nvecs);
void lupos_affinity_set(struct irq_affinity_desc *desc, const struct cpumask *mask);
void lupos_affinity_set_managed(struct irq_affinity_desc *desc);
unsigned int lupos_affinity_possible_cpus(void);
void lupos_affinity_warn_sets(void);

struct irq_affinity_desc *lupos_affinity_alloc(unsigned int nvecs)
{
	return kzalloc_objs(struct irq_affinity_desc, nvecs);
}

/* Without a mask, this is the default one */
void lupos_affinity_set(struct irq_affinity_desc *desc, const struct cpumask *mask)
{
	cpumask_copy(&desc->mask, mask ?: irq_default_affinity);
}

void lupos_affinity_set_managed(struct irq_affinity_desc *desc)
{
	desc->is_managed = 1;
}

unsigned int lupos_affinity_possible_cpus(void)
{
	return cpumask_weight(cpu_possible_mask);
}

void lupos_affinity_warn_sets(void)
{
	WARN_ON_ONCE(1);
}
