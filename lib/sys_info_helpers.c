// SPDX-License-Identifier: GPL-2.0-only
/*
 * Native leaves for the Rust system information: the reports, and the sysctl
 * table. The functions are in lib/sys_info.rs.
 */
#include <linux/build_bug.h>
#include <linux/console.h>
#include <linux/ftrace.h>
#include <linux/kernel.h>
#include <linux/mm.h>
#include <linux/nmi.h>
#include <linux/sched/debug.h>
#include <linux/slab.h>
#include <linux/stddef.h>
#include <linux/sysctl.h>

#include <linux/sys_info.h>

extern unsigned long lupos_kernel_si_mask;
void lupos_sys_info_tasks(void);
void lupos_sys_info_mem(void);
void lupos_sys_info_timers(void);
void lupos_sys_info_locks(void);
void lupos_sys_info_ftrace(void);
void lupos_sys_info_all_bt(void);
void lupos_sys_info_blocked_tasks(void);
void *lupos_sys_info_alloc(size_t size);

static_assert(SYS_INFO_TASKS == 1 << 0 && SYS_INFO_MEM == 1 << 1);
static_assert(SYS_INFO_TIMERS == 1 << 2 && SYS_INFO_LOCKS == 1 << 3);
static_assert(SYS_INFO_FTRACE == 1 << 4);
static_assert(SYS_INFO_PANIC_CONSOLE_REPLAY == 1 << 5);
static_assert(SYS_INFO_ALL_BT == 1 << 6 && SYS_INFO_BLOCKED_TASKS == 1 << 7);
static_assert(offsetof(struct ctl_table, data) == 8);
static_assert(offsetof(struct ctl_table, maxlen) == 16);
static_assert(offsetof(struct ctl_table, mode) == 20);
static_assert(offsetof(struct ctl_table, proc_handler) == 24);
static_assert(sizeof(struct ctl_table) == 56);

void lupos_sys_info_tasks(void)
{
	show_state();
}

void lupos_sys_info_mem(void)
{
	show_mem();
}

void lupos_sys_info_timers(void)
{
	sysrq_timer_list_show();
}

void lupos_sys_info_locks(void)
{
	debug_show_all_locks();
}

void lupos_sys_info_ftrace(void)
{
	ftrace_dump(DUMP_ALL);
}

void lupos_sys_info_all_bt(void)
{
	trigger_all_cpu_backtrace();
}

void lupos_sys_info_blocked_tasks(void)
{
	show_state_filter(TASK_UNINTERRUPTIBLE);
}

#ifdef CONFIG_SYSCTL
void *lupos_sys_info_alloc(size_t size)
{
	return kzalloc(size, GFP_KERNEL);
}

static const struct ctl_table sys_info_sysctls[] = {
	{
		.procname	= "kernel_sys_info",
		.data		= &lupos_kernel_si_mask,
		.maxlen         = sizeof(lupos_kernel_si_mask),
		.mode		= 0644,
		.proc_handler	= sysctl_sys_info_handler,
	},
};

static int __init sys_info_sysctl_init(void)
{
	register_sysctl_init("kernel", sys_info_sysctls);
	return 0;
}
subsys_initcall(sys_info_sysctl_init);
#endif
