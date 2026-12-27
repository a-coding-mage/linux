// SPDX-License-Identifier: GPL-2.0
/*
 * Native leaves for the Rust bucket locks: the type of the locks and their
 * lockdep class. The functions are in lib/bucket_locks.rs.
 */
#include <linux/build_bug.h>
#include <linux/mm.h>
#include <linux/slab.h>
#include <linux/spinlock.h>

spinlock_t *lupos_bucket_locks_alloc(size_t n, gfp_t gfp);
void lupos_bucket_locks_init(spinlock_t *locks, unsigned int i,
			     const char *name, struct lock_class_key *key);

static_assert(sizeof(spinlock_t) != 0);

spinlock_t *lupos_bucket_locks_alloc(size_t n, gfp_t gfp)
{
	return kvmalloc_objs(spinlock_t, n, gfp);
}

void lupos_bucket_locks_init(spinlock_t *locks, unsigned int i,
			     const char *name, struct lock_class_key *key)
{
	spin_lock_init(&locks[i]);
	lockdep_init_map(&locks[i].dep_map, name, key, 0);
}
