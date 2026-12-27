// SPDX-License-Identifier: GPL-2.0-only
/*
 * Native leaves for the Rust attributes in /sys/kernel: their table, the notes of the
 * kernel and a lock. The functions of the attributes are in kernel/ksysfs.rs.
 */

#include <linux/init.h>
#include <linux/kobject.h>
#include <linux/ksysfs.h>
#include <linux/mutex.h>
#include <linux/printk.h>
#include <linux/sysfs.h>
#include <linux/vmcore_info.h>

#define SHOW(_name)								\
ssize_t lupos_ksysfs_##_name##_show(struct kobject *kobj,			\
				    struct kobj_attribute *attr, char *buf)
#define STORE(_name)								\
ssize_t lupos_ksysfs_##_name##_store(struct kobject *kobj,			\
				     struct kobj_attribute *attr,		\
				     const char *buf, size_t count)

/* The functions are in ksysfs.rs, except those of uevent_helper. */
#define KERNEL_ATTR_RO(_name)							\
SHOW(_name);									\
static struct kobj_attribute _name##_attr =					\
	__ATTR(_name, 0444, lupos_ksysfs_##_name##_show, NULL)

#define KERNEL_ATTR_RW(_name)							\
SHOW(_name);									\
STORE(_name);									\
static struct kobj_attribute _name##_attr =					\
	__ATTR(_name, 0644, lupos_ksysfs_##_name##_show, lupos_ksysfs_##_name##_store)

extern const struct attribute_group lupos_ksysfs_group;
const struct bin_attribute *lupos_ksysfs_notes(void);
void lupos_ksysfs_print_failed(int error);
void lupos_ksysfs_profiling_lock(void);
void lupos_ksysfs_profiling_unlock(void);
u32 lupos_ksysfs_note_size(void);

/* In ksysfs.rs */
ssize_t lupos_ksysfs_set_uevent_helper(char *helper, size_t size, const char *buf, size_t count);

KERNEL_ATTR_RO(uevent_seqnum);
KERNEL_ATTR_RO(cpu_byteorder);
KERNEL_ATTR_RO(address_bits);
KERNEL_ATTR_RO(fscaps);

#ifdef CONFIG_UEVENT_HELPER
KERNEL_ATTR_RW(uevent_helper);

SHOW(uevent_helper)
{
	return sysfs_emit(buf, "%s\n", uevent_helper);
}

STORE(uevent_helper)
{
	return lupos_ksysfs_set_uevent_helper(uevent_helper, UEVENT_HELPER_PATH_LEN, buf, count);
}
#endif

#ifdef CONFIG_PROFILING
KERNEL_ATTR_RW(profiling);

static DEFINE_MUTEX(profiling_lock);

void lupos_ksysfs_profiling_lock(void)
	__context_unsafe(/* unlocked by another leaf */)
{
	mutex_lock(&profiling_lock);
}

void lupos_ksysfs_profiling_unlock(void)
	__context_unsafe(/* locked by another leaf */)
{
	mutex_unlock(&profiling_lock);
}
#endif

#ifdef CONFIG_VMCORE_INFO
static_assert(sizeof(phys_addr_t) == sizeof(u64));

KERNEL_ATTR_RO(vmcoreinfo);

u32 lupos_ksysfs_note_size(void)
{
	return VMCOREINFO_NOTE_SIZE;
}
#endif

#ifndef CONFIG_TINY_RCU
KERNEL_ATTR_RW(rcu_expedited);
KERNEL_ATTR_RW(rcu_normal);
#endif

/*
 * Make /sys/kernel/notes give the raw contents of our kernel .notes section.
 */
extern const void __start_notes;
extern const void __stop_notes;
#define	notes_size (&__stop_notes - &__start_notes)

static __ro_after_init BIN_ATTR_SIMPLE_RO(notes);

/* The attribute with the notes, if there are any. */
const struct bin_attribute * __init lupos_ksysfs_notes(void)
{
	if (notes_size <= 0)
		return NULL;

	bin_attr_notes.private = (void *)&__start_notes;
	bin_attr_notes.size = notes_size;
	return &bin_attr_notes;
}

static struct attribute *kernel_attrs[] = {
	&fscaps_attr.attr,
	&uevent_seqnum_attr.attr,
	&cpu_byteorder_attr.attr,
	&address_bits_attr.attr,
#ifdef CONFIG_UEVENT_HELPER
	&uevent_helper_attr.attr,
#endif
#ifdef CONFIG_PROFILING
	&profiling_attr.attr,
#endif
#ifdef CONFIG_VMCORE_INFO
	&vmcoreinfo_attr.attr,
#endif
#ifndef CONFIG_TINY_RCU
	&rcu_expedited_attr.attr,
	&rcu_normal_attr.attr,
#endif
	NULL
};

const struct attribute_group lupos_ksysfs_group = {
	.attrs = kernel_attrs,
};

void __init lupos_ksysfs_print_failed(int error)
{
	pr_err("failed to initialize the kernel kobject: %d\n", error);
}
