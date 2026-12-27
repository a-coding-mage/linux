// SPDX-License-Identifier: GPL-2.0
/*
 * Native leaves for the Rust task_exec_state: the cache, reference counts, the current task
 * and the checks of locks. The states are managed in kernel/exec_state.rs.
 */

#include <linux/build_bug.h>
#include <linux/init.h>
#include <linux/rcupdate.h>
#include <linux/refcount.h>
#include <linux/sched.h>
#include <linux/sched/coredump.h>
#include <linux/sched/exec_state.h>
#include <linux/sched/signal.h>
#include <linux/slab.h>
#include <linux/user_namespace.h>

/* The structure in exec_state.rs */
static_assert(offsetof(struct task_exec_state, count) == 0);
static_assert(offsetof(struct task_exec_state, dumpable) == 4);
static_assert(sizeof_field(struct task_exec_state, dumpable) == 4);
static_assert(offsetof(struct task_exec_state, user_ns) == 8);
static_assert(offsetof(struct task_exec_state, rcu) == 16);
static_assert(sizeof(struct task_exec_state) == 32);
static_assert(TASK_DUMPABLE_OFF == 0 && TASK_DUMPABLE_ROOT == 2);

struct kmem_cache *lupos_exec_state_create_cache(void);
struct task_exec_state *lupos_exec_state_alloc(struct kmem_cache *cache);
struct user_namespace *lupos_exec_state_get_ns(struct user_namespace *ns);
void lupos_exec_state_put_ns(struct user_namespace *ns);
bool lupos_exec_state_put(refcount_t *count);
struct task_struct *lupos_exec_state_current(void);
struct task_exec_state *lupos_exec_state_of(const struct task_struct *tsk);
void lupos_exec_state_assert_locked(struct task_struct *tsk);
void lupos_exec_state_rcu_lock(void);
void lupos_exec_state_rcu_unlock(void);
struct task_exec_state *lupos_exec_state_rcu_deref(struct task_struct *tsk);

struct kmem_cache * __init lupos_exec_state_create_cache(void)
{
	return kmem_cache_create("task_exec_state",
			sizeof(struct task_exec_state), 0,
			SLAB_HWCACHE_ALIGN | SLAB_PANIC | SLAB_ACCOUNT,
			NULL);
}

struct task_exec_state *lupos_exec_state_alloc(struct kmem_cache *cache)
{
	return kmem_cache_alloc(cache, GFP_KERNEL);
}

struct user_namespace *lupos_exec_state_get_ns(struct user_namespace *ns)
{
	return get_user_ns(ns);
}

void lupos_exec_state_put_ns(struct user_namespace *ns)
{
	put_user_ns(ns);
}

bool lupos_exec_state_put(refcount_t *count)
{
	return refcount_dec_and_test(count);
}

struct task_struct *lupos_exec_state_current(void)
{
	return current;
}

struct task_exec_state *lupos_exec_state_of(const struct task_struct *tsk)
{
	return rcu_dereference_check(tsk->exec_state, lockdep_is_held(&tsk->alloc_lock));
}

void lupos_exec_state_assert_locked(struct task_struct *tsk)
{
	lockdep_assert_held(&tsk->alloc_lock);
	lockdep_assert_held_write(&tsk->signal->exec_update_lock);
}

void lupos_exec_state_rcu_lock(void)
	__context_unsafe(/* released by lupos_exec_state_rcu_unlock() */)
{
	rcu_read_lock();
}

void lupos_exec_state_rcu_unlock(void)
	__context_unsafe(/* acquired by lupos_exec_state_rcu_lock() */)
{
	rcu_read_unlock();
}

struct task_exec_state *lupos_exec_state_rcu_deref(struct task_struct *tsk)
	__context_unsafe(/* called in an RCU section */)
{
	return rcu_dereference(tsk->exec_state);
}
