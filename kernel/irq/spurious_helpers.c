// SPDX-License-Identifier: GPL-2.0
/*
 * Native leaves for the Rust handling of spurious interrupts: the parameters, locks, the
 * timer and messages. The accounting and the polling are in kernel/irq/spurious.rs.
 */

#include <linux/build_bug.h>
#include <linux/jiffies.h>
#include <linux/irq.h>
#include <linux/module.h>
#include <linux/interrupt.h>
#include <linux/moduleparam.h>
#include <linux/timer.h>

#include "internals.h"

/* The parameters are those of spurious.c. */
#undef MODULE_PARAM_PREFIX
#define MODULE_PARAM_PREFIX "spurious."

static_assert(IRQ_NONE == 0 && IRQ_HANDLED == 1 && IRQ_WAKE_THREAD == 2);
static_assert(sizeof(irqreturn_t) == sizeof(int));
static_assert(_IRQ_PER_CPU == BIT(9) && _IRQ_NESTED_THREAD == BIT(15));
static_assert(_IRQ_IS_POLLED == BIT(18));
static_assert(IRQD_IRQ_DISABLED == BIT(16) && IRQD_IRQ_INPROGRESS == BIT(18));
static_assert(IRQF_SHARED == 0x80 && __IRQF_TIMER == 0x200 && IRQF_IRQPOLL == 0x1000);
static_assert(IRQS_SPURIOUS_DISABLED == 0x2 && IRQS_POLL_INPROGRESS == 0x8);
static_assert(IRQS_PENDING == 0x200);

extern int lupos_irqfixup;
extern const unsigned long lupos_spurious_interval;
int lupos_spurious_cpu(void);
void lupos_spurious_lock(struct irq_desc *desc);
void lupos_spurious_unlock(struct irq_desc *desc);
unsigned long lupos_spurious_lock_irqsave(struct irq_desc *desc);
void lupos_spurious_unlock_irqrestore(struct irq_desc *desc, unsigned long flags);
void lupos_spurious_irqs_off(void);
void lupos_spurious_irqs_on(void);
void lupos_spurious_start_timer(void);
void lupos_spurious_print_event(unsigned int irq, irqreturn_t action_ret, bool bogus);
void lupos_spurious_print_handlers(void);
void lupos_spurious_print_action(const struct irqaction *action);
void lupos_spurious_print_disabling(unsigned int irq);
/* In spurious.rs */
void lupos_spurious_poll(void);

int lupos_irqfixup __read_mostly;

const unsigned long lupos_spurious_interval = HZ / 10;

static void poll_spurious_irqs(struct timer_list *unused)
{
	lupos_spurious_poll();
}
static DEFINE_TIMER(poll_spurious_irq_timer, poll_spurious_irqs);

void lupos_spurious_start_timer(void)
{
	mod_timer(&poll_spurious_irq_timer, jiffies + lupos_spurious_interval);
}

int lupos_spurious_cpu(void)
{
	return smp_processor_id();
}

void lupos_spurious_lock(struct irq_desc *desc)
	__context_unsafe(/* conditional on the caller */)
{
	raw_spin_lock(&desc->lock);
}

void lupos_spurious_unlock(struct irq_desc *desc)
	__context_unsafe(/* conditional on the caller */)
{
	raw_spin_unlock(&desc->lock);
}

unsigned long lupos_spurious_lock_irqsave(struct irq_desc *desc)
	__context_unsafe(/* conditional on the caller */)
{
	unsigned long flags;

	raw_spin_lock_irqsave(&desc->lock, flags);
	return flags;
}

void lupos_spurious_unlock_irqrestore(struct irq_desc *desc, unsigned long flags)
	__context_unsafe(/* conditional on the caller */)
{
	raw_spin_unlock_irqrestore(&desc->lock, flags);
}

void lupos_spurious_irqs_off(void)
{
	local_irq_disable();
}

void lupos_spurious_irqs_on(void)
{
	local_irq_enable();
}

void lupos_spurious_print_event(unsigned int irq, irqreturn_t action_ret, bool bogus)
{
	if (bogus)
		pr_err("irq event %d: bogus return value %x\n", irq, action_ret);
	else
		pr_err("irq %d: nobody cared (try booting with the \"irqpoll\" option)\n", irq);
}

void lupos_spurious_print_handlers(void)
{
	pr_err("handlers:\n");
}

void lupos_spurious_print_action(const struct irqaction *action)
{
	pr_err("[<%p>] %ps", action->handler, action->handler);
	if (action->thread_fn)
		pr_cont(" threaded [<%p>] %ps", action->thread_fn, action->thread_fn);
	pr_cont("\n");
}

void lupos_spurious_print_disabling(unsigned int irq)
{
	pr_emerg("Disabling IRQ #%d\n", irq);
}

bool noirqdebug __read_mostly;

int noirqdebug_setup(char *str)
{
	noirqdebug = 1;
	pr_info("IRQ lockup detection disabled\n");
	return 1;
}
__setup("noirqdebug", noirqdebug_setup);
module_param(noirqdebug, bool, 0644);
MODULE_PARM_DESC(noirqdebug, "Disable irq lockup detection when true");

static int __init irqfixup_setup(char *str)
{
	if (IS_ENABLED(CONFIG_PREEMPT_RT)) {
		pr_warn("irqfixup boot option not supported with PREEMPT_RT\n");
		return 1;
	}
	lupos_irqfixup = 1;
	pr_warn("Misrouted IRQ fixup support enabled.\n");
	pr_warn("This may impact system performance.\n");
	return 1;
}
__setup("irqfixup", irqfixup_setup);
module_param_named(irqfixup, lupos_irqfixup, int, 0644);

static int __init irqpoll_setup(char *str)
{
	if (IS_ENABLED(CONFIG_PREEMPT_RT)) {
		pr_warn("irqpoll boot option not supported with PREEMPT_RT\n");
		return 1;
	}
	lupos_irqfixup = 2;
	pr_warn("Misrouted IRQ fixup and polling support enabled\n");
	pr_warn("This may significantly impact system performance\n");
	return 1;
}
__setup("irqpoll", irqpoll_setup);
