// SPDX-License-Identifier: GPL-2.0-or-later
/*
 * Native leaves for the Rust owner of printk_safe.c: the counters, context
 * checks and configured printk macros. The decisions live in printk_safe.rs.
 */
#include <linux/preempt.h>
#include <linux/kdb.h>
#include <linux/smp.h>
#include <linux/cpumask.h>
#include <linux/printk.h>
#include <linux/kprobes.h>

#include "internal.h"

void lupos_printk_force_console_add(int delta);
int lupos_printk_force_console_read(void);
void lupos_printk_context_inc(void);
void lupos_printk_context_dec(void);
int lupos_printk_context_read(void);
void lupos_printk_cant_migrate(void);
bool lupos_printk_force_legacy_kthread(void);
bool lupos_printk_in_nmi(void);
bool lupos_printk_is_cpu_sync_owner(void);

/* Context where printk messages are never suppressed */
static atomic_t force_con;

void lupos_printk_force_console_add(int delta)
{
	atomic_add(delta, &force_con);
}

int lupos_printk_force_console_read(void)
{
	return atomic_read(&force_con);
}

static DEFINE_PER_CPU(int, printk_context);

void lupos_printk_context_inc(void)
{
	this_cpu_inc(printk_context);
}

void lupos_printk_context_dec(void)
{
	this_cpu_dec(printk_context);
}

int lupos_printk_context_read(void)
{
	return this_cpu_read(printk_context);
}

void lupos_printk_cant_migrate(void)
{
	cant_migrate();
}

bool lupos_printk_force_legacy_kthread(void)
{
	return force_legacy_kthread();
}

bool lupos_printk_in_nmi(void)
{
	return in_nmi();
}

bool lupos_printk_is_cpu_sync_owner(void)
{
	return is_printk_cpu_sync_owner();
}

#ifdef CONFIG_KGDB_KDB
bool lupos_printk_kdb_trapped(void);
int lupos_printk_vkdb(const char *fmt, va_list args) __printf(1, 0);

bool lupos_printk_kdb_trapped(void)
{
	return unlikely(kdb_trap_printk && kdb_printf_cpu < 0);
}

int lupos_printk_vkdb(const char *fmt, va_list args)
{
	return vkdb_printf(KDB_MSGSRC_PRINTK, fmt, args);
}
#endif
