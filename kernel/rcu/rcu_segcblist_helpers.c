// SPDX-License-Identifier: GPL-2.0+
/*
 * Native leaves for the Rust segmented callback lists of RCU: the warning and the check of
 * lockdep. The lists are in kernel/rcu/rcu_segcblist.rs.
 */

#include <linux/build_bug.h>
#include <linux/cpu.h>
#include <linux/interrupt.h>
#include <linux/kernel.h>
#include <linux/types.h>

#include "rcu.h"
#include "rcu_segcblist.h"

static_assert(RCU_DONE_TAIL == 0 && RCU_WAIT_TAIL == 1 && RCU_NEXT_READY_TAIL == 2);
static_assert(RCU_NEXT_TAIL == 3 && RCU_CBLIST_NSEGS == 4);
static_assert(SEGCBLIST_ENABLED == 1 && RCU_GET_STATE_NOT_TRACKED == 2);
static_assert(sizeof_field(struct rcu_segcblist, len) == sizeof(long));

void lupos_segcblist_warn(void);
void lupos_segcblist_assert_cpus_held(void);

void lupos_segcblist_warn(void)
{
	WARN_ON_ONCE(1);
}

void lupos_segcblist_assert_cpus_held(void)
{
	lockdep_assert_cpus_held();
}
