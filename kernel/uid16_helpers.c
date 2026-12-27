// SPDX-License-Identifier: GPL-2.0
/*
 * Native leaves for the Rust system calls with 16-bit IDs: their entries, the current
 * credentials and the access to user space. The conversions are in kernel/uid16.rs.
 */

#include <linux/build_bug.h>
#include <linux/capability.h>
#include <linux/cred.h>
#include <linux/highuid.h>
#include <linux/syscalls.h>
#include <linux/uaccess.h>

#include "uid16.h"

static_assert(sizeof(old_uid_t) == sizeof(u16) && sizeof(old_gid_t) == sizeof(u16));
static_assert((old_uid_t)-1 > 0 && (old_gid_t)-1 > 0);
static_assert(NGROUPS_MAX == 65536);

long lupos_uid16_chown(const char __user *name, uid_t user, gid_t group, bool follow);
const struct cred *lupos_uid16_cred(void);
int lupos_uid16_put(old_uid_t id, old_uid_t __user *to);
int lupos_uid16_get(old_uid_t *id, const old_uid_t __user *from);
void lupos_uid16_put_groups(struct group_info *info);

/* In uid16.rs */
long lupos_chown16(const char __user *name, old_uid_t user, old_gid_t group, bool follow);
long lupos_fchown16(unsigned int fd, old_uid_t user, old_gid_t group);
long lupos_setregid16(old_gid_t rgid, old_gid_t egid);
long lupos_setgid16(old_gid_t gid);
long lupos_setreuid16(old_uid_t ruid, old_uid_t euid);
long lupos_setuid16(old_uid_t uid);
long lupos_setresuid16(old_uid_t ruid, old_uid_t euid, old_uid_t suid);
long lupos_getresuid16(old_uid_t __user *ruidp, old_uid_t __user *euidp, old_uid_t __user *suidp);
long lupos_setresgid16(old_gid_t rgid, old_gid_t egid, old_gid_t sgid);
long lupos_getresgid16(old_gid_t __user *rgidp, old_gid_t __user *egidp, old_gid_t __user *sgidp);
long lupos_setfsuid16(old_uid_t uid);
long lupos_setfsgid16(old_gid_t gid);
long lupos_getgroups16(int size, old_gid_t __user *list);
long lupos_setgroups16(int size, old_gid_t __user *list);
long lupos_getuid16(void);
long lupos_geteuid16(void);
long lupos_getgid16(void);
long lupos_getegid16(void);

long lupos_uid16_chown(const char __user *name, uid_t user, gid_t group, bool follow)
{
	return follow ? ksys_chown(name, user, group) : ksys_lchown(name, user, group);
}

const struct cred *lupos_uid16_cred(void)
{
	return current_cred();
}

int lupos_uid16_put(old_uid_t id, old_uid_t __user *to)
{
	return put_user(id, to);
}

int lupos_uid16_get(old_uid_t *id, const old_uid_t __user *from)
{
	return get_user(*id, from);
}

void lupos_uid16_put_groups(struct group_info *info)
{
	put_group_info(info);
}

SYSCALL_DEFINE3(chown16, const char __user *, filename, old_uid_t, user, old_gid_t, group)
{
	return lupos_chown16(filename, user, group, true);
}

SYSCALL_DEFINE3(lchown16, const char __user *, filename, old_uid_t, user, old_gid_t, group)
{
	return lupos_chown16(filename, user, group, false);
}

SYSCALL_DEFINE3(fchown16, unsigned int, fd, old_uid_t, user, old_gid_t, group)
{
	return lupos_fchown16(fd, user, group);
}

SYSCALL_DEFINE2(setregid16, old_gid_t, rgid, old_gid_t, egid)
{
	return lupos_setregid16(rgid, egid);
}

SYSCALL_DEFINE1(setgid16, old_gid_t, gid)
{
	return lupos_setgid16(gid);
}

SYSCALL_DEFINE2(setreuid16, old_uid_t, ruid, old_uid_t, euid)
{
	return lupos_setreuid16(ruid, euid);
}

SYSCALL_DEFINE1(setuid16, old_uid_t, uid)
{
	return lupos_setuid16(uid);
}

SYSCALL_DEFINE3(setresuid16, old_uid_t, ruid, old_uid_t, euid, old_uid_t, suid)
{
	return lupos_setresuid16(ruid, euid, suid);
}

SYSCALL_DEFINE3(getresuid16, old_uid_t __user *, ruidp, old_uid_t __user *, euidp, old_uid_t __user *, suidp)
{
	return lupos_getresuid16(ruidp, euidp, suidp);
}

SYSCALL_DEFINE3(setresgid16, old_gid_t, rgid, old_gid_t, egid, old_gid_t, sgid)
{
	return lupos_setresgid16(rgid, egid, sgid);
}

SYSCALL_DEFINE3(getresgid16, old_gid_t __user *, rgidp, old_gid_t __user *, egidp, old_gid_t __user *, sgidp)
{
	return lupos_getresgid16(rgidp, egidp, sgidp);
}

SYSCALL_DEFINE1(setfsuid16, old_uid_t, uid)
{
	return lupos_setfsuid16(uid);
}

SYSCALL_DEFINE1(setfsgid16, old_gid_t, gid)
{
	return lupos_setfsgid16(gid);
}

SYSCALL_DEFINE2(getgroups16, int, gidsetsize, old_gid_t __user *, grouplist)
{
	return lupos_getgroups16(gidsetsize, grouplist);
}

SYSCALL_DEFINE2(setgroups16, int, gidsetsize, old_gid_t __user *, grouplist)
{
	return lupos_setgroups16(gidsetsize, grouplist);
}

SYSCALL_DEFINE0(getuid16)
{
	return lupos_getuid16();
}

SYSCALL_DEFINE0(geteuid16)
{
	return lupos_geteuid16();
}

SYSCALL_DEFINE0(getgid16)
{
	return lupos_getgid16();
}

SYSCALL_DEFINE0(getegid16)
{
	return lupos_getegid16();
}
