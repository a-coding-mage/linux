// SPDX-License-Identifier: GPL-2.0-only
/*
 * Native leaves for the Rust scatterlist pools: the slab caches, the memory pools
 * and the messages. The pools are in lib/sg_pool.rs.
 */
#include <linux/build_bug.h>
#include <linux/init.h>
#include <linux/mempool.h>
#include <linux/printk.h>
#include <linux/scatterlist.h>
#include <linux/slab.h>
#include <linux/stddef.h>

struct kmem_cache *lupos_sg_pool_create_slab(const char *name,
					     unsigned int nents);
mempool_t *lupos_sg_pool_create_pool(struct kmem_cache *slab);
struct scatterlist *lupos_sg_pool_alloc(mempool_t *pool, gfp_t gfp);
void lupos_sg_pool_error(const char *name, const char *what);
int lupos_sg_pool_init(void);

#define SG_MEMPOOL_SIZE		2

static_assert(SG_CHUNK_SIZE == 128);
static_assert(GFP_ATOMIC == 0x820);
static_assert(offsetof(struct sg_table, nents) == 8);
static_assert(offsetof(struct sg_table, orig_nents) == 12);

struct kmem_cache *lupos_sg_pool_create_slab(const char *name,
					     unsigned int nents)
{
	return kmem_cache_create(name, nents * sizeof(struct scatterlist), 0,
				 SLAB_HWCACHE_ALIGN, NULL);
}

mempool_t *lupos_sg_pool_create_pool(struct kmem_cache *slab)
{
	return mempool_create_slab_pool(SG_MEMPOOL_SIZE, slab);
}

struct scatterlist *lupos_sg_pool_alloc(mempool_t *pool, gfp_t gfp)
{
	return mempool_alloc(pool, gfp);
}

void lupos_sg_pool_error(const char *name, const char *what)
{
	printk(KERN_ERR "SG_POOL: can't init sg %s %s\n", what, name);
}

static __init int sg_pool_init(void)
{
	return lupos_sg_pool_init();
}
subsys_initcall(sg_pool_init);
