// SPDX-License-Identifier: GPL-2.0-or-later
/*
 * Native leaves for the Rust kfifo: allocation, access to user memory and the
 * scatterlist. The FIFO is in lib/kfifo.rs.
 */
#include <linux/build_bug.h>
#include <linux/dma-mapping.h>
#include <linux/kfifo.h>
#include <linux/scatterlist.h>
#include <linux/slab.h>
#include <linux/stddef.h>
#include <linux/uaccess.h>

void *lupos_kfifo_alloc(size_t n, size_t esize, gfp_t gfp, int node);
unsigned long lupos_kfifo_from_user(void *to, const void __user *from,
				    unsigned long n);
unsigned long lupos_kfifo_to_user(void __user *to, const void *from,
				  unsigned long n);
void lupos_kfifo_set_sg(struct scatterlist *sgl, unsigned int index,
			const void *buf, unsigned int offset, unsigned int len,
			dma_addr_t dma);

static_assert(offsetof(struct __kfifo, in) == 0);
static_assert(offsetof(struct __kfifo, out) == 4);
static_assert(offsetof(struct __kfifo, mask) == 8);
static_assert(offsetof(struct __kfifo, esize) == 12);
static_assert(offsetof(struct __kfifo, data) == 16);
static_assert(sizeof(dma_addr_t) == 8);

void *lupos_kfifo_alloc(size_t n, size_t esize, gfp_t gfp, int node)
{
	return kmalloc_array_node(n, esize, gfp, node);
}

unsigned long lupos_kfifo_from_user(void *to, const void __user *from,
				    unsigned long n)
{
	return copy_from_user(to, from, n);
}

unsigned long lupos_kfifo_to_user(void __user *to, const void *from,
				  unsigned long n)
{
	return copy_to_user(to, from, n);
}

void lupos_kfifo_set_sg(struct scatterlist *sgl, unsigned int index,
			const void *buf, unsigned int offset, unsigned int len,
			dma_addr_t dma)
{
	sgl += index;
	sg_set_buf(sgl, buf, len);

	if (dma != DMA_MAPPING_ERROR) {
		sg_dma_address(sgl) = dma + offset;
		sg_dma_len(sgl) = len;
	}
}
