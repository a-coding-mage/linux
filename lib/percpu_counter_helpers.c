// SPDX-License-Identifier: GPL-2.0
/*
 * Native leaves for the Rust per-CPU counters: the locks, the allocator, debug
 * objects and CPU hotplug. The counters are in lib/percpu_counter.rs.
 */
#include <linux/cpu.h>
#include <linux/debugobjects.h>
#include <linux/export.h>
#include <linux/init.h>
#include <linux/list.h>
#include <linux/module.h>
#include <linux/percpu_counter.h>

extern struct list_head lupos_percpu_counters;
unsigned long lupos_percpu_counters_lock(void);
void lupos_percpu_counters_unlock(unsigned long flags);
void lupos_percpu_counter_lock_init(struct percpu_counter *fbc,
				    struct lock_class_key *key);
void lupos_percpu_counter_lock(struct percpu_counter *fbc);
void lupos_percpu_counter_unlock(struct percpu_counter *fbc);
unsigned long lupos_percpu_counter_lock_irqsave(struct percpu_counter *fbc);
void lupos_percpu_counter_unlock_irqrestore(struct percpu_counter *fbc,
					    unsigned long flags);
unsigned long lupos_percpu_counter_irq_save(void);
void lupos_percpu_counter_irq_restore(unsigned long flags);
s32 __percpu *lupos_percpu_counter_alloc(size_t size, gfp_t gfp);
void lupos_percpu_counter_debug(struct percpu_counter *fbc, bool activate);
int lupos_percpu_counter_compute_batch(unsigned int cpu);
int lupos_percpu_counter_cpu_dead(unsigned int cpu);

int percpu_counter_batch __read_mostly = 32;
EXPORT_SYMBOL(percpu_counter_batch);

LIST_HEAD(lupos_percpu_counters);
static DEFINE_SPINLOCK(percpu_counters_lock);

unsigned long lupos_percpu_counters_lock(void)
	__context_unsafe(/* Rust unlocks */)
{
	unsigned long flags;

	spin_lock_irqsave(&percpu_counters_lock, flags);
	return flags;
}

void lupos_percpu_counters_unlock(unsigned long flags)
	__context_unsafe(/* Rust locks */)
{
	spin_unlock_irqrestore(&percpu_counters_lock, flags);
}

void lupos_percpu_counter_lock_init(struct percpu_counter *fbc,
				    struct lock_class_key *key)
{
	raw_spin_lock_init(&fbc->lock);
	lockdep_set_class(&fbc->lock, key);
}

void lupos_percpu_counter_lock(struct percpu_counter *fbc)
	__context_unsafe(/* Rust unlocks */)
{
	raw_spin_lock(&fbc->lock);
}

void lupos_percpu_counter_unlock(struct percpu_counter *fbc)
	__context_unsafe(/* Rust locks */)
{
	raw_spin_unlock(&fbc->lock);
}

unsigned long lupos_percpu_counter_lock_irqsave(struct percpu_counter *fbc)
	__context_unsafe(/* Rust unlocks */)
{
	unsigned long flags;

	raw_spin_lock_irqsave(&fbc->lock, flags);
	return flags;
}

void lupos_percpu_counter_unlock_irqrestore(struct percpu_counter *fbc,
					    unsigned long flags)
	__context_unsafe(/* Rust locks */)
{
	raw_spin_unlock_irqrestore(&fbc->lock, flags);
}

unsigned long lupos_percpu_counter_irq_save(void)
{
	unsigned long flags;

	local_irq_save(flags);
	return flags;
}

void lupos_percpu_counter_irq_restore(unsigned long flags)
{
	local_irq_restore(flags);
}

s32 __percpu *lupos_percpu_counter_alloc(size_t size, gfp_t gfp)
{
	return __alloc_percpu_gfp(size, __alignof__(s32), gfp);
}

#ifdef CONFIG_DEBUG_OBJECTS_PERCPU_COUNTER
static const struct debug_obj_descr percpu_counter_debug_descr;

static bool percpu_counter_fixup_free(void *addr, enum debug_obj_state state)
{
	struct percpu_counter *fbc = addr;

	switch (state) {
	case ODEBUG_STATE_ACTIVE:
		percpu_counter_destroy(fbc);
		debug_object_free(fbc, &percpu_counter_debug_descr);
		return true;
	default:
		return false;
	}
}

static const struct debug_obj_descr percpu_counter_debug_descr = {
	.name		= "percpu_counter",
	.fixup_free	= percpu_counter_fixup_free,
};

void lupos_percpu_counter_debug(struct percpu_counter *fbc, bool activate)
{
	if (activate) {
		debug_object_init(fbc, &percpu_counter_debug_descr);
		debug_object_activate(fbc, &percpu_counter_debug_descr);
	} else {
		debug_object_deactivate(fbc, &percpu_counter_debug_descr);
		debug_object_free(fbc, &percpu_counter_debug_descr);
	}
}
#endif

static int __init percpu_counter_startup(void)
{
	int ret;

	ret = cpuhp_setup_state(CPUHP_AP_ONLINE_DYN, "lib/percpu_cnt:online",
				lupos_percpu_counter_compute_batch, NULL);
	WARN_ON(ret < 0);
	ret = cpuhp_setup_state_nocalls(CPUHP_PERCPU_CNT_DEAD,
					"lib/percpu_cnt:dead", NULL,
					lupos_percpu_counter_cpu_dead);
	WARN_ON(ret < 0);
	return 0;
}
module_init(percpu_counter_startup);
