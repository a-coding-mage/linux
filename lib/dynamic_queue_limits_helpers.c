// SPDX-License-Identifier: GPL-2.0
/*
 * Native leaf for the Rust dynamic byte queue limits: the trace event. The
 * limits are in lib/dynamic_queue_limits.rs.
 */
#include <linux/build_bug.h>
#include <linux/compiler.h>
#include <linux/jiffies.h>
#include <linux/dynamic_queue_limits.h>
#include <linux/stddef.h>
#include <trace/events/napi.h>

void lupos_dql_trace_stall(struct dql *dql, unsigned long len,
			   unsigned long now);

static_assert(offsetof(struct dql, stall_thrs) == 12);
static_assert(offsetof(struct dql, history_head) == 16);
static_assert(offsetof(struct dql, history) == 24);
static_assert(offsetof(struct dql, limit) == 64);
static_assert(offsetof(struct dql, lowest_slack) == 84);
static_assert(offsetof(struct dql, slack_start_time) == 88);
static_assert(offsetof(struct dql, slack_hold_time) == 104);
static_assert(offsetof(struct dql, stall_max) == 108);
static_assert(offsetof(struct dql, last_reap) == 112);
static_assert(offsetof(struct dql, stall_cnt) == 120);
static_assert(sizeof(struct dql) == 128);

void lupos_dql_trace_stall(struct dql *dql, unsigned long len,
			   unsigned long now)
{
	trace_dql_stall_detected(dql->stall_thrs, len,
				 dql->last_reap, dql->history_head,
				 now, dql->history);
}
