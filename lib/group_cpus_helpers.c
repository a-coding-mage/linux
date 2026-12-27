// SPDX-License-Identifier: GPL-2.0
/*
 * Native leaves for the Rust grouping of CPUs: the allocator, the nodes and the topology.
 * The algorithm is in lib/group_cpus.rs.
 */
#include <linux/cpumask.h>
#include <linux/nodemask.h>
#include <linux/slab.h>
#include <linux/topology.h>

void *lupos_group_cpus_zalloc(size_t nr, size_t size);
unsigned int lupos_group_cpus_nr_nodes(void);
const nodemask_t *lupos_group_cpus_nodes(void);
unsigned int lupos_group_cpus_to_node(unsigned int cpu);
const struct cpumask *lupos_group_cpus_siblings(unsigned int cpu);
const struct cpumask *lupos_group_cpus_cluster(unsigned int cpu);

void *lupos_group_cpus_zalloc(size_t nr, size_t size)
{
	return kcalloc(nr, size, GFP_KERNEL);
}

unsigned int lupos_group_cpus_nr_nodes(void)
{
	return nr_node_ids;
}

const nodemask_t *lupos_group_cpus_nodes(void)
{
	return &node_states[N_POSSIBLE];
}

unsigned int lupos_group_cpus_to_node(unsigned int cpu)
{
	return cpu_to_node(cpu);
}

const struct cpumask *lupos_group_cpus_siblings(unsigned int cpu)
{
	return topology_sibling_cpumask(cpu);
}

const struct cpumask *lupos_group_cpus_cluster(unsigned int cpu)
{
	return topology_cluster_cpumask(cpu);
}
