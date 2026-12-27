// SPDX-License-Identifier: GPL-2.0-only
/*
 * Native leaves for the Rust counting semaphores: the lock, the state of the task, the
 * tracepoints and the hung task detector. The semaphores are in
 * kernel/locking/semaphore.rs.
 */

#include <linux/build_bug.h>
#include <linux/hung_task.h>
#include <linux/kernel.h>
#include <linux/sched.h>
#include <linux/sched/debug.h>
#include <linux/sched/signal.h>
#include <linux/sched/wake_q.h>
#include <linux/semaphore.h>
#include <linux/spinlock.h>
#include <trace/events/lock.h>

static_assert(TASK_INTERRUPTIBLE == 1 && TASK_UNINTERRUPTIBLE == 2 && TASK_KILLABLE == 0x102);
static_assert(EINTR == 4 && ETIME == 62);

void lupos_semaphore_might_sleep(void);
unsigned long lupos_semaphore_lock(struct semaphore *sem);
void lupos_semaphore_unlock(struct semaphore *sem, unsigned long flags);
void lupos_semaphore_unlock_wake(struct semaphore *sem, unsigned long flags,
				 struct task_struct *task);
void lupos_semaphore_unlock_irq(struct semaphore *sem);
void lupos_semaphore_lock_irq(struct semaphore *sem);
struct task_struct *lupos_semaphore_current(void);
bool lupos_semaphore_signal_pending(unsigned int state);
void lupos_semaphore_set_state(unsigned int state);
void lupos_semaphore_wait_begin(struct semaphore *sem);
void lupos_semaphore_wait_end(struct semaphore *sem, int ret);

void __sched lupos_semaphore_might_sleep(void)
{
	might_sleep();
}

unsigned long __sched lupos_semaphore_lock(struct semaphore *sem)
	__context_unsafe(/* Rust unlocks */)
{
	unsigned long flags;

	raw_spin_lock_irqsave(&sem->lock, flags);
	return flags;
}

void __sched lupos_semaphore_unlock(struct semaphore *sem, unsigned long flags)
	__context_unsafe(/* Rust locks */)
{
	raw_spin_unlock_irqrestore(&sem->lock, flags);
}

/* The end of up() if a task waits */
void __sched lupos_semaphore_unlock_wake(struct semaphore *sem, unsigned long flags,
					 struct task_struct *task)
	__context_unsafe(/* Rust locks */)
{
	DEFINE_WAKE_Q(wake_q);

	wake_q_add(&wake_q, task);

	if (trace_contended_release_enabled() && !wake_q_empty(&wake_q))
		trace_call__contended_release(sem);

	raw_spin_unlock_irqrestore(&sem->lock, flags);
	if (!wake_q_empty(&wake_q))
		wake_up_q(&wake_q);
}

void __sched lupos_semaphore_unlock_irq(struct semaphore *sem)
	__context_unsafe(/* Rust locks */)
{
	raw_spin_unlock_irq(&sem->lock);
}

void __sched lupos_semaphore_lock_irq(struct semaphore *sem)
	__context_unsafe(/* Rust unlocks */)
{
	raw_spin_lock_irq(&sem->lock);
}

struct task_struct * __sched lupos_semaphore_current(void)
{
	return current;
}

bool __sched lupos_semaphore_signal_pending(unsigned int state)
{
	return signal_pending_state(state, current);
}

void __sched lupos_semaphore_set_state(unsigned int state)
{
	__set_current_state(state);
}

void __sched lupos_semaphore_wait_begin(struct semaphore *sem)
{
	hung_task_set_blocker(sem, BLOCKER_TYPE_SEM);
	trace_contention_begin(sem, 0);
}

void __sched lupos_semaphore_wait_end(struct semaphore *sem, int ret)
{
	trace_contention_end(sem, ret);
	hung_task_clear_blocker();
}
