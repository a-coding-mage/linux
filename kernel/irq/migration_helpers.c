// SPDX-License-Identifier: GPL-2.0
/*
 * Native leaves for the Rust pending moves of interrupts: masks, the affinity and the
 * checks. The moves are in kernel/irq/migration.rs.
 */

#include <linux/build_bug.h>
#include <linux/irq.h>
#include <linux/interrupt.h>

#include "internals.h"

static_assert(IRQD_SETAFFINITY_PENDING == BIT(8) && IRQD_PER_CPU == BIT(11));
static_assert(IRQD_IRQ_DISABLED == BIT(16) && IRQD_IRQ_MASKED == BIT(17));
static_assert(IRQCHIP_MOVE_DEFERRED == BIT(12));

bool lupos_irq_pending_online(struct irq_desc *desc);
bool lupos_irq_pending_empty(struct irq_desc *desc);
void lupos_irq_pending_clear(struct irq_desc *desc);
int lupos_irq_set_pending_affinity(struct irq_data *data, struct irq_desc *desc);
void lupos_irq_assert_locked(struct irq_desc *desc);
void lupos_irq_warn_per_cpu(void);

bool lupos_irq_pending_online(struct irq_desc *desc)
{
	return cpumask_intersects(desc->pending_mask, cpu_online_mask);
}

bool lupos_irq_pending_empty(struct irq_desc *desc)
{
	return cpumask_empty(desc->pending_mask);
}

void lupos_irq_pending_clear(struct irq_desc *desc)
{
	cpumask_clear(desc->pending_mask);
}

int lupos_irq_set_pending_affinity(struct irq_data *data, struct irq_desc *desc)
{
	return irq_do_set_affinity(data, desc->pending_mask, false);
}

void lupos_irq_assert_locked(struct irq_desc *desc)
{
	assert_raw_spin_locked(&desc->lock);
}

void lupos_irq_warn_per_cpu(void)
{
	WARN_ON(1);
}
