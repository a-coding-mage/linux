// SPDX-License-Identifier: GPL-2.0-only
/*
 * Native leaves for the Rust UTS namespaces: the allocator, the names, references,
 * permissions and the table for /proc. The namespaces are in kernel/utsname.rs.
 */

#include <linux/build_bug.h>
#include <linux/cred.h>
#include <linux/err.h>
#include <linux/export.h>
#include <linux/nstree.h>
#include <linux/proc_ns.h>
#include <linux/sched/task.h>
#include <linux/slab.h>
#include <linux/user_namespace.h>
#include <linux/uts.h>
#include <linux/utsname.h>

static_assert(CLONE_NEWUTS == 0x04000000);

/* In kernel/utsname.rs */
struct ns_common *lupos_utsns_get(struct task_struct *task);
void lupos_utsns_put(struct ns_common *ns);
int lupos_utsns_install(struct nsset *nsset, struct ns_common *new);
struct user_namespace *lupos_utsns_owner(struct ns_common *ns);

struct ucounts *lupos_utsname_inc(struct user_namespace *ns);
void lupos_utsname_dec(struct ucounts *ucounts);
struct uts_namespace *lupos_utsname_alloc(void);
void lupos_utsname_free(struct uts_namespace *ns);
int lupos_utsname_init_common(struct uts_namespace *ns);
void lupos_utsname_set(struct uts_namespace *ns, struct ucounts *ucounts,
		       struct user_namespace *user_ns, struct uts_namespace *old_ns);
void lupos_utsname_tree_add(struct uts_namespace *ns);
void lupos_utsname_tree_remove(struct uts_namespace *ns);
void lupos_utsname_get(struct uts_namespace *ns);
void lupos_utsname_put(struct uts_namespace *ns);
struct ucounts *lupos_utsname_ucounts(struct uts_namespace *ns);
struct user_namespace *lupos_utsname_user_ns(struct uts_namespace *ns);
void lupos_utsname_release(struct uts_namespace *ns);
struct ns_common *lupos_utsname_common(struct uts_namespace *ns);
struct uts_namespace *lupos_utsname_from_common(struct ns_common *ns);
struct nsproxy *lupos_utsname_lock_task(struct task_struct *task);
void lupos_utsname_unlock_task(struct task_struct *task);
bool lupos_utsname_admin(struct user_namespace *ns);
struct user_namespace *lupos_utsname_nsset_user_ns(struct nsset *nsset);
void __noreturn lupos_utsname_bug(void);

static struct kmem_cache *uts_ns_cache __ro_after_init;

struct ucounts *lupos_utsname_inc(struct user_namespace *ns)
{
	return inc_ucount(ns, current_euid(), UCOUNT_UTS_NAMESPACES);
}

void lupos_utsname_dec(struct ucounts *ucounts)
{
	dec_ucount(ucounts, UCOUNT_UTS_NAMESPACES);
}

struct uts_namespace *lupos_utsname_alloc(void)
{
	return kmem_cache_zalloc(uts_ns_cache, GFP_KERNEL);
}

void lupos_utsname_free(struct uts_namespace *ns)
{
	kmem_cache_free(uts_ns_cache, ns);
}

int lupos_utsname_init_common(struct uts_namespace *ns)
{
	return ns_common_init(ns);
}

void lupos_utsname_set(struct uts_namespace *ns, struct ucounts *ucounts,
		       struct user_namespace *user_ns, struct uts_namespace *old_ns)
{
	ns->ucounts = ucounts;
	down_read(&uts_sem);
	memcpy(&ns->name, &old_ns->name, sizeof(ns->name));
	ns->user_ns = get_user_ns(user_ns);
	up_read(&uts_sem);
}

void lupos_utsname_tree_add(struct uts_namespace *ns)
{
	ns_tree_add(ns);
}

void lupos_utsname_tree_remove(struct uts_namespace *ns)
{
	ns_tree_remove(ns);
}

void lupos_utsname_get(struct uts_namespace *ns)
{
	get_uts_ns(ns);
}

void lupos_utsname_put(struct uts_namespace *ns)
{
	put_uts_ns(ns);
}

struct ucounts *lupos_utsname_ucounts(struct uts_namespace *ns)
{
	return ns->ucounts;
}

struct user_namespace *lupos_utsname_user_ns(struct uts_namespace *ns)
{
	return ns->user_ns;
}

/* The last part of free_uts_ns() */
void lupos_utsname_release(struct uts_namespace *ns)
{
	put_user_ns(ns->user_ns);
	ns_common_free(ns);
	/* Concurrent nstree traversal depends on a grace period. */
	kfree_rcu(ns, ns.ns_rcu);
}

struct ns_common *lupos_utsname_common(struct uts_namespace *ns)
{
	return &ns->ns;
}

struct uts_namespace *lupos_utsname_from_common(struct ns_common *ns)
{
	return to_uts_ns(ns);
}

struct nsproxy *lupos_utsname_lock_task(struct task_struct *task)
	__context_unsafe(/* Rust unlocks */)
{
	task_lock(task);
	return task->nsproxy;
}

void lupos_utsname_unlock_task(struct task_struct *task)
	__context_unsafe(/* Rust locks */)
{
	task_unlock(task);
}

bool lupos_utsname_admin(struct user_namespace *ns)
{
	return ns_capable(ns, CAP_SYS_ADMIN);
}

struct user_namespace *lupos_utsname_nsset_user_ns(struct nsset *nsset)
{
	return nsset->cred->user_ns;
}

void __noreturn lupos_utsname_bug(void)
{
	BUG();
}

const struct proc_ns_operations utsns_operations = {
	.name		= "uts",
	.get		= lupos_utsns_get,
	.put		= lupos_utsns_put,
	.install	= lupos_utsns_install,
	.owner		= lupos_utsns_owner,
};

void __init uts_ns_init(void)
{
	uts_ns_cache = kmem_cache_create_usercopy(
			"uts_namespace", sizeof(struct uts_namespace), 0,
			SLAB_PANIC|SLAB_ACCOUNT,
			offsetof(struct uts_namespace, name),
			sizeof_field(struct uts_namespace, name),
			NULL);
	ns_tree_add(&init_uts_ns);
}
