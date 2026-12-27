// SPDX-License-Identifier: GPL-2.0-or-later
/*
 * Native leaves for the Rust system accounting: the IDs in a namespace, the CPU time and
 * the counters of the memory. The accounting is in kernel/tsacct.rs.
 */

#include <linux/acct.h>
#include <linux/build_bug.h>
#include <linux/cred.h>
#include <linux/jiffies.h>
#include <linux/kernel.h>
#include <linux/mm.h>
#include <linux/sched/cputime.h>
#include <linux/sched/mm.h>
#include <linux/sched/signal.h>
#include <linux/taskstats.h>

/* The same as Ids in kernel/tsacct.rs */
struct lupos_tsacct_ids {
	u32 pid;
	u32 tgid;
	u32 ppid;
	u32 uid;
	u32 gid;
	int nice;
};

static_assert(TS_COMM_LEN >= TASK_COMM_LEN);
static_assert(PF_EXITING == 0x4 && PF_FORKNOEXEC == 0x40 && PF_SUPERPRIV == 0x100);
static_assert(PF_DUMPCORE == 0x200 && PF_SIGNALED == 0x400 && PF_KTHREAD == 0x200000);
static_assert(AFORK == 1 && ASU == 2 && ACORE == 8 && AXSIG == 16);

extern const u64 lupos_tsacct_tick_nsec;
const u64 lupos_tsacct_tick_nsec = TICK_NSEC;

void lupos_tsacct_get_ids(struct user_namespace *user_ns, struct pid_namespace *pid_ns,
			  struct task_struct *tsk, struct lupos_tsacct_ids *ids);
void lupos_tsacct_cputime(struct task_struct *tsk, u64 *utime, u64 *stime);
void lupos_tsacct_cputime_scaled(struct task_struct *tsk, u64 *utime, u64 *stime);
unsigned long lupos_tsacct_rss(struct mm_struct *mm);
unsigned long lupos_tsacct_hiwater_rss(struct mm_struct *mm);
unsigned long lupos_tsacct_hiwater_vm(struct mm_struct *mm);
unsigned long lupos_tsacct_irq_save(void);
void lupos_tsacct_irq_restore(unsigned long flags);

void lupos_tsacct_get_ids(struct user_namespace *user_ns, struct pid_namespace *pid_ns,
			  struct task_struct *tsk, struct lupos_tsacct_ids *ids)
{
	const struct cred *tcred;

	ids->nice = task_nice(tsk);
	ids->pid = task_pid_nr_ns(tsk, pid_ns);
	ids->tgid = task_tgid_nr_ns(tsk, pid_ns);
	ids->ppid = task_ppid_nr_ns(tsk, pid_ns);
	rcu_read_lock();
	tcred = __task_cred(tsk);
	ids->uid = from_kuid_munged(user_ns, tcred->uid);
	ids->gid = from_kgid_munged(user_ns, tcred->gid);
	rcu_read_unlock();
}

void lupos_tsacct_cputime(struct task_struct *tsk, u64 *utime, u64 *stime)
{
	task_cputime(tsk, utime, stime);
}

void lupos_tsacct_cputime_scaled(struct task_struct *tsk, u64 *utime, u64 *stime)
{
	task_cputime_scaled(tsk, utime, stime);
}

unsigned long lupos_tsacct_rss(struct mm_struct *mm)
{
	return get_mm_rss(mm);
}

unsigned long lupos_tsacct_hiwater_rss(struct mm_struct *mm)
{
	return get_mm_hiwater_rss(mm);
}

unsigned long lupos_tsacct_hiwater_vm(struct mm_struct *mm)
{
	return get_mm_hiwater_vm(mm);
}

unsigned long lupos_tsacct_irq_save(void)
{
	unsigned long flags;

	local_irq_save(flags);
	return flags;
}

void lupos_tsacct_irq_restore(unsigned long flags)
{
	local_irq_restore(flags);
}
