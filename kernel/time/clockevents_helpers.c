// SPDX-License-Identifier: GPL-2.0
/*
 * Native leaves for the Rust clock event code: the locks, macros and inline functions, and the
 * sysfs files. The functions are in kernel/time/clockevents.rs.
 */

#include <linux/build_bug.h>
#include <linux/clockchips.h>
#include <linux/hrtimer.h>
#include <linux/init.h>
#include <linux/module.h>
#include <linux/smp.h>
#include <linux/device.h>

#include "tick-internal.h"

static_assert(CLOCK_EVT_STATE_DETACHED == 0 && CLOCK_EVT_STATE_SHUTDOWN == 1);
static_assert(CLOCK_EVT_STATE_PERIODIC == 2 && CLOCK_EVT_STATE_ONESHOT == 3);
static_assert(CLOCK_EVT_STATE_ONESHOT_STOPPED == 4);
static_assert(CLOCK_EVT_FEAT_PERIODIC == 0x01 && CLOCK_EVT_FEAT_ONESHOT == 0x02);
static_assert(CLOCK_EVT_FEAT_CLOCKSOURCE_COUPLED == 0x04 && CLOCK_EVT_FEAT_C3STOP == 0x08);
static_assert(CLOCK_EVT_FEAT_DUMMY == 0x10 && CLOCK_EVT_FEAT_HRTIMER == 0x80);
static_assert(sizeof(struct tick_device) == 16 && offsetof(struct tick_device, evtdev) == 0);
static_assert(offsetof(struct tick_device, mode) == 8 && sizeof(enum tick_device_mode) == 4);
static_assert(TICKDEV_MODE_PERIODIC == 0 && TICKDEV_MODE_ONESHOT == 1);

/* Protects the lists of devices in clockevents.rs. */
static DEFINE_RAW_SPINLOCK(clockevents_lock);
/* Protection for unbind operations */
static DEFINE_MUTEX(clockevents_mutex);

#ifdef CONFIG_GENERIC_CLOCKEVENTS_COUPLED
#ifdef CONFIG_GENERIC_CLOCKEVENTS_COUPLED_INLINE
#include <asm/clock_inlined.h>
#else
static __always_inline void
arch_inlined_clockevent_set_next_coupled(u64 cycles, struct clock_event_device *dev) { }
#endif
#endif

void lupos_ce_lock(void);
void lupos_ce_unlock(void);
unsigned long lupos_ce_lock_irqsave(void);
void lupos_ce_unlock_irqrestore(unsigned long flags);
void lupos_ce_mutex_lock(void);
void lupos_ce_mutex_unlock(void);
unsigned long lupos_ce_irq_save(void);
void lupos_ce_irq_restore(unsigned long flags);
int lupos_ce_smp_processor_id(void);
bool lupos_ce_try_module_get(struct module *module);
void lupos_ce_list_add(struct list_head *new, struct list_head *head);
void lupos_ce_list_move(struct list_head *entry, struct list_head *head);
void lupos_ce_list_del_init(struct list_head *entry);
#ifdef CONFIG_HOTPLUG_CPU
void lupos_ce_list_del(struct list_head *entry);
#endif
#ifdef CONFIG_HOTPLUG_CPU
bool lupos_ce_only_on_cpu(const struct cpumask *mask, unsigned int cpu);
#endif
#ifdef CONFIG_HOTPLUG_CPU
bool lupos_ce_is_broadcast(struct clock_event_device *dev);
#endif
#ifdef CONFIG_HOTPLUG_CPU
void lupos_ce_broadcast_offline(unsigned int cpu);
#endif
int lupos_ce_broadcast_update_freq(struct clock_event_device *dev, u32 freq);
void lupos_ce_fix_cpumask(struct clock_event_device *dev);
void lupos_ce_warn_state(unsigned int state);
#ifdef CONFIG_GENERIC_CLOCKEVENTS_COUPLED
bool lupos_ce_set_next_coupled(struct clock_event_device *dev, ktime_t expires);
#endif
#ifdef CONFIG_GENERIC_CLOCKEVENTS_MIN_ADJUST
void lupos_ce_print_giving_up(void);
#endif
#ifdef CONFIG_GENERIC_CLOCKEVENTS_MIN_ADJUST
void lupos_ce_print_increased(const char *name, u64 min_delta_ns);
#endif
#ifdef CONFIG_SYSFS
int lupos_ce_unbind_name(const char *name, int cpu);	/* In clockevents.rs. */
#endif

