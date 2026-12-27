// SPDX-License-Identifier: GPL-2.0
/*
 * Native leaves for the Rust object pool: CPU masks, the allocator, the
 * reference count and objpool_pop(), which other users have inline. The pool is
 * in lib/objpool.rs.
 */
#include <linux/build_bug.h>
#include <linux/cpumask.h>
#include <linux/gfp.h>
#include <linux/objpool.h>
#include <linux/refcount.h>
#include <linux/slab.h>
#include <linux/stddef.h>
#include <linux/topology.h>
#include <linux/vmalloc.h>

bool lupos_objpool_cpu_possible(unsigned int cpu);
unsigned int lupos_objpool_nr_cpus(void);
unsigned int lupos_objpool_nr_possible_cpus(void);
gfp_t lupos_objpool_gfp(gfp_t gfp);
void *lupos_objpool_alloc_array(size_t size, gfp_t gfp);
void *lupos_objpool_alloc_slot(size_t size, gfp_t gfp, unsigned int cpu);
void lupos_objpool_ref_set(struct objpool_head *pool, int n);
bool lupos_objpool_ref_sub_and_test(struct objpool_head *pool, int n);
void *lupos_objpool_pop(struct objpool_head *pool);

static_assert(offsetof(struct objpool_slot, entries) == 16);
static_assert(offsetof(struct objpool_head, gfp) == 16);
static_assert(offsetof(struct objpool_head, ref) == 20);
static_assert(sizeof(refcount_t) == 4);
static_assert(offsetof(struct objpool_head, cpu_slots) == 32);
static_assert(offsetof(struct objpool_head, context) == 48);
static_assert(sizeof(struct objpool_head) == 56);
static_assert(OBJPOOL_NR_OBJECT_MAX == 1UL << 24);
static_assert(OBJPOOL_OBJECT_SIZE_MAX == 1UL << 16);

bool lupos_objpool_cpu_possible(unsigned int cpu)
{
	return cpu_possible(cpu);
}

unsigned int lupos_objpool_nr_cpus(void)
{
	return nr_cpu_ids;
}

unsigned int lupos_objpool_nr_possible_cpus(void)
{
	return num_possible_cpus();
}

gfp_t lupos_objpool_gfp(gfp_t gfp)
{
	return gfp & ~__GFP_ZERO;
}

void *lupos_objpool_alloc_array(size_t size, gfp_t gfp)
{
	return kzalloc(size, gfp);
}

/*
 * in default vmalloc is used to reduce the pressure of kernel slab system. as we
 * know, mimimal size of vmalloc is one page since vmalloc would always align the
 * requested size to page size.
 * but if vmalloc fails or it is not available (e.g. GFP_ATOMIC) allocate percpu
 * slot with kmalloc.
 */
void *lupos_objpool_alloc_slot(size_t size, gfp_t gfp, unsigned int cpu)
{
	void *slot = NULL;

	if ((gfp & (GFP_ATOMIC | GFP_KERNEL)) != GFP_ATOMIC)
		slot = __vmalloc_node(size, sizeof(void *), gfp,
				      cpu_to_node(cpu),
				      __builtin_return_address(0));
	if (!slot)
		slot = kmalloc_node(size, gfp, cpu_to_node(cpu));
	return slot;
}

void lupos_objpool_ref_set(struct objpool_head *pool, int n)
{
	refcount_set(&pool->ref, n);
}

bool lupos_objpool_ref_sub_and_test(struct objpool_head *pool, int n)
{
	return refcount_sub_and_test(n, &pool->ref);
}

void *lupos_objpool_pop(struct objpool_head *pool)
{
	return objpool_pop(pool);
}
