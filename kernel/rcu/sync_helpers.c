// SPDX-License-Identifier: GPL-2.0+
/*
 * Native leaves for the Rust rcu_sync: the wait queue and its lock. The states are in
 * kernel/rcu/sync.rs.
 */

#include <linux/rcu_sync.h>
#include <linux/sched.h>
#include <linux/wait.h>

/* In kernel/rcu/sync.rs */
#define GP_PASSED 2

void lupos_rcu_sync_call(struct rcu_sync *rsp, rcu_callback_t func);
void lupos_rcu_sync_init_wait(struct rcu_sync *rsp);
void lupos_rcu_sync_lock_irq(struct rcu_sync *rsp);
void lupos_rcu_sync_unlock_irq(struct rcu_sync *rsp);
unsigned long lupos_rcu_sync_lock_irqsave(struct rcu_sync *rsp);
void lupos_rcu_sync_unlock_irqrestore(struct rcu_sync *rsp, unsigned long flags);
void lupos_rcu_sync_wake_locked(struct rcu_sync *rsp);
void lupos_rcu_sync_wait(struct rcu_sync *rsp);

void lupos_rcu_sync_call(struct rcu_sync *rsp, rcu_callback_t func)
{
	call_rcu_hurry(&rsp->cb_head, func);
}

void lupos_rcu_sync_init_wait(struct rcu_sync *rsp)
{
	init_waitqueue_head(&rsp->gp_wait);
}

void lupos_rcu_sync_lock_irq(struct rcu_sync *rsp)
	__context_unsafe(/* Rust unlocks */)
{
	spin_lock_irq(&rsp->gp_wait.lock);
}

void lupos_rcu_sync_unlock_irq(struct rcu_sync *rsp)
	__context_unsafe(/* Rust locks */)
{
	spin_unlock_irq(&rsp->gp_wait.lock);
}

unsigned long lupos_rcu_sync_lock_irqsave(struct rcu_sync *rsp)
	__context_unsafe(/* Rust unlocks */)
{
	unsigned long flags;

	spin_lock_irqsave(&rsp->gp_wait.lock, flags);
	return flags;
}

void lupos_rcu_sync_unlock_irqrestore(struct rcu_sync *rsp, unsigned long flags)
	__context_unsafe(/* Rust locks */)
{
	spin_unlock_irqrestore(&rsp->gp_wait.lock, flags);
}

void lupos_rcu_sync_wake_locked(struct rcu_sync *rsp)
{
	wake_up_locked(&rsp->gp_wait);
}

void lupos_rcu_sync_wait(struct rcu_sync *rsp)
{
	wait_event(rsp->gp_wait, READ_ONCE(rsp->gp_state) >= GP_PASSED);
}
