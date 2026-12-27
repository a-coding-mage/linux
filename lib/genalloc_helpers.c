// SPDX-License-Identifier: GPL-2.0-only
/*
 * Native leaves for the Rust general purpose allocator: its own allocations, the lock,
 * RCU, and the lookup in the device tree. The allocator is in lib/genalloc.rs.
 */
#include <linux/bug.h>
#include <linux/build_bug.h>
#include <linux/export.h>
#include <linux/genalloc.h>
#include <linux/of.h>
#include <linux/of_platform.h>
#include <linux/platform_device.h>
#include <linux/rcupdate.h>
#include <linux/slab.h>
#include <linux/stddef.h>
#include <linux/vmalloc.h>

struct gen_pool *lupos_gen_pool_alloc(int nid);
struct gen_pool_chunk *lupos_gen_pool_alloc_chunk(size_t size, int nid);
void lupos_gen_pool_lock(struct gen_pool *pool);
void lupos_gen_pool_unlock(struct gen_pool *pool);
void lupos_gen_pool_rcu_read_lock(void);
void lupos_gen_pool_rcu_read_unlock(void);
void lupos_gen_pool_bug_on(bool condition);

#define POOL_LIST ALIGN(sizeof(spinlock_t), 8)
static_assert(offsetof(struct gen_pool, lock) == 0);
static_assert(offsetof(struct gen_pool, chunks) == POOL_LIST);
static_assert(offsetof(struct gen_pool, min_alloc_order) == POOL_LIST + 16);
static_assert(offsetof(struct gen_pool, algo) == POOL_LIST + 24);
static_assert(offsetof(struct gen_pool, data) == POOL_LIST + 32);
static_assert(offsetof(struct gen_pool, name) == POOL_LIST + 40);
static_assert(sizeof(struct gen_pool) == POOL_LIST + 48);
static_assert(offsetof(struct gen_pool_chunk, next_chunk) == 0);
static_assert(offsetof(struct gen_pool_chunk, avail) == 16);
static_assert(offsetof(struct gen_pool_chunk, phys_addr) == 24);
static_assert(offsetof(struct gen_pool_chunk, owner) == 32);
static_assert(offsetof(struct gen_pool_chunk, start_addr) == 40);
static_assert(offsetof(struct gen_pool_chunk, end_addr) == 48);
static_assert(offsetof(struct gen_pool_chunk, bits) == 56);
static_assert(sizeof(struct gen_pool_chunk) == 56);
static_assert(sizeof(struct genpool_data_align) == 4);
static_assert(sizeof(struct genpool_data_fixed) == 8);
static_assert(sizeof(phys_addr_t) == 8 && sizeof(dma_addr_t) == 8);
static_assert(NUMA_NO_NODE == -1);

struct gen_pool *lupos_gen_pool_alloc(int nid)
{
	struct gen_pool *pool = kmalloc_node(sizeof(struct gen_pool), GFP_KERNEL, nid);

	if (pool)
		spin_lock_init(&pool->lock);
	return pool;
}

struct gen_pool_chunk *lupos_gen_pool_alloc_chunk(size_t size, int nid)
{
	return vzalloc_node(size, nid);
}

void lupos_gen_pool_lock(struct gen_pool *pool)
	__context_unsafe(/* Rust unlocks */)
{
	spin_lock(&pool->lock);
}

void lupos_gen_pool_unlock(struct gen_pool *pool)
	__context_unsafe(/* Rust locks */)
{
	spin_unlock(&pool->lock);
}

void lupos_gen_pool_rcu_read_lock(void)
	__context_unsafe(/* Rust unlocks */)
{
	rcu_read_lock();
}

void lupos_gen_pool_rcu_read_unlock(void)
	__context_unsafe(/* Rust locks */)
{
	rcu_read_unlock();
}

void lupos_gen_pool_bug_on(bool condition)
{
	BUG_ON(condition);
}

#ifdef CONFIG_OF
/**
 * of_gen_pool_get - find a pool by phandle property
 * @np: device node
 * @propname: property name containing phandle(s)
 * @index: index into the phandle array
 *
 * Returns the pool that contains the chunk starting at the physical
 * address of the device tree node pointed at by the phandle property,
 * or NULL if not found.
 */
struct gen_pool *of_gen_pool_get(struct device_node *np,
	const char *propname, int index)
{
	struct platform_device *pdev;
	struct device_node *np_pool, *parent;
	const char *name = NULL;
	struct gen_pool *pool = NULL;

	np_pool = of_parse_phandle(np, propname, index);
	if (!np_pool)
		return NULL;

	pdev = of_find_device_by_node(np_pool);
	if (!pdev) {
		/* Check if named gen_pool is created by parent node device */
		parent = of_get_parent(np_pool);
		pdev = of_find_device_by_node(parent);
		of_node_put(parent);

		of_property_read_string(np_pool, "label", &name);
		if (!name)
			name = of_node_full_name(np_pool);
	}
	if (pdev) {
		pool = gen_pool_get(&pdev->dev, name);
		put_device(&pdev->dev);
	}

	of_node_put(np_pool);

	return pool;
}
EXPORT_SYMBOL_GPL(of_gen_pool_get);
#endif /* CONFIG_OF */
