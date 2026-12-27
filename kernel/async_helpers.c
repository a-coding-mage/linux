// SPDX-License-Identifier: GPL-2.0-only
/*
 * Native leaves for the Rust asynchronous function calls: the allocator, the lock, the
 * wait queue, the workqueue and the messages. The calls are in kernel/async.rs.
 */

#include <linux/async.h>
#include <linux/build_bug.h>
#include <linux/device.h>
#include <linux/ktime.h>
#include <linux/sched.h>
#include <linux/slab.h>
#include <linux/wait.h>
#include <linux/workqueue.h>

#include "workqueue_internal.h"

static_assert(sizeof(struct async_domain) == 24);
static_assert(offsetof(struct async_domain, pending) == 0);

/* In kernel/async.rs */
async_cookie_t lupos_async_lowest(struct async_domain *domain);

void *lupos_async_zalloc(size_t size, gfp_t gfp);
unsigned long lupos_async_lock(void);
void lupos_async_unlock(unsigned long flags);
void lupos_async_init_work(struct work_struct *work, work_func_t func);
void lupos_async_wake(void);
void lupos_async_wait(async_cookie_t cookie, struct async_domain *domain);
int lupos_async_node(struct device *dev);
work_func_t lupos_async_worker_function(void);
struct workqueue_struct *lupos_async_alloc_workqueue(void);
s64 lupos_async_debug_call(async_cookie_t cookie, async_func_t func);
void lupos_async_debug_return(async_cookie_t cookie, async_func_t func, s64 start);

static DEFINE_SPINLOCK(async_lock);
static DECLARE_WAIT_QUEUE_HEAD(async_done);

static long long microseconds_since(ktime_t start)
{
	ktime_t now = ktime_get();

	return ktime_to_ns(ktime_sub(now, start)) >> 10;
}

void *lupos_async_zalloc(size_t size, gfp_t gfp)
{
	return kzalloc(size, gfp);
}

unsigned long lupos_async_lock(void)
	__context_unsafe(/* Rust unlocks */)
{
	unsigned long flags;

	spin_lock_irqsave(&async_lock, flags);
	return flags;
}

void lupos_async_unlock(unsigned long flags)
	__context_unsafe(/* Rust locks */)
{
	spin_unlock_irqrestore(&async_lock, flags);
}

void lupos_async_init_work(struct work_struct *work, work_func_t func)
{
	INIT_WORK(work, func);
}

void lupos_async_wake(void)
{
	wake_up(&async_done);
}

void lupos_async_wait(async_cookie_t cookie, struct async_domain *domain)
{
	ktime_t starttime;

	pr_debug("async_waiting @ %i\n", task_pid_nr(current));
	starttime = ktime_get();

	wait_event(async_done, lupos_async_lowest(domain) >= cookie);

	pr_debug("async_continuing @ %i after %lli usec\n", task_pid_nr(current),
		 microseconds_since(starttime));
}

int lupos_async_node(struct device *dev)
{
	return dev_to_node(dev);
}

/* What the current task runs, if it is a worker */
work_func_t lupos_async_worker_function(void)
{
	struct worker *worker = current_wq_worker();

	return worker ? worker->current_func : NULL;
}

struct workqueue_struct * __init lupos_async_alloc_workqueue(void)
{
	struct workqueue_struct *async_wq;

	async_wq = alloc_workqueue("async", WQ_UNBOUND, 0);
	BUG_ON(!async_wq);
	workqueue_set_min_active(async_wq, WQ_DFL_ACTIVE);
	return async_wq;
}

s64 lupos_async_debug_call(async_cookie_t cookie, async_func_t func)
{
	pr_debug("calling  %lli_%pS @ %i\n", (long long)cookie, func, task_pid_nr(current));
	return ktime_get();
}

void lupos_async_debug_return(async_cookie_t cookie, async_func_t func, s64 start)
{
	pr_debug("initcall %lli_%pS returned after %lld usecs\n", (long long)cookie, func,
		 microseconds_since(start));
}
