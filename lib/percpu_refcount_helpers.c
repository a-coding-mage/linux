// SPDX-License-Identifier: GPL-2.0-only
/*
 * Native leaves for the Rust per-CPU reference counts: the allocator, the lock,
 * the wait queue, RCU and the messages. The counts are in lib/percpu-refcount.rs.
 */
#define pr_fmt(fmt) "%s: " fmt, __func__

#include <linux/build_bug.h>
#include <linux/kernel.h>
#include <linux/mm.h>
#include <linux/percpu-refcount.h>
#include <linux/sched.h>
#include <linux/slab.h>
#include <linux/stddef.h>
#include <linux/wait.h>

unsigned long __percpu *lupos_percpu_ref_alloc_count(gfp_t gfp);
struct percpu_ref_data *lupos_percpu_ref_alloc_data(gfp_t gfp);
unsigned long lupos_percpu_ref_lock(void);
void lupos_percpu_ref_unlock(unsigned long flags);
void lupos_percpu_ref_wait_locked(struct percpu_ref_data *data);
void lupos_percpu_ref_wait(struct percpu_ref *ref);
void lupos_percpu_ref_wake(void);
void lupos_percpu_ref_call_rcu(struct percpu_ref_data *data,
			       rcu_callback_t func);
void lupos_percpu_ref_get(struct percpu_ref *ref);
void lupos_percpu_ref_put(struct percpu_ref *ref);
void lupos_percpu_ref_debug(struct percpu_ref_data *data, unsigned long count);
void lupos_percpu_ref_underflow(struct percpu_ref_data *data);
void lupos_percpu_ref_warn_killed(struct percpu_ref *ref);

static_assert(__PERCPU_REF_ATOMIC == 1 && __PERCPU_REF_DEAD == 2);
static_assert(__PERCPU_REF_FLAG_BITS == 2);
static_assert(PERCPU_REF_INIT_ATOMIC == 1 && PERCPU_REF_INIT_DEAD == 2);
static_assert(PERCPU_REF_ALLOW_REINIT == 4);
static_assert(offsetof(struct percpu_ref, data) == 8);
static_assert(sizeof(struct percpu_ref) == 16);
static_assert(offsetof(struct percpu_ref_data, release) == 8);
static_assert(offsetof(struct percpu_ref_data, confirm_switch) == 16);
static_assert(offsetof(struct percpu_ref_data, rcu) == 32);
static_assert(sizeof(struct rcu_head) == 16);
static_assert(offsetof(struct percpu_ref_data, ref) == 48);
static_assert(sizeof(struct percpu_ref_data) == 56);

static DEFINE_SPINLOCK(percpu_ref_switch_lock);
static DECLARE_WAIT_QUEUE_HEAD(percpu_ref_switch_waitq);

unsigned long __percpu *lupos_percpu_ref_alloc_count(gfp_t gfp)
{
	size_t align = max_t(size_t, 1 << __PERCPU_REF_FLAG_BITS,
			     __alignof__(unsigned long));

	return __alloc_percpu_gfp(sizeof(unsigned long), align, gfp);
}

struct percpu_ref_data *lupos_percpu_ref_alloc_data(gfp_t gfp)
{
	return kzalloc_obj(struct percpu_ref_data, gfp);
}

unsigned long lupos_percpu_ref_lock(void)
	__context_unsafe(/* Rust unlocks */)
{
	unsigned long flags;

	spin_lock_irqsave(&percpu_ref_switch_lock, flags);
	return flags;
}

void lupos_percpu_ref_unlock(unsigned long flags)
	__context_unsafe(/* Rust locks */)
{
	spin_unlock_irqrestore(&percpu_ref_switch_lock, flags);
}

void lupos_percpu_ref_wait_locked(struct percpu_ref_data *data)
	__context_unsafe(/* Rust locks */)
{
	lockdep_assert_held(&percpu_ref_switch_lock);

	wait_event_lock_irq(percpu_ref_switch_waitq, !data->confirm_switch,
			    percpu_ref_switch_lock);
}

void lupos_percpu_ref_wait(struct percpu_ref *ref)
{
	wait_event(percpu_ref_switch_waitq, !ref->data->confirm_switch);
}

void lupos_percpu_ref_wake(void)
{
	wake_up_all(&percpu_ref_switch_waitq);
}

void lupos_percpu_ref_call_rcu(struct percpu_ref_data *data,
			       rcu_callback_t func)
{
	call_rcu_hurry(&data->rcu, func);
}

void lupos_percpu_ref_get(struct percpu_ref *ref)
{
	percpu_ref_get(ref);
}

void lupos_percpu_ref_put(struct percpu_ref *ref)
{
	percpu_ref_put(ref);
}

void lupos_percpu_ref_debug(struct percpu_ref_data *data, unsigned long count)
{
	pr_debug("global %lu percpu %lu\n",
		 atomic_long_read(&data->count), count);
}

void lupos_percpu_ref_underflow(struct percpu_ref_data *data)
{
	static atomic_t underflows;

	WARN_ONCE(1, "percpu ref (%ps) <= 0 (%ld) after switching to atomic",
		  data->release, atomic_long_read(&data->count));
	if (atomic_inc_return(&underflows) < 4) {
		pr_err("%s(): percpu_ref underflow", __func__);
		mem_dump_obj(data);
	}
}

void lupos_percpu_ref_warn_killed(struct percpu_ref *ref)
{
	WARN_ONCE(1, "%s called more than once on %ps!",
		  "percpu_ref_kill_and_confirm", ref->data->release);
}
