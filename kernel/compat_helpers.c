// SPDX-License-Identifier: GPL-2.0-only
/*
 * Native leaves for the Rust system calls of 32-bit programs: their entries, the access to
 * user space and masks of CPUs. The conversions are in kernel/compat.rs.
 */

#include <linux/build_bug.h>
#include <linux/compat.h>
#include <linux/cpumask.h>
#include <linux/sched.h>
#include <linux/signal.h>
#include <linux/slab.h>
#include <linux/syscalls.h>
#include <linux/uaccess.h>

static_assert(IS_ENABLED(CONFIG_64BIT) && !IS_ENABLED(CONFIG_CPU_BIG_ENDIAN));
static_assert(SIG_BLOCK == 0 && SIG_UNBLOCK == 1 && SIG_SETMASK == 2);
static_assert(SIGKILL == 9 && SIGSTOP == 19);
static_assert(sizeof(compat_old_sigset_t) == 4 && sizeof(compat_ulong_t) == 4);
static_assert(sizeof(compat_sigset_t) == sizeof(sigset_t));
/* struct rusage and struct compat_rusage have the same fields, long and int. */
static_assert(sizeof(struct rusage) == 18 * sizeof(long));
static_assert(sizeof(struct compat_rusage) == 18 * sizeof(int));
static_assert(offsetof(struct rusage, ru_stime.tv_usec) == 3 * sizeof(long));
static_assert(offsetof(struct compat_rusage, ru_stime.tv_usec) == 3 * sizeof(int));
static_assert(offsetof(struct rusage, ru_nivcsw) == 17 * sizeof(long));
static_assert(offsetof(struct compat_rusage, ru_nivcsw) == 17 * sizeof(int));
static_assert(sizeof(struct compat_sigevent) == 64);
static_assert(offsetof(struct compat_sigevent, sigev_value.sival_int) == 0);
static_assert(offsetof(struct compat_sigevent, sigev_signo) == 4);
static_assert(offsetof(struct compat_sigevent, sigev_notify) == 8);
static_assert(offsetof(struct compat_sigevent, sigev_notify_thread_id) == 12);
static_assert(offsetof(struct sigevent, sigev_notify_thread_id) ==
	      offsetof(struct sigevent, _sigev_un));

struct task_struct *lupos_compat_current(void);
bool lupos_compat_access_ok(const void __user *address, size_t size);
bool lupos_compat_get(u32 *value, const u32 __user *from);
bool lupos_compat_put(u32 value, u32 __user *to);
bool lupos_compat_copy_from(void *to, const void __user *from, size_t size);
bool lupos_compat_copy_to(void __user *to, const void *from, size_t size);
unsigned int lupos_compat_cpumask_size(void);
struct cpumask *lupos_compat_cpumask_alloc(void);
void lupos_compat_cpumask_free(struct cpumask *mask);

/* In compat.rs */
long lupos_compat_sigprocmask(int how, const compat_old_sigset_t __user *nset,
			      compat_old_sigset_t __user *oset);
long lupos_compat_setaffinity(pid_t pid, unsigned int len, const compat_ulong_t __user *from);
long lupos_compat_getaffinity(pid_t pid, unsigned int len, compat_ulong_t __user *to);

struct task_struct *lupos_compat_current(void)
{
	return current;
}

bool lupos_compat_access_ok(const void __user *address, size_t size)
{
	return access_ok(address, size);
}

bool lupos_compat_get(u32 *value, const u32 __user *from)
{
	return !get_user(*value, from);
}

bool lupos_compat_put(u32 value, u32 __user *to)
{
	return !put_user(value, to);
}

bool lupos_compat_copy_from(void *to, const void __user *from, size_t size)
{
	return !copy_from_user(to, from, size);
}

bool lupos_compat_copy_to(void __user *to, const void *from, size_t size)
{
	return !copy_to_user(to, from, size);
}

unsigned int lupos_compat_cpumask_size(void)
{
	return cpumask_size();
}

struct cpumask *lupos_compat_cpumask_alloc(void)
{
	return kzalloc(cpumask_size(), GFP_KERNEL);
}

void lupos_compat_cpumask_free(struct cpumask *mask)
{
	kfree(mask);
}

#ifdef __ARCH_WANT_SYS_SIGPROCMASK
COMPAT_SYSCALL_DEFINE3(sigprocmask, int, how,
		       compat_old_sigset_t __user *, nset,
		       compat_old_sigset_t __user *, oset)
{
	return lupos_compat_sigprocmask(how, nset, oset);
}
#endif

COMPAT_SYSCALL_DEFINE3(sched_setaffinity, compat_pid_t, pid,
		       unsigned int, len,
		       compat_ulong_t __user *, user_mask_ptr)
{
	return lupos_compat_setaffinity(pid, len, user_mask_ptr);
}

COMPAT_SYSCALL_DEFINE3(sched_getaffinity, compat_pid_t,  pid, unsigned int, len,
		       compat_ulong_t __user *, user_mask_ptr)
{
	return lupos_compat_getaffinity(pid, len, user_mask_ptr);
}
