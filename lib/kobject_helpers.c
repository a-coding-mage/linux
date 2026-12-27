// SPDX-License-Identifier: GPL-2.0
/*
 * Native leaves for the Rust kernel objects: the functions with a format, which Rust
 * cannot define, the allocator, the locks and the messages. The objects are in
 * lib/kobject.rs.
 */

#define pr_fmt(fmt) "kobject: " fmt

#include <linux/bug.h>
#include <linux/build_bug.h>
#include <linux/export.h>
#include <linux/kobject.h>
#include <linux/printk.h>
#include <linux/slab.h>
#include <linux/spinlock.h>
#include <linux/sysfs.h>

/* In lib/kobject.rs. */
int lupos_kobject_add_internal(struct kobject *kobj);
int lupos_kobject_take_name(struct kobject *kobj, const char *name);

void *lupos_kobject_zalloc(size_t size, gfp_t gfp);
void lupos_kobject_enable_ns(struct kernfs_node *kn);
void lupos_kset_lock_init(struct kset *k);
void lupos_kset_lock(struct kset *k);
void lupos_kset_unlock(struct kset *k);
void lupos_kobject_ns_lock(void);
void lupos_kobject_ns_unlock(void);
void lupos_kobject_bug_on(bool condition);
void lupos_kobject_message(const struct kobject *kobj, unsigned int message);
void lupos_kobject_debug(const struct kobject *kobj, unsigned int message);
void lupos_kobject_debug_name(const char *name);
void lupos_kobject_debug_path(const struct kobject *kobj, const char *path);
void lupos_kobject_debug_add(const struct kobject *kobj, const struct kobject *parent);
void lupos_kobject_add_failed(const struct kobject *kobj, const struct kobject *parent, int error);
void lupos_kobject_create_failed(int error);

static_assert(KOBJ_ADD == 0 && KOBJ_REMOVE == 1 && KOBJ_MOVE == 3);
static_assert(KOBJ_NS_TYPE_NONE == 0 && KOBJ_NS_TYPES == 2);
static_assert(sizeof(struct kref) == sizeof(int));
static_assert(REFCOUNT_ADD_NOT_ZERO_OVF == 0 && REFCOUNT_ADD_OVF == 1);
static_assert(REFCOUNT_ADD_UAF == 2 && REFCOUNT_SUB_UAF == 3);

/**
 * kobject_set_name_vargs() - Set the name of a kobject.
 * @kobj: struct kobject to set the name of
 * @fmt: format string used to build the name
 * @vargs: vargs to format the string.
 */
int kobject_set_name_vargs(struct kobject *kobj, const char *fmt, va_list vargs)
{
	if (kobj->name && !fmt)
		return 0;

	return lupos_kobject_take_name(kobj, kvasprintf_const(GFP_KERNEL, fmt, vargs));
}

/**
 * kobject_set_name() - Set the name of a kobject.
 * @kobj: struct kobject to set the name of
 * @fmt: format string used to build the name
 *
 * This sets the name of the kobject.  If you have already added the
 * kobject to the system, you must call kobject_rename() in order to
 * change the name of the kobject.
 */
int kobject_set_name(struct kobject *kobj, const char *fmt, ...)
{
	va_list vargs;
	int retval;

	va_start(vargs, fmt);
	retval = kobject_set_name_vargs(kobj, fmt, vargs);
	va_end(vargs);

	return retval;
}
EXPORT_SYMBOL(kobject_set_name);

static __printf(3, 0) int kobject_add_varg(struct kobject *kobj,
					   struct kobject *parent,
					   const char *fmt, va_list vargs)
{
	int retval;

	retval = kobject_set_name_vargs(kobj, fmt, vargs);
	if (retval) {
		pr_err("can not set name properly!\n");
		return retval;
	}
	kobj->parent = parent;
	return lupos_kobject_add_internal(kobj);
}

