// SPDX-License-Identifier: GPL-2.0-only
/* Copyright (c) 2025 Christian Brauner <brauner@kernel.org> */

/*
 * Native leaves for the Rust namespaces: inline functions of the trees, the operations and
 * their checks. The rest is in kernel/nscommon.rs.
 */

#include <linux/build_bug.h>
#include <linux/ns_common.h>
#include <linux/nstree.h>
#include <linux/proc_ns.h>
#include <linux/user_namespace.h>
#include <linux/vfsdebug.h>

static_assert(NS_LAST_INIT_ID == 8 && CAP_SYS_ADMIN == 21);
static_assert(MNT_NS_INIT_INO == 0xEFFFFFF8U && IPC_NS_INIT_INO == 0xEFFFFFFFU);

struct task_struct *lupos_ns_current(void);
void lupos_ns_init_trees(struct ns_common *ns);
struct user_namespace *lupos_ns_call_owner(struct ns_common *ns);

struct task_struct *lupos_ns_current(void)
{
	return current;
}

void lupos_ns_init_trees(struct ns_common *ns)
{
	ns_tree_node_init(&ns->ns_tree_node);
	ns_tree_node_init(&ns->ns_unified_node);
	ns_tree_node_init(&ns->ns_owner_node);
	ns_tree_root_init(&ns->ns_owner_root);
}

struct user_namespace *lupos_ns_call_owner(struct ns_common *ns)
{
	VFS_WARN_ON_ONCE(!ns->ops->owner);
	return ns->ops->owner(ns);
}

#ifdef CONFIG_DEBUG_VFS
void lupos_ns_debug(struct ns_common *ns, const struct proc_ns_operations *ops);

void lupos_ns_debug(struct ns_common *ns, const struct proc_ns_operations *ops)
{
	switch (ns->ns_type) {
#ifdef CONFIG_CGROUPS
	case CLONE_NEWCGROUP:
		VFS_WARN_ON_ONCE(ops != &cgroupns_operations);
		break;
#endif
#ifdef CONFIG_IPC_NS
	case CLONE_NEWIPC:
		VFS_WARN_ON_ONCE(ops != &ipcns_operations);
		break;
#endif
	case CLONE_NEWNS:
		VFS_WARN_ON_ONCE(ops != &mntns_operations);
		break;
#ifdef CONFIG_NET_NS
	case CLONE_NEWNET:
		VFS_WARN_ON_ONCE(ops != &netns_operations);
		break;
#endif
#ifdef CONFIG_PID_NS
	case CLONE_NEWPID:
		VFS_WARN_ON_ONCE(ops != &pidns_operations);
		break;
#endif
#ifdef CONFIG_TIME_NS
	case CLONE_NEWTIME:
		VFS_WARN_ON_ONCE(ops != &timens_operations);
		break;
#endif
#ifdef CONFIG_USER_NS
	case CLONE_NEWUSER:
		VFS_WARN_ON_ONCE(ops != &userns_operations);
		break;
#endif
#ifdef CONFIG_UTS_NS
	case CLONE_NEWUTS:
		VFS_WARN_ON_ONCE(ops != &utsns_operations);
		break;
#endif
	}
}
#endif
