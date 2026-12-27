// SPDX-License-Identifier: GPL-2.0-only
/*
 * Native leaves for the Rust CPU affinity maps: the allocator, the reference
 * count, the CPU topology and a message. The maps are in lib/cpu_rmap.rs.
 */
#include <linux/build_bug.h>
#include <linux/cpu_rmap.h>
#include <linux/kref.h>
#include <linux/printk.h>
#include <linux/slab.h>
#include <linux/stddef.h>
#include <linux/topology.h>

void *lupos_cpu_rmap_zalloc(size_t size, gfp_t gfp);
void *lupos_cpu_rmap_zalloc_kernel(size_t size);
void lupos_cpu_rmap_ref_init(struct cpu_rmap *rmap);
void lupos_cpu_rmap_ref_get(struct cpu_rmap *rmap);
bool lupos_cpu_rmap_ref_put(struct cpu_rmap *rmap);
const unsigned long *lupos_cpu_rmap_neighbours(unsigned int cpu,
					       unsigned int dist);
void lupos_cpu_rmap_warn(int rc);

static_assert(offsetof(struct cpu_rmap, refcount) == 0);
static_assert(sizeof(struct kref) == 4);
static_assert(offsetof(struct cpu_rmap, size) == 4);
static_assert(offsetof(struct cpu_rmap, obj) == 8);
static_assert(offsetof(struct cpu_rmap, near) == 16);
static_assert(offsetof(struct cpu_rmap, near[1].dist) == 22);

void *lupos_cpu_rmap_zalloc(size_t size, gfp_t gfp)
{
	return kzalloc(size, gfp);
}

void *lupos_cpu_rmap_zalloc_kernel(size_t size)
{
	return kzalloc(size, GFP_KERNEL);
}

void lupos_cpu_rmap_ref_init(struct cpu_rmap *rmap)
{
	kref_init(&rmap->refcount);
}

void lupos_cpu_rmap_ref_get(struct cpu_rmap *rmap)
{
	kref_get(&rmap->refcount);
}

bool lupos_cpu_rmap_ref_put(struct cpu_rmap *rmap)
{
	return refcount_dec_and_test(&rmap->refcount.refcount);
}

const unsigned long *lupos_cpu_rmap_neighbours(unsigned int cpu,
					       unsigned int dist)
{
	switch (dist) {
	case 1:
		return cpumask_bits(topology_sibling_cpumask(cpu));
	case 2:
		return cpumask_bits(topology_core_cpumask(cpu));
	default:
		return cpumask_bits(cpumask_of_node(cpu_to_node(cpu)));
	}
}

void lupos_cpu_rmap_warn(int rc)
{
	pr_warn("irq_cpu_rmap_notify: update failed: %d\n", rc);
}
