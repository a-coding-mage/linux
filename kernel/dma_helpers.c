// SPDX-License-Identifier: GPL-2.0
/*
 * Native leaves for the Rust DMA channel allocator: the lock for drivers, the messages
 * and /proc/dma. The channels are in kernel/dma.rs.
 */

#include <linux/build_bug.h>
#include <linux/export.h>
#include <linux/init.h>
#include <linux/kernel.h>
#include <linux/proc_fs.h>
#include <linux/seq_file.h>
#include <linux/spinlock.h>
#include <asm/dma.h>

static_assert(MAX_DMA_CHANNELS == 8);

/* In kernel/dma.rs */
void lupos_dma_show(struct seq_file *m);

void lupos_dma_warn_free(unsigned int dmanr, bool exists);
void lupos_dma_print(struct seq_file *m, int channel, const char *device_id);

DEFINE_SPINLOCK(dma_spin_lock);
EXPORT_SYMBOL(dma_spin_lock);

void lupos_dma_warn_free(unsigned int dmanr, bool exists)
{
	if (exists)
		pr_warn("Trying to free free DMA%d\n", dmanr);
	else
		pr_warn("Trying to free DMA%d\n", dmanr);
}

void lupos_dma_print(struct seq_file *m, int channel, const char *device_id)
{
	seq_printf(m, "%2d: %s\n", channel, device_id);
}

#ifdef CONFIG_PROC_FS
static int proc_dma_show(struct seq_file *m, void *v)
{
	lupos_dma_show(m);
	return 0;
}

static int __init proc_dma_init(void)
{
	proc_create_single("dma", 0, NULL, proc_dma_show);
	return 0;
}

__initcall(proc_dma_init);
#endif