/**
 * kobject_add() - The main kobject add function.
 * @kobj: the kobject to add
 * @parent: pointer to the parent of the kobject.
 * @fmt: format to name the kobject with.
 *
 * The kobject name is set and added to the kobject hierarchy in this
 * function.
 *
 * If @parent is set, then the parent of the @kobj will be set to it.
 * If @parent is NULL, then the parent of the @kobj will be set to the
 * kobject associated with the kset assigned to this kobject.  If no kset
 * is assigned to the kobject, then the kobject will be located in the
 * root of the sysfs tree.
 *
 * Note, no "add" uevent will be created with this call, the caller should set
 * up all of the necessary sysfs files for the object and then call
 * kobject_uevent() with the UEVENT_ADD parameter to ensure that
 * userspace is properly notified of this kobject's creation.
 *
 * Return: If this function returns an error, kobject_put() must be
 *         called to properly clean up the memory associated with the
 *         object.  Under no instance should the kobject that is passed
 *         to this function be directly freed with a call to kfree(),
 *         that can leak memory.
 *
 *         If this function returns success, kobject_put() must also be called
 *         in order to properly clean up the memory associated with the object.
 *
 *         In short, once this function is called, kobject_put() MUST be called
 *         when the use of the object is finished in order to properly free
 *         everything.
 */
int kobject_add(struct kobject *kobj, struct kobject *parent,
		const char *fmt, ...)
{
	va_list args;
	int retval;

	if (!kobj)
		return -EINVAL;

	if (!kobj->state_initialized) {
		pr_err("kobject '%s' (%p): tried to add an uninitialized object, something is seriously wrong.\n",
		       kobject_name(kobj), kobj);
		dump_stack_lvl(KERN_ERR);
		return -EINVAL;
	}
	va_start(args, fmt);
	retval = kobject_add_varg(kobj, parent, fmt, args);
	va_end(args);

	return retval;
}
EXPORT_SYMBOL(kobject_add);

/**
 * kobject_init_and_add() - Initialize a kobject structure and add it to
 *                          the kobject hierarchy.
 * @kobj: pointer to the kobject to initialize
 * @ktype: pointer to the ktype for this kobject.
 * @parent: pointer to the parent of this kobject.
 * @fmt: the name of the kobject.
 *
 * This function combines the call to kobject_init() and kobject_add().
 *
 * If this function returns an error, kobject_put() must be called to
 * properly clean up the memory associated with the object.  This is the
 * same type of error handling after a call to kobject_add() and kobject
 * lifetime rules are the same here.
 */
int kobject_init_and_add(struct kobject *kobj, const struct kobj_type *ktype,
			 struct kobject *parent, const char *fmt, ...)
{
	va_list args;
	int retval;

	kobject_init(kobj, ktype);

	va_start(args, fmt);
	retval = kobject_add_varg(kobj, parent, fmt, args);
	va_end(args);

	return retval;
}
EXPORT_SYMBOL_GPL(kobject_init_and_add);

void *lupos_kobject_zalloc(size_t size, gfp_t gfp)
{
	return kzalloc(size, gfp);
}

void lupos_kobject_enable_ns(struct kernfs_node *kn)
{
	sysfs_enable_ns(kn);
}

void lupos_kset_lock_init(struct kset *k)
{
	spin_lock_init(&k->list_lock);
}

void lupos_kset_lock(struct kset *k)
	__context_unsafe(/* Rust unlocks */)
{
	spin_lock(&k->list_lock);
}

void lupos_kset_unlock(struct kset *k)
	__context_unsafe(/* Rust locks */)
{
	spin_unlock(&k->list_lock);
}

static DEFINE_SPINLOCK(kobj_ns_type_lock);

void lupos_kobject_ns_lock(void)
	__context_unsafe(/* Rust unlocks */)
{
	spin_lock(&kobj_ns_type_lock);
}

