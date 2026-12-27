// SPDX-License-Identifier: GPL-2.0
/*
 * Native leaves for the Rust managed I/O memory functions: what an architecture may define
 * as a macro, and the device tree. The functions are in lib/devres.rs.
 */
#include <linux/bug.h>
#include <linux/build_bug.h>
#include <linux/device.h>
#include <linux/io.h>
#include <linux/ioport.h>
#include <linux/of_address.h>

void __iomem *lupos_devm_map(resource_size_t offset, resource_size_t size, unsigned int type);
void lupos_devm_unmap(void __iomem *addr);
int lupos_devm_node(struct device *dev);
const char *lupos_devm_name(struct device *dev);
void lupos_devm_bug_on(bool condition);
int lupos_devm_of_address(struct device_node *node, int index, struct resource *res);
void __iomem *lupos_devm_ioport_map(unsigned long port, unsigned int nr);
void lupos_devm_ioport_unmap(void __iomem *addr);
int lupos_devm_wc_add(unsigned long base, unsigned long size);
void lupos_devm_wc_del(int handle);
int lupos_devm_reserve_wc(resource_size_t start, resource_size_t size);
void lupos_devm_free_wc(resource_size_t start, resource_size_t size);

static_assert(sizeof(resource_size_t) == 8);

void __iomem *lupos_devm_map(resource_size_t offset, resource_size_t size, unsigned int type)
{
	switch (type) {
	case 0:
		return ioremap(offset, size);
	case 1:
		return ioremap_uc(offset, size);
	case 2:
		return ioremap_wc(offset, size);
	default:
		return ioremap_np(offset, size);
	}
}

void lupos_devm_unmap(void __iomem *addr)
{
	iounmap(addr);
}

int lupos_devm_node(struct device *dev)
{
	return dev_to_node(dev);
}

const char *lupos_devm_name(struct device *dev)
{
	return dev_name(dev);
}

void lupos_devm_bug_on(bool condition)
{
	BUG_ON(condition);
}

int lupos_devm_of_address(struct device_node *node, int index, struct resource *res)
{
	return of_address_to_resource(node, index, res);
}

#ifdef CONFIG_HAS_IOPORT_MAP
void __iomem *lupos_devm_ioport_map(unsigned long port, unsigned int nr)
{
	return ioport_map(port, nr);
}

void lupos_devm_ioport_unmap(void __iomem *addr)
{
	ioport_unmap(addr);
}
#endif

int lupos_devm_wc_add(unsigned long base, unsigned long size)
{
	return arch_phys_wc_add(base, size);
}

void lupos_devm_wc_del(int handle)
{
	arch_phys_wc_del(handle);
}

int lupos_devm_reserve_wc(resource_size_t start, resource_size_t size)
{
	return arch_io_reserve_memtype_wc(start, size);
}

void lupos_devm_free_wc(resource_size_t start, resource_size_t size)
{
	arch_io_free_memtype_wc(start, size);
}
