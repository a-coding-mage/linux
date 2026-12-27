// SPDX-License-Identifier: GPL-2.0-only
/*
 * Native leaves for the Rust ID allocators: the lock and the bitmaps of the IDA,
 * and its message. The allocators are in lib/idr.rs.
 */
#include <linux/bug.h>
#include <linux/build_bug.h>
#include <linux/idr.h>
#include <linux/slab.h>
#include <linux/spinlock.h>
#include <linux/stddef.h>
#include <linux/xarray.h>

unsigned long lupos_ida_lock(struct xarray *xa);
void lupos_ida_unlock(struct xarray *xa, unsigned long flags);
struct ida_bitmap *lupos_ida_bitmap_alloc(gfp_t gfp);
struct ida_bitmap *lupos_ida_bitmap_alloc_nowait(void);
void lupos_ida_warn_free(unsigned int id);

static_assert(sizeof(struct ida_bitmap) == 128 && IDA_BITMAP_BITS == 1024);
static_assert(BITS_PER_XA_VALUE == 63);
static_assert((__force u32)XA_FREE_MARK == 0 && (__force u32)XA_PRESENT == 8);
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

unsigned long lupos_ida_lock(struct xarray *xa)
	__context_unsafe(/* Rust unlocks */)
{
	unsigned long flags;

	xa_lock_irqsave(xa, flags);
	return flags;
}

void lupos_ida_unlock(struct xarray *xa, unsigned long flags)
	__context_unsafe(/* Rust locks */)
{
	xa_unlock_irqrestore(xa, flags);
}

struct ida_bitmap *lupos_ida_bitmap_alloc(gfp_t gfp)
{
	return kzalloc_obj(struct ida_bitmap, gfp);
}

struct ida_bitmap *lupos_ida_bitmap_alloc_nowait(void)
{
	return kzalloc_obj(struct ida_bitmap, GFP_NOWAIT);
}

void lupos_ida_warn_free(unsigned int id)
{
	WARN(1, "ida_free called for id=%d which is not allocated.\n", id);
}