void lupos_ce_lock(void)
{
	raw_spin_lock(&clockevents_lock);
}

void lupos_ce_unlock(void)
{
	raw_spin_unlock(&clockevents_lock);
}

unsigned long lupos_ce_lock_irqsave(void)
{
	unsigned long flags;

	raw_spin_lock_irqsave(&clockevents_lock, flags);
	return flags;
}

void lupos_ce_unlock_irqrestore(unsigned long flags)
{
	raw_spin_unlock_irqrestore(&clockevents_lock, flags);
}

void lupos_ce_mutex_lock(void)
{
	mutex_lock(&clockevents_mutex);
}

void lupos_ce_mutex_unlock(void)
{
	mutex_unlock(&clockevents_mutex);
}

unsigned long lupos_ce_irq_save(void)
{
	unsigned long flags;

	local_irq_save(flags);
	return flags;
}

void lupos_ce_irq_restore(unsigned long flags)
{
	local_irq_restore(flags);
}

int lupos_ce_smp_processor_id(void)
{
	return smp_processor_id();
}

bool lupos_ce_try_module_get(struct module *module)
{
	return try_module_get(module);
}

void lupos_ce_list_add(struct list_head *new, struct list_head *head)
{
	list_add(new, head);
}

void lupos_ce_list_move(struct list_head *entry, struct list_head *head)
{
	list_move(entry, head);
}

void lupos_ce_list_del_init(struct list_head *entry)
{
	list_del_init(entry);
}

#ifdef CONFIG_HOTPLUG_CPU
void lupos_ce_list_del(struct list_head *entry)
{
	list_del(entry);
}
#endif

#ifdef CONFIG_HOTPLUG_CPU
bool lupos_ce_only_on_cpu(const struct cpumask *mask, unsigned int cpu)
{
	return cpumask_test_cpu(cpu, mask) && cpumask_weight(mask) == 1;
}
#endif

#ifdef CONFIG_HOTPLUG_CPU
bool lupos_ce_is_broadcast(struct clock_event_device *dev)
{
	return tick_is_broadcast_device(dev);
}
#endif

#ifdef CONFIG_HOTPLUG_CPU
void lupos_ce_broadcast_offline(unsigned int cpu)
{
	tick_broadcast_offline(cpu);
}
#endif

int lupos_ce_broadcast_update_freq(struct clock_event_device *dev, u32 freq)
{
	return tick_broadcast_update_freq(dev, freq);
}

void lupos_ce_fix_cpumask(struct clock_event_device *dev)
{
	if (!dev->cpumask) {
		WARN_ON(num_possible_cpus() > 1);
		dev->cpumask = cpumask_of(smp_processor_id());
	}

	if (dev->cpumask == cpu_all_mask) {
		WARN(1, "%s cpumask == cpu_all_mask, using cpu_possible_mask instead\n",
		     dev->name);
		dev->cpumask = cpu_possible_mask;
	}
}

void lupos_ce_warn_state(unsigned int state)
{
	WARN_ONCE(1, "Current state: %d\n", state);
}

#ifdef CONFIG_GENERIC_CLOCKEVENTS_COUPLED
bool lupos_ce_set_next_coupled(struct clock_event_device *dev, ktime_t expires)
{
	u64 cycles;

	if (unlikely(!ktime_expiry_to_cycles(dev->cs_id, expires, &cycles)))
		return false;

	if (IS_ENABLED(CONFIG_GENERIC_CLOCKEVENTS_COUPLED_INLINE))
		arch_inlined_clockevent_set_next_coupled(cycles, dev);
	else
		dev->set_next_coupled(cycles, dev);
	return true;
}
#endif

