/* SPDX-License-Identifier: GPL-2.0 */
/*
 * Native leaves for the Rust memremap(): the direct map, the messages and the name of the
 * resource. The mapping is in kernel/iomem.rs.
 */

#include <linux/build_bug.h>
#include <linux/device.h>
#include <linux/io.h>
#include <linux/ioremap.h>
#include <linux/ioport.h>
#include <linux/mm.h>
#include <linux/types.h>

static_assert(IORESOURCE_SYSTEM_RAM == 0x01000200 && IORES_DESC_NONE == 0);
static_assert(REGION_INTERSECTS == 0 && REGION_MIXED == 2);
static_assert(MEMREMAP_WB == 1 && MEMREMAP_WT == 2 && MEMREMAP_WC == 4);
static_assert(sizeof(resource_size_t) == 8);

void *lupos_iomem_ram_address(resource_size_t offset, size_t size, unsigned long flags);
void lupos_iomem_unmap(void *addr);
void lupos_iomem_warn_mixed(resource_size_t offset, size_t size);
void lupos_iomem_warn_ram(resource_size_t offset, size_t size);
void lupos_iomem_warn_unmanaged(void);
void **lupos_iomem_devres_alloc(struct device *dev, dr_release_t release, size_t size);

#ifndef arch_memremap_can_ram_remap
static bool arch_memremap_can_ram_remap(resource_size_t offset, size_t size,
					unsigned long flags)
{
	return true;
}
#endif

/* try_ram_remap() */
void *lupos_iomem_ram_address(resource_size_t offset, size_t size, unsigned long flags)
{
	unsigned long pfn = PHYS_PFN(offset);

	/* In the simple case just return the existing linear address */
	if (pfn_valid(pfn) && !PageHighMem(pfn_to_page(pfn)) &&
	    arch_memremap_can_ram_remap(offset, size, flags))
		return __va(offset);

	return NULL; /* fallback to arch_memremap_wb */
}

void lupos_iomem_unmap(void *addr)
{
	if (is_ioremap_addr(addr))
		iounmap((void __iomem *)addr);
}

void lupos_iomem_warn_mixed(resource_size_t offset, size_t size)
{
	WARN_ONCE(1, "memremap attempted on mixed range %pa size: %#lx\n",
		  &offset, (unsigned long)size);
}

void lupos_iomem_warn_ram(resource_size_t offset, size_t size)
{
	WARN_ONCE(1, "memremap attempted on ram %pa size: %#lx\n",
		  &offset, (unsigned long)size);
}

void lupos_iomem_warn_unmanaged(void)
{
	WARN_ON(1);
}

void **lupos_iomem_devres_alloc(struct device *dev, dr_release_t release, size_t size)
{
	return __devres_alloc_node(release, size, GFP_KERNEL, dev_to_node(dev),
				   "devm_memremap_release");
}