void lupos_kobject_ns_unlock(void)
	__context_unsafe(/* Rust locks */)
{
	spin_unlock(&kobj_ns_type_lock);
}

void lupos_kobject_bug_on(bool condition)
{
	BUG_ON(condition);
}

void lupos_kobject_message(const struct kobject *kobj, unsigned int message)
{
	switch (message) {
	case 0:
		WARN(1, "kobject: (%p): attempted to be registered with empty name!\n", kobj);
		return;
	case 1:
		pr_err("kobject (%p): %s\n", kobj, "invalid kobject pointer!");
		break;
	case 2:
		pr_err("kobject (%p): %s\n", kobj,
		       "must have a ktype to be initialized properly!\n");
		break;
	case 3:
		pr_err("kobject (%p): tried to init an initialized object, something is seriously wrong.\n",
		       kobj);
		break;
	case 4:
		pr_err("must have a ktype to be initialized properly!\n");
		return;
	case 5:
		WARN(1, KERN_WARNING
		     "kobject: '%s' (%p): is not initialized, yet kobject_get() is being called.\n",
		     kobject_name(kobj), kobj);
		return;
	default:
		WARN(1, KERN_WARNING
		     "kobject: '%s' (%p): is not initialized, yet kobject_put() is being called.\n",
		     kobject_name(kobj), kobj);
		return;
	}
	dump_stack_lvl(KERN_ERR);
}

void lupos_kobject_debug(const struct kobject *kobj, unsigned int message)
{
	switch (message) {
	case 0:
		pr_debug("'%s' (%p): auto cleanup 'remove' event\n", kobject_name(kobj), kobj);
		break;
	case 1:
		pr_debug("'%s' (%p): %s, parent %p\n",
			 kobject_name(kobj), kobj, "kobject_cleanup", kobj->parent);
		break;
	case 2:
		pr_debug("'%s' (%p): does not have a release() function, it is broken and must be fixed. See Documentation/core-api/kobject.rst.\n",
			 kobject_name(kobj), kobj);
		break;
	case 3:
		pr_debug("'%s' (%p): auto cleanup kobject_del\n", kobject_name(kobj), kobj);
		break;
	case 4:
		pr_debug("'%s' (%p): calling ktype release\n", kobject_name(kobj), kobj);
		break;
	case 5:
		pr_debug("(%p): %s\n", kobj, "dynamic_kobj_release");
		break;
	default:
		pr_debug("'%s' (%p): %s\n", kobject_name(kobj), kobj, "kset_release");
		break;
	}
}

void lupos_kobject_debug_name(const char *name)
{
	pr_debug("'%s': free name\n", name);
}

void lupos_kobject_debug_path(const struct kobject *kobj, const char *path)
{
	pr_debug("'%s' (%p): %s: path = '%s'\n", kobject_name(kobj), kobj, "fill_kobj_path", path);
}

void lupos_kobject_debug_add(const struct kobject *kobj, const struct kobject *parent)
{
	pr_debug("'%s' (%p): %s: parent: '%s', set: '%s'\n",
		 kobject_name(kobj), kobj, "kobject_add_internal",
		 parent ? kobject_name(parent) : "<NULL>",
		 kobj->kset ? kobject_name(&kobj->kset->kobj) : "<NULL>");
}

void lupos_kobject_add_failed(const struct kobject *kobj, const struct kobject *parent, int error)
{
	if (error == -EEXIST)
		pr_err("%s failed for %s with -EEXIST, don't try to register things with the same name in the same directory.\n",
		       "kobject_add_internal", kobject_name(kobj));
	else
		pr_err("%s failed for %s (error: %d parent: %s)\n",
		       "kobject_add_internal", kobject_name(kobj), error,
		       parent ? kobject_name(parent) : "'none'");
}

void lupos_kobject_create_failed(int error)
{
	pr_warn("%s: kobject_add error: %d\n", "kobject_create_and_add", error);
}
