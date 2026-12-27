// SPDX-License-Identifier: GPL-2.0
/*
 * Native leaves for the Rust resending of interrupts: the lock of the list and the tasklet.
 * The list and the decisions are in kernel/irq/resend.rs.
 */

#include <linux/build_bug.h>
#include <linux/irq.h>
#include <linux/module.h>
#include <linux/random.h>
#include <linux/interrupt.h>

/* internals.h hides these */
static_assert(IRQ_LEVEL == BIT(8) && IRQ_NESTED_THREAD == BIT(15));

#include "internals.h"

static_assert(IRQD_HANDLE_ENFORCE_IRQCTX == BIT(27) && IRQD_ACTIVATED == BIT(9));
static_assert(IRQS_REPLAY == 0x40 && IRQS_PENDING == 0x200 && IRQS_NMI == 0x2000);
static_assert(IRQCHIP_STATE_PENDING == 0);

void lupos_irq_resend_lock(void);
void lupos_irq_resend_unlock(void);
void lupos_irq_resend_schedule(void);
/* In resend.rs */
void lupos_irq_resend_run(void);

static DEFINE_RAW_SPINLOCK(irq_resend_lock);

void lupos_irq_resend_lock(void)
	__context_unsafe(/* conditional on the caller */)
{
	raw_spin_lock(&irq_resend_lock);
}

void lupos_irq_resend_unlock(void)
	__context_unsafe(/* conditional on the caller */)
{
	raw_spin_unlock(&irq_resend_lock);
}

static void resend_irqs(struct tasklet_struct *unused)
{
	guard(raw_spinlock_irq)(&irq_resend_lock);
	lupos_irq_resend_run();
}

/* Tasklet to handle resend: */
static DECLARE_TASKLET(resend_tasklet, resend_irqs);

void lupos_irq_resend_schedule(void)
{
	tasklet_schedule(&resend_tasklet);
}
