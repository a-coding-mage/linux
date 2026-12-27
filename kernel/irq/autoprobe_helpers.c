// SPDX-License-Identifier: GPL-2.0
/*
 * Native leaves for the Rust interrupt autodetection: the mutex and the lock of a
 * descriptor. The scans are in kernel/irq/autoprobe.rs.
 */

#include <linux/build_bug.h>
#include <linux/irq.h>
#include <linux/mutex.h>

#include "internals.h"

static_assert(_IRQ_NOPROBE == BIT(10) && IRQ_TYPE_PROBE == 0x10);
static_assert(IRQS_AUTODETECT == 0x1 && IRQS_WAITING == 0x80 && IRQS_PENDING == 0x200);
static_assert(!IRQ_NORESEND);

void lupos_irq_probe_begin(void);
void lupos_irq_probe_end(void);
void lupos_irq_probe_lock(struct irq_desc *desc);
void lupos_irq_probe_unlock(struct irq_desc *desc);

static DEFINE_MUTEX(probing_active);

void lupos_irq_probe_begin(void)
	__context_unsafe(/* released by lupos_irq_probe_end() */)
{
	mutex_lock(&probing_active);
}

void lupos_irq_probe_end(void)
	__context_unsafe(/* acquired by lupos_irq_probe_begin() */)
{
	mutex_unlock(&probing_active);
}

void lupos_irq_probe_lock(struct irq_desc *desc)
	__context_unsafe(/* conditional on the caller */)
{
	raw_spin_lock_irq(&desc->lock);
}

void lupos_irq_probe_unlock(struct irq_desc *desc)
	__context_unsafe(/* conditional on the caller */)
{
	raw_spin_unlock_irq(&desc->lock);
}
