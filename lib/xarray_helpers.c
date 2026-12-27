// SPDX-License-Identifier: GPL-2.0+
/*
 * Native leaves for the Rust XArray: the slab, the lock and RCU. The array is in
 * lib/xarray.rs.
 */
#include <linux/build_bug.h>
#include <linux/gfp.h>
#include <linux/rcupdate.h>
#include <linux/slab.h>
#include <linux/spinlock.h>
#include <linux/stddef.h>
#include <linux/xarray.h>

#include "radix-tree.h"

struct xa_node *lupos_xa_node_alloc(struct list_lru *lru, gfp_t gfp);
void lupos_xa_lock(struct xarray *xa, unsigned int type);
void lupos_xa_unlock(struct xarray *xa, unsigned int type);
unsigned long lupos_xa_lock_irqsave(struct xarray *xa);
void lupos_xa_unlock_irqrestore(struct xarray *xa, unsigned long flags);
void lupos_xa_rcu_read_lock(void);
void lupos_xa_rcu_read_unlock(void);

#ifdef XA_DEBUG
#error "lib/xarray.rs does not have the checks of XA_DEBUG."
#endif

static_assert(offsetof(struct xa_node, shift) == 0);
static_assert(offsetof(struct xa_node, offset) == 1);
static_assert(offsetof(struct xa_node, count) == 2);
static_assert(offsetof(struct xa_node, nr_values) == 3);
static_assert(offsetof(struct xa_node, parent) == 8);
static_assert(offsetof(struct xa_node, array) == 16);
static_assert(offsetof(struct xa_node, rcu_head) == 24);
static_assert(offsetof(struct xa_node, slots) == 40);
static_assert(offsetof(struct xa_node, marks) == 40 + 8 * XA_CHUNK_SIZE);
static_assert(sizeof(struct xa_node) == 64 + 8 * XA_CHUNK_SIZE);
static_assert(XA_CHUNK_SHIFT == (IS_ENABLED(CONFIG_BASE_SMALL) ? 4 : 6));
static_assert(XA_MAX_MARKS == 3 && XA_MARK_LONGS == 1);
static_assert(offsetof(struct xa_state, xa_index) == 8);
static_assert(offsetof(struct xa_state, xa_shift) == 16);
static_assert(offsetof(struct xa_state, xa_sibs) == 17);
static_assert(offsetof(struct xa_state, xa_offset) == 18);
static_assert(offsetof(struct xa_state, xa_pad) == 19);
static_assert(offsetof(struct xa_state, xa_node) == 24);
static_assert(offsetof(struct xa_state, xa_alloc) == 32);
static_assert(offsetof(struct xa_state, xa_update) == 40);
static_assert(offsetof(struct xa_state, xa_lru) == 48);
static_assert(sizeof(struct xa_state) == 56);
static_assert(offsetof(struct xa_limit, max) == 0);
static_assert(offsetof(struct xa_limit, min) == 4);
static_assert(sizeof(struct xa_limit) == 8);
static_assert((__force u32)XA_FREE_MARK == 0 && (__force u32)XA_MARK_MAX == 2);
static_assert((__force u32)XA_PRESENT == 8);
static_assert((__force u32)XA_FLAGS_TRACK_FREE == 4);
static_assert((__force u32)XA_FLAGS_ZERO_BUSY == 8);
static_assert((__force u32)XA_FLAGS_ALLOC_WRAPPED == 16);
static_assert((__force u32)XA_FLAGS_ACCOUNT == 32);
static_assert((__force u32)XA_FLAGS_MARK(XA_MARK_0) == 1U << ___GFP_LAST_BIT);
static_assert((__force u32)GFP_NOWAIT ==
	      (BIT(___GFP_KSWAPD_RECLAIM_BIT) | BIT(___GFP_NOWARN_BIT)));

struct xa_node *lupos_xa_node_alloc(struct list_lru *lru, gfp_t gfp)
{
	return kmem_cache_alloc_lru(radix_tree_node_cachep, lru, gfp);
}

void lupos_xa_lock(struct xarray *xa, unsigned int type)
	__context_unsafe(/* Rust unlocks */)
{
	if (type == XA_LOCK_IRQ)
		xa_lock_irq(xa);
	else if (type == XA_LOCK_BH)
		xa_lock_bh(xa);
	else
		xa_lock(xa);
}

void lupos_xa_unlock(struct xarray *xa, unsigned int type)
	__context_unsafe(/* Rust locks */)
{
	if (type == XA_LOCK_IRQ)
		xa_unlock_irq(xa);
	else if (type == XA_LOCK_BH)
		xa_unlock_bh(xa);
	else
		xa_unlock(xa);
}

unsigned long lupos_xa_lock_irqsave(struct xarray *xa)
	__context_unsafe(/* Rust unlocks */)
{
	unsigned long flags;

	xa_lock_irqsave(xa, flags);
	return flags;
}

void lupos_xa_unlock_irqrestore(struct xarray *xa, unsigned long flags)
	__context_unsafe(/* Rust locks */)
{
	xa_unlock_irqrestore(xa, flags);
}

void lupos_xa_rcu_read_lock(void)
	__context_unsafe(/* Rust unlocks */)
{
	rcu_read_lock();
}

void lupos_xa_rcu_read_unlock(void)
	__context_unsafe(/* Rust locks */)
{
	rcu_read_unlock();
}
