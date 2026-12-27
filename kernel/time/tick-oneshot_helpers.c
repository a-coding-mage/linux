// SPDX-License-Identifier: GPL-2.0
/*
 * Native leaves for the Rust one-shot tick code: per CPU data and messages. The functions are in
 * kernel/time/tick-oneshot.rs.
 */

#include <linux/hrtimer.h>
#include <linux/interrupt.h>
#include <linux/percpu.h>

#include "tick-internal.h"

struct tick_device *lupos_oneshot_device(void);
unsigned int lupos_oneshot_mode(void);
void lupos_oneshot_broadcast_switch(void);
void lupos_oneshot_print_failed(bool present, bool functional, const char *name);

/* Interrupts are disabled. */
struct tick_device *lupos_oneshot_device(void)
{
	return this_cpu_ptr(&tick_cpu_device);
}

unsigned int lupos_oneshot_mode(void)
{
	unsigned long flags;
	unsigned int mode;

	local_irq_save(flags);
	mode = __this_cpu_read(tick_cpu_device.mode);
	local_irq_restore(flags);
	return mode;
}

void lupos_oneshot_broadcast_switch(void)
{
	tick_broadcast_switch_to_oneshot();
}

void lupos_oneshot_print_failed(bool present, bool functional, const char *name)
{
	pr_info("Clockevents: could not switch to one-shot mode:");
	if (!present)
		pr_cont(" no tick device\n");
	else if (!functional)
		pr_cont(" %s is not functional.\n", name);
	else
		pr_cont(" %s does not support one-shot mode.\n", name);
}
