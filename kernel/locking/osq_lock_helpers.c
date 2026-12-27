// SPDX-License-Identifier: GPL-2.0
/*
 * Native leaves for the Rust queue of optimistic spinners: the nodes of the CPUs and the
 * check whether to stop waiting. The queue is in kernel/locking/osq_lock.rs.
 */

#include <linux/build_bug.h>
#include <linux/percpu.h>
#include <linux/sched.h>
#include <linux/osq_lock.h>

/* The same as Node in kernel/locking/osq_lock.rs */
struct lupos_osq_node {
	struct lupos_osq_node *next, *prev;
	int locked;
	int cpu;
};

static_assert(OSQ_UNLOCKED_VAL == 0);
static_assert(sizeof(struct lupos_osq_node) == 24);

DECLARE_PER_CPU_SHARED_ALIGNED(struct lupos_osq_node, lupos_osq_node);
DEFINE_PER_CPU_SHARED_ALIGNED(struct lupos_osq_node, lupos_osq_node);

bool lupos_osq_stop_waiting(int cpu);

bool lupos_osq_stop_waiting(int cpu)
{
	return need_resched() || vcpu_is_preempted(cpu);
}
