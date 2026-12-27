// SPDX-License-Identifier: GPL-2.0-or-later
/*
 * Native leaves for the Rust exception tables: the mutex and the flag for the build, the
 * message, and what may be off in the configuration. The search is in kernel/extable.rs.
 */

#include <linux/build_bug.h>
#include <linux/extable.h>
#include <linux/filter.h>
#include <linux/ftrace.h>
#include <linux/init.h>
#include <linux/kernel.h>
#include <linux/kprobes.h>
#include <linux/memory.h>
#include <linux/module.h>
#include <linux/mutex.h>

static_assert(SYSTEM_FREEING_INITMEM == 2);
#ifdef CONFIG_HAVE_FUNCTION_DESCRIPTORS
#error "Function pointers must be addresses"
#endif

void lupos_extable_print_sorting(void);
const struct exception_table_entry *lupos_extable_search_module(unsigned long addr);
const struct exception_table_entry *lupos_extable_search_bpf(unsigned long addr);
bool lupos_extable_module_text(unsigned long addr);
bool lupos_extable_ftrace_trampoline(unsigned long addr);
bool lupos_extable_kprobe_slot(unsigned long addr);
bool lupos_extable_bpf_text(unsigned long addr);

/*
 * mutex protecting text section modification (dynamic code patching).
 * some users need to sleep (allocating memory...) while they hold this lock.
 *
 * Note: Also protects SMP-alternatives modification on x86.
 *
 * NOT exported to modules - patching kernel text is a really delicate matter.
 */
DEFINE_MUTEX(text_mutex);

/* Cleared by build time tools if the table is already sorted. */
u32 __initdata __visible main_extable_sort_needed = 1;

void __init lupos_extable_print_sorting(void)
{
	pr_notice("Sorting __ex_table...\n");
}

const struct exception_table_entry *lupos_extable_search_module(unsigned long addr)
{
	return search_module_extables(addr);
}

const struct exception_table_entry *lupos_extable_search_bpf(unsigned long addr)
{
	return search_bpf_extables(addr);
}

bool notrace lupos_extable_module_text(unsigned long addr)
{
	return is_module_text_address(addr);
}

bool notrace lupos_extable_ftrace_trampoline(unsigned long addr)
{
	return is_ftrace_trampoline(addr);
}

bool notrace lupos_extable_kprobe_slot(unsigned long addr)
{
	return is_kprobe_optinsn_slot(addr) || is_kprobe_insn_slot(addr);
}

bool notrace lupos_extable_bpf_text(unsigned long addr)
{
	return is_bpf_text_address(addr);
}
