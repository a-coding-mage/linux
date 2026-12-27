// SPDX-License-Identifier: GPL-2.0
/*
 * Native leaves for the Rust kcmp(): the entry of the system call, references, permissions
 * and user memory. The comparison is in kernel/kcmp.rs.
 */

#include <linux/build_bug.h>
#include <linux/fdtable.h>
#include <linux/file.h>
#include <linux/init.h>
#include <linux/kcmp.h>
#include <linux/ptrace.h>
#include <linux/random.h>
#include <linux/sched/signal.h>
#include <linux/sched/task.h>
#include <linux/syscalls.h>
#include <linux/uaccess.h>
#include <linux/eventpoll.h> /* needs the headers above */

static_assert(KCMP_FILE == 0 && KCMP_VM == 1 && KCMP_FILES == 2 && KCMP_FS == 3);
static_assert(KCMP_SIGHAND == 4 && KCMP_IO == 5 && KCMP_SYSVSEM == 6);
static_assert(KCMP_EPOLL_TFD == 7 && KCMP_TYPES == 8);
static_assert(sizeof(struct kcmp_epoll_slot) == 12);

/* In kernel/kcmp.rs */
int lupos_kcmp(pid_t pid1, pid_t pid2, int type, unsigned long idx1, unsigned long idx2);
int lupos_kcmp_init(void);

void lupos_kcmp_rcu_lock(void);
void lupos_kcmp_rcu_unlock(void);
void lupos_kcmp_get_task(struct task_struct *task);
void lupos_kcmp_put_task(struct task_struct *task);
struct rw_semaphore *lupos_kcmp_exec_lock(struct task_struct *task);
int lupos_kcmp_down_read_nested(struct rw_semaphore *sem);
bool lupos_kcmp_may_access(struct task_struct *task);
bool lupos_kcmp_sem_undo(struct task_struct *task, void **undo);
bool lupos_kcmp_copy_slot(struct kcmp_epoll_slot *slot, struct kcmp_epoll_slot __user *uslot);
struct file *lupos_kcmp_epoll_target(struct file *epoll, int tfd, unsigned long toff);
void lupos_kcmp_random(void *bytes, size_t len);

void lupos_kcmp_rcu_lock(void)
	__context_unsafe(/* Rust unlocks */)
{
	rcu_read_lock();
}

void lupos_kcmp_rcu_unlock(void)
	__context_unsafe(/* Rust locks */)
{
	rcu_read_unlock();
}

void lupos_kcmp_get_task(struct task_struct *task)
{
	get_task_struct(task);
}

void lupos_kcmp_put_task(struct task_struct *task)
{
	put_task_struct(task);
}

struct rw_semaphore *lupos_kcmp_exec_lock(struct task_struct *task)
{
	return &task->signal->exec_update_lock;
}

int lupos_kcmp_down_read_nested(struct rw_semaphore *sem)
	__context_unsafe(/* Rust unlocks */)
{
	return down_read_killable_nested(sem, SINGLE_DEPTH_NESTING);
}

bool lupos_kcmp_may_access(struct task_struct *task)
{
	return ptrace_may_access(task, PTRACE_MODE_READ_REALCREDS);
}

/* False without System V IPC */
bool lupos_kcmp_sem_undo(struct task_struct *task, void **undo)
{
#ifdef CONFIG_SYSVIPC
	*undo = task->sysvsem.undo_list;
	return true;
#else
	return false;
#endif
}

bool lupos_kcmp_copy_slot(struct kcmp_epoll_slot *slot, struct kcmp_epoll_slot __user *uslot)
{
	return !copy_from_user(slot, uslot, sizeof(*slot));
}

struct file *lupos_kcmp_epoll_target(struct file *epoll, int tfd, unsigned long toff)
{
#ifdef CONFIG_EPOLL
	return get_epoll_tfile_raw_ptr(epoll, tfd, toff);
#else
	return ERR_PTR(-EOPNOTSUPP);
#endif
}

void __init lupos_kcmp_random(void *bytes, size_t len)
{
	get_random_bytes(bytes, len);
}

SYSCALL_DEFINE5(kcmp, pid_t, pid1, pid_t, pid2, int, type,
		unsigned long, idx1, unsigned long, idx2)
{
	return lupos_kcmp(pid1, pid2, type, idx1, idx2);
}

arch_initcall(lupos_kcmp_init);
