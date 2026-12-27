// SPDX-License-Identifier: GPL-2.0
/*
 * Native leaves for the Rust proportions: the locks, whose types and lockdep
 * classes depend on the configuration. The arithmetic is in
 * lib/flex_proportions.rs.
 */
#include <linux/build_bug.h>
#include <linux/cpumask.h>
#include <linux/flex_proportions.h>

int lupos_fprop_counter_init(struct percpu_counter *fbc, s64 amount, gfp_t gfp);
void lupos_fprop_global_lock_init(struct fprop_global *p);
void lupos_fprop_local_lock_init(struct fprop_local_percpu *pl);
unsigned long lupos_fprop_write_begin(struct fprop_global *p)
	__acquires(&p->sequence);
void lupos_fprop_write_end(struct fprop_global *p, unsigned long flags)
	__releases(&p->sequence);
unsigned int lupos_fprop_read_begin(struct fprop_global *p);
bool lupos_fprop_read_retry(struct fprop_global *p, unsigned int seq);
unsigned long lupos_fprop_lock(struct fprop_local_percpu *pl)
	__acquires(&pl->lock);
void lupos_fprop_unlock(struct fprop_local_percpu *pl, unsigned long flags)
	__releases(&pl->lock);
unsigned int lupos_fprop_nr_cpus(void);

static_assert(FPROP_FRAC_SHIFT == 10);

int lupos_fprop_counter_init(struct percpu_counter *fbc, s64 amount, gfp_t gfp)
{
	return percpu_counter_init(fbc, amount, gfp);
}

void lupos_fprop_global_lock_init(struct fprop_global *p)
{
	seqcount_init(&p->sequence);
}

void lupos_fprop_local_lock_init(struct fprop_local_percpu *pl)
{
	raw_spin_lock_init(&pl->lock);
}

unsigned long lupos_fprop_write_begin(struct fprop_global *p)
{
	unsigned long flags;

	local_irq_save(flags);
	write_seqcount_begin(&p->sequence);
	return flags;
}

void lupos_fprop_write_end(struct fprop_global *p, unsigned long flags)
{
	write_seqcount_end(&p->sequence);
	local_irq_restore(flags);
}

unsigned int lupos_fprop_read_begin(struct fprop_global *p)
{
	return read_seqcount_begin(&p->sequence);
}

bool lupos_fprop_read_retry(struct fprop_global *p, unsigned int seq)
{
	return read_seqcount_retry(&p->sequence, seq);
}

unsigned long lupos_fprop_lock(struct fprop_local_percpu *pl)
{
	unsigned long flags;

	raw_spin_lock_irqsave(&pl->lock, flags);
	return flags;
}

void lupos_fprop_unlock(struct fprop_local_percpu *pl, unsigned long flags)
{
	raw_spin_unlock_irqrestore(&pl->lock, flags);
}

unsigned int lupos_fprop_nr_cpus(void)
{
	return nr_cpu_ids;
}
