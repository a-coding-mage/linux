// SPDX-License-Identifier: GPL-2.0-only
/*
 * Native leaves for the Rust register sets: the allocator and access to user
 * memory. The functions are in kernel/regset.rs.
 */
#include <linux/build_bug.h>
#include <linux/regset.h>
#include <linux/slab.h>
#include <linux/stddef.h>
#include <linux/uaccess.h>

void *lupos_regset_alloc(size_t size);
size_t lupos_regset_copy_to_user(void __user *to, const void *from, size_t n);

static_assert(sizeof(struct membuf) == 16);
static_assert(offsetof(struct membuf, left) == 8);
static_assert(offsetof(struct user_regset, regset_get) == 0);
static_assert(offsetof(struct user_regset, n) == 32);
static_assert(offsetof(struct user_regset, size) == 36);
static_assert(sizeof(struct user_regset) == 64);
static_assert(offsetof(struct user_regset_view, regsets) == 8);

void *lupos_regset_alloc(size_t size)
{
	return kvzalloc(size, GFP_KERNEL);
}

size_t lupos_regset_copy_to_user(void __user *to, const void *from, size_t n)
{
	return copy_to_user(to, from, n);
}
