// SPDX-License-Identifier: GPL-2.0+
/*
 * Native leaves for the Rust logical PIO: the list of ranges with its locks, and
 * the messages. The functions are in lib/logic_pio.rs.
 */
#define pr_fmt(fmt)	"LOGIC PIO: " fmt

#include <linux/build_bug.h>
#include <linux/io.h>
#include <linux/logic_pio.h>
#include <linux/mutex.h>
#include <linux/printk.h>
#include <linux/rculist.h>
#include <linux/stddef.h>

extern struct list_head lupos_logic_pio_ranges;
void lupos_logic_pio_lock(void);
void lupos_logic_pio_unlock(void);
void lupos_logic_pio_read_lock(void);
void lupos_logic_pio_read_unlock(void);
void lupos_logic_pio_add(struct logic_pio_hwaddr *range);
void lupos_logic_pio_del(struct logic_pio_hwaddr *range);
void lupos_logic_pio_warn_size(void);
void lupos_logic_pio_err_pio(unsigned long pio);
void lupos_logic_pio_err_range(void);
void lupos_logic_pio_err_size(const resource_size_t *size,
			      const resource_size_t *range_size);
void lupos_logic_pio_err_addr(const resource_size_t *addr);

static_assert(LOGIC_PIO_INDIRECT == 0 && LOGIC_PIO_CPU_MMIO == 1);
static_assert(IO_SPACE_LIMIT == 0xffff && MMIO_UPPER_LIMIT == IO_SPACE_LIMIT);
static_assert(sizeof(resource_size_t) == 8);
static_assert(offsetof(struct logic_pio_hwaddr, list) == 0);
static_assert(offsetof(struct logic_pio_hwaddr, fwnode) == 16);
static_assert(offsetof(struct logic_pio_hwaddr, hw_start) == 24);
static_assert(offsetof(struct logic_pio_hwaddr, io_start) == 32);
static_assert(offsetof(struct logic_pio_hwaddr, size) == 40);
static_assert(offsetof(struct logic_pio_hwaddr, flags) == 48);
static_assert(offsetof(struct logic_pio_hwaddr, ops) == 64);

/* The unique hardware address list */
struct list_head lupos_logic_pio_ranges = LIST_HEAD_INIT(lupos_logic_pio_ranges);
static DEFINE_MUTEX(io_range_mutex);

void lupos_logic_pio_lock(void)
{
	mutex_lock(&io_range_mutex);
}

void lupos_logic_pio_unlock(void)
{
	mutex_unlock(&io_range_mutex);
}

void lupos_logic_pio_read_lock(void)
{
	rcu_read_lock();
}

void lupos_logic_pio_read_unlock(void)
{
	rcu_read_unlock();
}

void lupos_logic_pio_add(struct logic_pio_hwaddr *range)
{
	list_add_tail_rcu(&range->list, &lupos_logic_pio_ranges);
}

void lupos_logic_pio_del(struct logic_pio_hwaddr *range)
{
	list_del_rcu(&range->list);
}

void lupos_logic_pio_warn_size(void)
{
	pr_warn("Requested IO range too big, new size set to 64K\n");
}

void lupos_logic_pio_err_pio(unsigned long pio)
{
	pr_err("PIO entry token 0x%lx invalid\n", pio);
}

void lupos_logic_pio_err_range(void)
{
	pr_err("IO range not found or invalid\n");
}

void lupos_logic_pio_err_size(const resource_size_t *size,
			      const resource_size_t *range_size)
{
	pr_err("resource size %pa cannot fit in IO range size %pa\n",
	       size, range_size);
}

void lupos_logic_pio_err_addr(const resource_size_t *addr)
{
	pr_err("addr %pa not registered in io_range_list\n", addr);
}
