// SPDX-License-Identifier: GPL-2.0-or-later
/*
 * Native leaves for the Rust multiprecision library: the allocator, the
 * scheduling point, the message and the module information. The algorithms live
 * in the .rs files of this directory.
 */
#include <linux/build_bug.h>
#include <linux/module.h>
#include <linux/mpi.h>
#include <linux/sched.h>
#include <linux/slab.h>
#include <linux/stddef.h>

void *lupos_mpi_kmalloc(size_t len);
void *lupos_mpi_kcalloc(size_t n, size_t size);
void lupos_mpi_kfree(void *p);
void lupos_mpi_kfree_sensitive(void *p);
void lupos_mpi_cond_resched(void);
void lupos_mpi_invalid_flag(void);

static_assert(sizeof(struct gcry_mpi) == 32);
static_assert(offsetof(struct gcry_mpi, alloced) == 0);
static_assert(offsetof(struct gcry_mpi, nlimbs) == 4);
static_assert(offsetof(struct gcry_mpi, nbits) == 8);
static_assert(offsetof(struct gcry_mpi, sign) == 12);
static_assert(offsetof(struct gcry_mpi, flags) == 16);
static_assert(offsetof(struct gcry_mpi, d) == 24);

void *lupos_mpi_kmalloc(size_t len)
{
	return kmalloc(len, GFP_KERNEL);
}

void *lupos_mpi_kcalloc(size_t n, size_t size)
{
	return kcalloc(n, size, GFP_KERNEL);
}

void lupos_mpi_kfree(void *p)
{
	kfree(p);
}

void lupos_mpi_kfree_sensitive(void *p)
{
	kfree_sensitive(p);
}

void lupos_mpi_cond_resched(void)
{
	cond_resched();
}

void lupos_mpi_invalid_flag(void)
{
	pr_info("invalid flag value in mpi\n");
}

MODULE_DESCRIPTION("Multiprecision maths library");
MODULE_LICENSE("GPL");
