// SPDX-License-Identifier: GPL-2.0
/*
 * Native leaves for the Rust managed interrupts: inline functions and the message of a failed
 * request. The resources are in kernel/irq/devres.rs.
 */

#include <linux/build_bug.h>
#include <linux/interrupt.h>
#include <linux/irqdomain.h>
#include <linux/device.h>
#include <linux/gfp.h>
#include <linux/irq.h>
#include <linux/numa.h>

#include "internals.h"

static_assert(NUMA_NO_NODE == -1 && sizeof(gfp_t) == sizeof(u32));
static_assert(sizeof(enum irq_gc_flags) == sizeof(u32));

extern const gfp_t lupos_devres_gfp_kernel;
const char *lupos_devres_dev_name(const struct device *dev);
int lupos_devres_request_failed(struct device *dev, int rc, unsigned int irq,
				irq_handler_t handler, irq_handler_t thread_fn,
				const char *devname);
void *lupos_devres_zalloc(struct device *dev, size_t size);

const gfp_t lupos_devres_gfp_kernel = GFP_KERNEL;

const char *lupos_devres_dev_name(const struct device *dev)
{
	return dev_name(dev);
}

int lupos_devres_request_failed(struct device *dev, int rc, unsigned int irq,
				irq_handler_t handler, irq_handler_t thread_fn,
				const char *devname)
{
	return dev_err_probe(dev, rc, "request_irq(%u) %ps %ps %s\n",
			     irq, handler, thread_fn, devname ? : "");
}

void *lupos_devres_zalloc(struct device *dev, size_t size)
{
	return devm_kzalloc(dev, size, GFP_KERNEL);
}
