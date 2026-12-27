// SPDX-License-Identifier: GPL-2.0-or-later
/*
 * Native leaves for the Rust radix tree: the slab, the per-CPU pool with its lock,
 * and the initialisation. The tree is in lib/radix-tree.rs.
 */
#include <linux/bug.h>
#include <linux/build_bug.h>
#include <linux/cpu.h>
#include <linux/export.h>
#include <linux/gfp.h>
#include <linux/idr.h>
#include <linux/init.h>
#include <linux/percpu.h>
#include <linux/preempt.h>
#include <linux/radix-tree.h>
#include <linux/slab.h>
#include <linux/stddef.h>
#include <linux/xarray.h>

#include "radix-tree.h"

void *lupos_radix_tree_alloc(gfp_t gfp);
bool lupos_radix_tree_in_interrupt(void);
struct radix_tree_preload *lupos_radix_tree_this_pool(void);
struct radix_tree_preload *lupos_radix_tree_pool_of(unsigned int cpu);
void lupos_radix_tree_pool_lock(void);
void lupos_radix_tree_pool_unlock(void);
void lupos_radix_tree_bug_on(bool condition);
/* In lib/radix-tree.rs. */
void lupos_radix_tree_node_ctor(void *node);
int lupos_radix_tree_cpu_dead(unsigned int cpu);

static_assert(offsetof(struct radix_tree_node, shift) == 0);
static_assert(offsetof(struct radix_tree_node, offset) == 1);
static_assert(offsetof(struct radix_tree_node, count) == 2);
static_assert(offsetof(struct radix_tree_node, nr_values) == 3);
static_assert(offsetof(struct radix_tree_node, parent) == 8);
static_assert(offsetof(struct radix_tree_node, array) == 16);
static_assert(offsetof(struct radix_tree_node, private_list) == 24);
static_assert(offsetof(struct radix_tree_node, rcu_head) == 24);
static_assert(offsetof(struct radix_tree_node, slots) == 40);
static_assert(offsetof(struct radix_tree_node, tags) ==
	      40 + 8 * RADIX_TREE_MAP_SIZE);
static_assert(sizeof(struct radix_tree_node) == 64 + 8 * RADIX_TREE_MAP_SIZE);
static_assert(sizeof(struct rcu_head) == 16);
static_assert(RADIX_TREE_MAP_SHIFT == (IS_ENABLED(CONFIG_BASE_SMALL) ? 4 : 6));
static_assert(RADIX_TREE_MAX_TAGS == 3 && RADIX_TREE_TAG_LONGS == 1);
static_assert(RADIX_TREE_ITER_TAG_MASK == 0x0f);
static_assert(RADIX_TREE_ITER_TAGGED == 0x10);
static_assert(RADIX_TREE_ITER_CONTIG == 0x20);
static_assert(offsetof(struct radix_tree_iter, next_index) == 8);
static_assert(offsetof(struct radix_tree_iter, tags) == 16);
static_assert(offsetof(struct radix_tree_iter, node) == 24);
static_assert((__force u32)ROOT_IS_IDR == 4 && IDR_FREE == 0);
static_assert(ROOT_TAG_SHIFT == ___GFP_LAST_BIT);
static_assert((__force u32)GFP_ZONEMASK == 0xf);

/*
 * Radix tree node cache.
 */
struct kmem_cache *radix_tree_node_cachep;

/*
 * Per-cpu pool of preloaded nodes
 */
DEFINE_PER_CPU(struct radix_tree_preload, radix_tree_preloads) = {
	.lock = INIT_LOCAL_LOCK(lock),
};
EXPORT_PER_CPU_SYMBOL_GPL(radix_tree_preloads);

void *lupos_radix_tree_alloc(gfp_t gfp)
{
	return kmem_cache_alloc(radix_tree_node_cachep, gfp);
}

bool lupos_radix_tree_in_interrupt(void)
{
	return in_interrupt();
}

struct radix_tree_preload *lupos_radix_tree_this_pool(void)
{
	return this_cpu_ptr(&radix_tree_preloads);
}

struct radix_tree_preload *lupos_radix_tree_pool_of(unsigned int cpu)
{
	return &per_cpu(radix_tree_preloads, cpu);
}

void lupos_radix_tree_pool_lock(void)
	__context_unsafe(/* Rust or its caller unlocks */)
{
	local_lock(&radix_tree_preloads.lock);
}

void lupos_radix_tree_pool_unlock(void)
	__context_unsafe(/* Rust locks */)
{
	local_unlock(&radix_tree_preloads.lock);
}

void lupos_radix_tree_bug_on(bool condition)
{
	BUG_ON(condition);
}

void __init radix_tree_init(void)
{
	int ret;

	BUILD_BUG_ON(RADIX_TREE_MAX_TAGS + __GFP_BITS_SHIFT > 32);
	BUILD_BUG_ON(ROOT_IS_IDR & ~GFP_ZONEMASK);
	BUILD_BUG_ON(XA_CHUNK_SIZE > 255);
	radix_tree_node_cachep = kmem_cache_create("radix_tree_node",
			sizeof(struct radix_tree_node), 0,
			SLAB_PANIC | SLAB_RECLAIM_ACCOUNT,
			lupos_radix_tree_node_ctor);
	ret = cpuhp_setup_state_nocalls(CPUHP_RADIX_DEAD, "lib/radix:dead",
					NULL, lupos_radix_tree_cpu_dead);
	WARN_ON(ret < 0);
}
