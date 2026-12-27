// SPDX-License-Identifier: GPL-2.0-only
/*
 * Native leaves for the Rust profiler: the parameter, messages, the memory, the registers and
 * the file in /proc. The counters are in kernel/profile.rs.
 */

#include <linux/build_bug.h>
#include <linux/init.h>
#include <linux/export.h>
#include <linux/profile.h>
#include <linux/mm.h>
#include <linux/slab.h>
#include <linux/vmalloc.h>
#include <linux/proc_fs.h>
#include <linux/uaccess.h>

#include <asm/irq_regs.h>
#include <asm/ptrace.h>

static_assert(CPU_PROFILING == 1 && SCHED_PROFILING == 2 && KVM_PROFILING == 4);

void lupos_profile_print_enabled(const char *what, unsigned int shift);
void lupos_profile_print_too_large(unsigned int shift);
atomic_t *lupos_profile_alloc(size_t bytes);
bool lupos_profile_kernel_pc(unsigned long *pc);
bool lupos_profile_put_byte(u8 value, char __user *to);
bool lupos_profile_copy_to_user(char __user *to, const void *from, size_t count);

/* In profile.rs */
void lupos_profile_setup(char *str);
unsigned long lupos_profile_len(void);
void lupos_profile_reset(void);
ssize_t lupos_profile_read(char __user *buf, size_t count, loff_t *ppos);

int profile_setup(char *str)
{
	lupos_profile_setup(str);
	return 1;
}
__setup("profile=", profile_setup);

void lupos_profile_print_enabled(const char *what, unsigned int shift)
{
	if (what)
		pr_info("kernel %s profiling enabled (shift: %u)\n", what, shift);
	else
		pr_info("kernel profiling enabled (shift: %u)\n", shift);
}

void lupos_profile_print_too_large(unsigned int shift)
{
	pr_warn("profiling shift: %u too large\n", shift);
}

atomic_t *lupos_profile_alloc(size_t bytes)
{
	void *buffer = kzalloc(bytes, GFP_KERNEL | __GFP_NOWARN);

	if (!buffer)
		buffer = alloc_pages_exact(bytes, GFP_KERNEL | __GFP_ZERO | __GFP_NOWARN);
	if (!buffer)
		buffer = vzalloc(bytes);
	return buffer;
}

bool lupos_profile_kernel_pc(unsigned long *pc)
{
	struct pt_regs *regs = get_irq_regs();

	if (user_mode(regs))
		return false;
	*pc = profile_pc(regs);
	return true;
}

#ifdef CONFIG_PROC_FS
bool lupos_profile_put_byte(u8 value, char __user *to)
{
	return !put_user((char)value, to);
}

bool lupos_profile_copy_to_user(char __user *to, const void *from, size_t count)
{
	return !copy_to_user(to, from, count);
}

static ssize_t read_profile(struct file *file, char __user *buf, size_t count, loff_t *ppos)
{
	return lupos_profile_read(buf, count, ppos);
}

/* default is to not implement this call */
int __weak setup_profiling_timer(unsigned mult)
{
	return -EINVAL;
}

/*
 * Writing to /proc/profile resets the counters
 *
 * Writing a 'profiling multiplier' value into it also re-sets the profiling
 * interrupt frequency, on architectures that support this.
 */
static ssize_t write_profile(struct file *file, const char __user *buf,
			     size_t count, loff_t *ppos)
{
#ifdef CONFIG_SMP
	if (count == sizeof(int)) {
		unsigned int multiplier;

		if (copy_from_user(&multiplier, buf, sizeof(int)))
			return -EFAULT;

		if (setup_profiling_timer(multiplier))
			return -EINVAL;
	}
#endif
	lupos_profile_reset();
	return count;
}

static const struct proc_ops profile_proc_ops = {
	.proc_read	= read_profile,
	.proc_write	= write_profile,
	.proc_lseek	= default_llseek,
};

int __ref create_proc_profile(void)
{
	struct proc_dir_entry *entry;

	if (!prof_on)
		return 0;
	entry = proc_create("profile", S_IWUSR | S_IRUGO,
			    NULL, &profile_proc_ops);
	if (entry)
		proc_set_size(entry, (1 + lupos_profile_len()) * sizeof(atomic_t));
	return 0;
}
subsys_initcall(create_proc_profile);
#endif /* CONFIG_PROC_FS */
