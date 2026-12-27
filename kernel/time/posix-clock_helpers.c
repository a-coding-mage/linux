// SPDX-License-Identifier: GPL-2.0
/*
 * Native leaves for the Rust dynamic clocks: the tables of operations, the character device
 * and inline functions. The clocks are in kernel/time/posix-clock.rs.
 */

#include <linux/build_bug.h>
#include <linux/device.h>
#include <linux/export.h>
#include <linux/file.h>
#include <linux/posix-clock.h>
#include <linux/slab.h>
#include <linux/syscalls.h>
#include <linux/uaccess.h>

#include "posix-timers.h"

static_assert(EPOLLERR == (__force __poll_t)8);
static_assert(FMODE_WRITE == (__force fmode_t)2);

struct posix_clock_context *lupos_posix_clock_alloc(void);
int lupos_posix_clock_add(struct posix_clock *clk, struct device *dev);
void lupos_posix_clock_del(struct posix_clock *clk);
bool lupos_posix_clock_is_clock(struct file *fp);
bool lupos_posix_clock_valid_time(const struct timespec64 *ts);

/* In posix-clock.rs */
ssize_t lupos_posix_clock_read(struct file *fp, char __user *buf, size_t count);
__poll_t lupos_posix_clock_poll(struct file *fp, poll_table *wait);
long lupos_posix_clock_ioctl(struct file *fp, unsigned int cmd, unsigned long arg);
int lupos_posix_clock_open(struct inode *inode, struct file *fp);
int lupos_posix_clock_release(struct file *fp);
int lupos_pc_clock_getres(clockid_t id, struct timespec64 *ts);
int lupos_pc_clock_settime(clockid_t id, const struct timespec64 *ts);
int lupos_pc_clock_gettime(clockid_t id, struct timespec64 *ts);
int lupos_pc_clock_adjtime(clockid_t id, struct __kernel_timex *tx);

static ssize_t posix_clock_read(struct file *fp, char __user *buf, size_t count, loff_t *ppos)
{
	return lupos_posix_clock_read(fp, buf, count);
}

static int posix_clock_release(struct inode *inode, struct file *fp)
{
	return lupos_posix_clock_release(fp);
}

static const struct file_operations posix_clock_file_operations = {
	.owner		= THIS_MODULE,
	.read		= posix_clock_read,
	.poll		= lupos_posix_clock_poll,
	.unlocked_ioctl	= lupos_posix_clock_ioctl,
	.compat_ioctl	= lupos_posix_clock_ioctl,
	.open		= lupos_posix_clock_open,
	.release	= posix_clock_release,
};

struct posix_clock_context *lupos_posix_clock_alloc(void)
{
	return kzalloc_obj(struct posix_clock_context);
}

int lupos_posix_clock_add(struct posix_clock *clk, struct device *dev)
{
	int err;

	init_rwsem(&clk->rwsem);

	cdev_init(&clk->cdev, &posix_clock_file_operations);
	err = cdev_device_add(&clk->cdev, dev);
	if (err)
		pr_err("%s unable to add device %d:%d\n",
			dev_name(dev), MAJOR(dev->devt), MINOR(dev->devt));
	return err;
}

void lupos_posix_clock_del(struct posix_clock *clk)
{
	cdev_device_del(&clk->cdev, clk->dev);
}

bool lupos_posix_clock_is_clock(struct file *fp)
{
	return fp->f_op->open == lupos_posix_clock_open;
}

bool lupos_posix_clock_valid_time(const struct timespec64 *ts)
{
	return timespec64_valid_strict(ts);
}

const struct k_clock clock_posix_dynamic = {
	.clock_getres		= lupos_pc_clock_getres,
	.clock_set		= lupos_pc_clock_settime,
	.clock_get_timespec	= lupos_pc_clock_gettime,
	.clock_adj		= lupos_pc_clock_adjtime,
};