#ifdef CONFIG_GENERIC_CLOCKEVENTS_MIN_ADJUST
void lupos_ce_print_giving_up(void)
{
	printk_deferred(KERN_WARNING "CE: Reprogramming failure. Giving up\n");
}
#endif

#ifdef CONFIG_GENERIC_CLOCKEVENTS_MIN_ADJUST
void lupos_ce_print_increased(const char *name, u64 min_delta_ns)
{
	printk_deferred(KERN_WARNING "CE: %s increased min_delta_ns to %llu nsec\n",
			name ? name : "?", (unsigned long long)min_delta_ns);
}
#endif

#ifdef CONFIG_SYSFS
static const struct bus_type clockevents_subsys = {
	.name		= "clockevents",
	.dev_name       = "clockevent",
};

static DEFINE_PER_CPU(struct device, tick_percpu_dev);
static struct tick_device *tick_get_tick_dev(struct device *dev);

static ssize_t current_device_show(struct device *dev,
				   struct device_attribute *attr,
				   char *buf)
{
	struct tick_device *td;
	ssize_t count = 0;

	raw_spin_lock_irq(&clockevents_lock);
	td = tick_get_tick_dev(dev);
	if (td && td->evtdev)
		count = sysfs_emit(buf, "%s\n", td->evtdev->name);
	raw_spin_unlock_irq(&clockevents_lock);
	return count;
}
static DEVICE_ATTR_RO(current_device);

/* We don't support the abomination of removable broadcast devices */
static ssize_t unbind_device_store(struct device *dev,
				   struct device_attribute *attr,
				   const char *buf, size_t count)
{
	char name[CS_NAME_LEN];
	ssize_t ret = sysfs_get_uname(buf, name, count);

	if (ret < 0)
		return ret;

	ret = lupos_ce_unbind_name(name, dev->id);
	return ret ? ret : count;
}
static DEVICE_ATTR_WO(unbind_device);

#ifdef CONFIG_GENERIC_CLOCKEVENTS_BROADCAST
static struct device tick_bc_dev = {
	.init_name	= "broadcast",
	.id		= 0,
	.bus		= &clockevents_subsys,
};

static struct tick_device *tick_get_tick_dev(struct device *dev)
{
	return dev == &tick_bc_dev ? tick_get_broadcast_device() :
		&per_cpu(tick_cpu_device, dev->id);
}

static __init int tick_broadcast_init_sysfs(void)
{
	int err = device_register(&tick_bc_dev);

	if (!err)
		err = device_create_file(&tick_bc_dev, &dev_attr_current_device);
	return err;
}
#else
static struct tick_device *tick_get_tick_dev(struct device *dev)
{
	return &per_cpu(tick_cpu_device, dev->id);
}
static inline int tick_broadcast_init_sysfs(void) { return 0; }
#endif

static int __init tick_init_sysfs(void)
{
	int cpu;

	for_each_possible_cpu(cpu) {
		struct device *dev = &per_cpu(tick_percpu_dev, cpu);
		int err;

		dev->id = cpu;
		dev->bus = &clockevents_subsys;
		err = device_register(dev);
		if (!err)
			err = device_create_file(dev, &dev_attr_current_device);
		if (!err)
			err = device_create_file(dev, &dev_attr_unbind_device);
		if (err)
			return err;
	}
	return tick_broadcast_init_sysfs();
}

static int __init clockevents_init_sysfs(void)
{
	int err = subsys_system_register(&clockevents_subsys, NULL);

	if (!err)
		err = tick_init_sysfs();
	return err;
}
device_initcall(clockevents_init_sysfs);
#endif /* SYSFS */
