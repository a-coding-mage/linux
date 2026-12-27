// SPDX-License-Identifier: GPL-2.0-only
/*
 * Native leaves for the Rust per-CPU reader-writer semaphores: the allocator, the lock of
 * the wait queue, the state of the tasks and the tracepoints. The semaphores are in
 * kernel/locking/percpu-rwsem.rs.
 */

#include <linux/build_bug.h>
#include <linux/percpu.h>
#include <linux/percpu-rwsem.h>
#include <linux/rcuwait.h>
#include <linux/sched.h>
#include <linux/sched/debug.h>
#include <linux/sched/task.h>
#include <linux/wait.h>
#include <trace/events/lock.h>

static_assert(TASK_RUNNING == 0 && TASK_UNINTERRUPTIBLE == 2 && TASK_NORMAL == 3);
static_assert(TASK_FREEZABLE == 0x2000);
static_assert(WQ_FLAG_EXCLUSIVE == 1 && WQ_FLAG_CUSTOM == 4);
static_assert(sizeof(struct rcuwait) == sizeof(void *));

/* In kernel/locking/percpu-rwsem.rs */
bool lupos_pcpu_rwsem_no_readers(struct percpu_rw_semaphore *sem);

unsigned int __percpu *lupos_pcpu_rwsem_alloc(void);
void lupos_pcpu_rwsem_init_wait(struct percpu_rw_semaphore *sem);
void lupos_pcpu_rwsem_might_sleep(void);
void lupos_pcpu_rwsem_preempt_disable(void);
void lupos_pcpu_rwsem_preempt_enable(void);
void lupos_pcpu_rwsem_lock(struct percpu_rw_semaphore *sem);
void lupos_pcpu_rwsem_unlock(struct percpu_rw_semaphore *sem);
struct task_struct *lupos_pcpu_rwsem_current(void);
void lupos_pcpu_rwsem_set_state(unsigned int state);
void lupos_pcpu_rwsem_get_task(struct task_struct *task);
void lupos_pcpu_rwsem_wake_put(struct task_struct *task);
void lupos_pcpu_rwsem_wait_for_readers(struct percpu_rw_semaphore *sem);
void lupos_pcpu_rwsem_wait_begin(struct percpu_rw_semaphore *sem, bool reader);
void lupos_pcpu_rwsem_wait_end(struct percpu_rw_semaphore *sem);
void lupos_pcpu_rwsem_trace_write(struct percpu_rw_semaphore *sem);
void lupos_pcpu_rwsem_trace_read(struct percpu_rw_semaphore *sem);

unsigned int __percpu *lupos_pcpu_rwsem_alloc(void)
{
	return alloc_percpu(unsigned int);
}

void lupos_pcpu_rwsem_init_wait(struct percpu_rw_semaphore *sem)
{
	init_waitqueue_head(&sem->waiters);
}

void __sched lupos_pcpu_rwsem_might_sleep(void)
{
	might_sleep();
}

void lupos_pcpu_rwsem_preempt_disable(void)
{
	preempt_disable();
}

void lupos_pcpu_rwsem_preempt_enable(void)
{
	preempt_enable();
}

void lupos_pcpu_rwsem_lock(struct percpu_rw_semaphore *sem)
	__context_unsafe(/* Rust unlocks */)
{
	spin_lock_irq(&sem->waiters.lock);
}

void lupos_pcpu_rwsem_unlock(struct percpu_rw_semaphore *sem)
	__context_unsafe(/* Rust locks */)
{
	spin_unlock_irq(&sem->waiters.lock);
}

struct task_struct *lupos_pcpu_rwsem_current(void)
{
	return current;
}

void lupos_pcpu_rwsem_set_state(unsigned int state)
{
	if (state == TASK_RUNNING)
		__set_current_state(TASK_RUNNING);
	else
		set_current_state(state);
}

void lupos_pcpu_rwsem_get_task(struct task_struct *task)
{
	get_task_struct(task);
}

void lupos_pcpu_rwsem_wake_put(struct task_struct *task)
{
	wake_up_process(task);
	put_task_struct(task);
}

void __sched lupos_pcpu_rwsem_wait_for_readers(struct percpu_rw_semaphore *sem)
{
	rcuwait_wait_event(&sem->writer, lupos_pcpu_rwsem_no_readers(sem),
			   TASK_UNINTERRUPTIBLE);
}

void lupos_pcpu_rwsem_wait_begin(struct percpu_rw_semaphore *sem, bool reader)
{
	trace_contention_begin(sem, LCB_F_PERCPU | (reader ? LCB_F_READ : LCB_F_WRITE));
}

void lupos_pcpu_rwsem_wait_end(struct percpu_rw_semaphore *sem)
{
	trace_contention_end(sem, 0);
}

void lupos_pcpu_rwsem_trace_write(struct percpu_rw_semaphore *sem)
{
	if (trace_contended_release_enabled() && wq_has_sleeper(&sem->waiters))
		trace_call__contended_release(sem);
}

void lupos_pcpu_rwsem_trace_read(struct percpu_rw_semaphore *sem)
{
	lockdep_assert_preemption_disabled();
	if (trace_contended_release_enabled() && rcuwait_active(&sem->writer))
		trace_call__contended_release(sem);
}
