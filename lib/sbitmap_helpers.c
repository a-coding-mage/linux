// SPDX-License-Identifier: GPL-2.0-only
/*
 * Native leaves for the Rust sbitmap: the allocators with their initialisation, the
 * lock of a word and random numbers. The bitmap is in lib/sbitmap.rs.
 */
#include <linux/build_bug.h>
#include <linux/percpu.h>
#include <linux/random.h>
#include <linux/sbitmap.h>
#include <linux/sched.h>
#include <linux/slab.h>
#include <linux/spinlock.h>
#include <linux/wait.h>

unsigned int __percpu *lupos_sbitmap_alloc_hint(gfp_t flags);
struct sbitmap_word *lupos_sbitmap_alloc_map(unsigned int nr, gfp_t flags, int node);
struct sbq_wait_state *lupos_sbitmap_alloc_ws(gfp_t flags, int node);
unsigned long lupos_sbitmap_lock(struct sbitmap_word *map);
void lupos_sbitmap_unlock(struct sbitmap_word *map, unsigned long flags);
u32 lupos_sbitmap_random_below(u32 ceil);

static_assert(SBQ_WAIT_QUEUES == 8 && SBQ_WAKE_BATCH == 8 && TASK_NORMAL == 3);
static_assert(sizeof(atomic_long_t) == sizeof_field(struct sbitmap_word, word));

unsigned int __percpu *lupos_sbitmap_alloc_hint(gfp_t flags)
{
	return alloc_percpu_gfp(unsigned int, flags);
}

struct sbitmap_word *lupos_sbitmap_alloc_map(unsigned int nr, gfp_t flags, int node)
{
	struct sbitmap_word *map = kvzalloc_node(nr * sizeof(*map), flags, node);
	unsigned int i;

	if (map)
		for (i = 0; i < nr; i++)
			raw_spin_lock_init(&map[i].swap_lock);
	return map;
}

struct sbq_wait_state *lupos_sbitmap_alloc_ws(gfp_t flags, int node)
{
	struct sbq_wait_state *ws = kzalloc_node(SBQ_WAIT_QUEUES * sizeof(*ws), flags, node);
	int i;

	if (ws)
		for (i = 0; i < SBQ_WAIT_QUEUES; i++)
			init_waitqueue_head(&ws[i].wait);
	return ws;
}

unsigned long lupos_sbitmap_lock(struct sbitmap_word *map)
	__context_unsafe(/* Rust unlocks */)
{
	unsigned long flags;

	raw_spin_lock_irqsave(&map->swap_lock, flags);
	return flags;
}

void lupos_sbitmap_unlock(struct sbitmap_word *map, unsigned long flags)
	__context_unsafe(/* Rust locks */)
{
	raw_spin_unlock_irqrestore(&map->swap_lock, flags);
}

u32 lupos_sbitmap_random_below(u32 ceil)
{
	return get_random_u32_below(ceil);
}
