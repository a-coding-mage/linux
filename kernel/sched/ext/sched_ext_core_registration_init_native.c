// SPDX-License-Identifier: GPL-2.0
/* F17 native metadata, initialization/assertion sites and narrow leaves.
 * Explicit unqualified C runtime. Include only in the single original
 * build_policy envelope after the real F00/F02/F04/F05/F06/F07/F09/F13 pieces.
 * No private metadata extern workaround or separately linked native object.
 */

/* ext.c is part of build_policy.o: keep its module name for built-in modinfo,
 * dynamic debug and the length-checked extack prefixes in net headers. */
#undef KBUILD_MODNAME
#define KBUILD_MODNAME "build_policy"

#include <linux/btf.h>
#include "sched_ext_core_bindings.h"
#include "sched_ext_core_registration_init_bindings.h"

/* Class callbacks: ext.c's static names, signatures and kCFI types, defined
 * beside the class table. Each forwards to its one Rust body. */
static void enqueue_task_scx(struct rq *rq, struct task_struct *p, int core_enq_flags)
{
	lupos_scx_core_enq_enqueue_task_body(rq, p, core_enq_flags);
}
static bool dequeue_task_scx(struct rq *rq, struct task_struct *p, int core_deq_flags)
{
	return lupos_scx_core_enq_dequeue_task_body(rq, p, core_deq_flags);
}
static void yield_task_scx(struct rq *rq)
{
	lupos_scx_core_enq_yield_task_body(rq);
}
static bool yield_to_task_scx(struct rq *rq, struct task_struct *to)
{
	return lupos_scx_core_enq_yield_to_task_body(rq, to);
}
static void wakeup_preempt_scx(struct rq *rq, struct task_struct *p, int wake_flags)
{
	lupos_scx_core_enq_wakeup_preempt_body(rq, p, wake_flags);
}
static struct task_struct *pick_task_scx(struct rq *rq, struct rq_flags *rf)
{
	return lupos_scx_core_pick_task_body(rq, rf);
}
static void put_prev_task_scx(struct rq *rq, struct task_struct *p,
			      struct task_struct *next)
{
	lupos_scx_core_pick_put_prev_body(rq, p, next);
}
static void set_next_task_scx(struct rq *rq, struct task_struct *p, enum snt_e type)
{
	lupos_scx_core_pick_set_next_body(rq, p, type);
}
static int select_task_rq_scx(struct task_struct *p, int prev_cpu, int wake_flags)
{
	return lupos_scx_core_pt_select_task_rq_body(p, prev_cpu, wake_flags);
}
static void task_woken_scx(struct rq *rq, struct task_struct *p)
{
	lupos_scx_core_pt_task_woken_body(rq, p);
}
static void set_cpus_allowed_scx(struct task_struct *p, struct affinity_context *ac)
{
	lupos_scx_core_pt_set_cpus_allowed_body(p, ac);
}
#ifdef CONFIG_SCHED_CORE
static int task_is_throttled_scx(struct task_struct *p, int cpu)
{
	return lupos_scx_core_pick_task_is_throttled_body(p, cpu);
}
#endif
static void task_tick_scx(struct rq *rq, struct task_struct *curr, int queued)
{
	lupos_scx_core_pt_task_tick_body(rq, curr, queued);
}
static void switching_to_scx(struct rq *rq, struct task_struct *p)
{
	lupos_scx_core_task_switching_to_body(rq, p);
}
static void switched_from_scx(struct rq *rq, struct task_struct *p)
{
	lupos_scx_core_task_switched_from_body(rq, p);
}
static void switched_to_scx(struct rq *rq, struct task_struct *p)
{
	lupos_scx_core_task_switched_to_body(rq, p);
}
static void reweight_task_scx(struct rq *rq, struct task_struct *p,
			      const struct load_weight *lw)
{
	lupos_scx_core_task_reweight_body(rq, p, lw);
}
static void prio_changed_scx(struct rq *rq, struct task_struct *p, u64 oldprio)
{
	lupos_scx_core_task_prio_changed_body(rq, p, oldprio);
}
static void update_curr_scx(struct rq *rq)
{
	lupos_scx_ri_update_curr_body(rq);
}

/* init_sched_ext_class() installs these two IRQ work functions. */
static void deferred_irq_workfn(struct irq_work *irq_work)
{
	lupos_scx_core_deferred_irq_body(irq_work);
}
static void kick_cpus_irq_workfn(struct irq_work *irq_work)
{
	lupos_scx_core_deferred_kick_irq_body(irq_work);
}

/* BEGIN EXACT METADATA ext.c:4997-5038 */
/*
 * Omitted operations:
 *
 * - migrate_task_rq: Unnecessary as task to cpu mapping is transient.
 *
 * - task_fork/dead: We need fork/dead notifications for all tasks regardless of
 *   their current sched_class. Call them directly from sched core instead.
 */
DEFINE_SCHED_CLASS(ext) = {
	.enqueue_task		= enqueue_task_scx,
	.dequeue_task		= dequeue_task_scx,
	.yield_task		= yield_task_scx,
	.yield_to_task		= yield_to_task_scx,

	.wakeup_preempt		= wakeup_preempt_scx,

	.pick_task		= pick_task_scx,

	.put_prev_task		= put_prev_task_scx,
	.set_next_task		= set_next_task_scx,

	.select_task_rq		= select_task_rq_scx,
	.task_woken		= task_woken_scx,
	.set_cpus_allowed	= set_cpus_allowed_scx,

	.task_tick		= task_tick_scx,

	.switching_to		= switching_to_scx,
	.switched_from		= switched_from_scx,
	.switched_to		= switched_to_scx,
	.reweight_task		= reweight_task_scx,
	.prio_changed		= prio_changed_scx,

	.update_curr		= update_curr_scx,

#ifdef CONFIG_SCHED_CORE
	.task_is_throttled	= task_is_throttled_scx,
#endif

#ifdef CONFIG_UCLAMP_TASK
	.uclamp_enabled		= 1,
#endif
};
/* END EXACT METADATA */

static void sysrq_handle_sched_ext_reset(u8 key)
{
	lupos_scx_ri_sysrq_reset_body(key);
}

/* BEGIN EXACT METADATA ext.c:8401-8406 */
static const struct sysrq_key_op sysrq_sched_ext_reset_op = {
	.handler	= sysrq_handle_sched_ext_reset,
	.help_msg	= "reset-sched-ext(S)",
	.action_msg	= "Disable sched_ext and revert all tasks to CFS",
	.enable_mask	= SYSRQ_ENABLE_RTNICE,
};
/* END EXACT METADATA */

static void sysrq_handle_sched_ext_dump(u8 key)
{
	struct scx_exit_info ei = {
		.kind		= SCX_EXIT_NONE,
		.exit_cpu	= -1,
		.reason		= "SysRq-D",
	};

	lupos_scx_ri_sysrq_dump_body(key, &ei);
}

/* BEGIN EXACT METADATA ext.c:8421-8426 */
static const struct sysrq_key_op sysrq_sched_ext_dump_op = {
	.handler	= sysrq_handle_sched_ext_dump,
	.help_msg	= "dump-sched-ext(D)",
	.action_msg	= "Trigger sched_ext debug dump",
	.enable_mask	= SYSRQ_ENABLE_RTNICE,
};
/* END EXACT METADATA */

static int scx_pm_handler(struct notifier_block *nb, unsigned long event, void *ptr)
{
	/* Exact original guard definition/context attributes, not manual lock
	 * approximations; Rust returns through this native scope. No cross-FFI
	 * unwinding is permitted; native scope exit releases the RCU guard. */
	guard(rcu)();
	return lupos_scx_ri_pm_body(nb, event, ptr);
}

/* BEGIN EXACT METADATA ext.c:8658-8660 */
static struct notifier_block scx_pm_notifier = {
	.notifier_call = scx_pm_handler,
};
/* END EXACT METADATA */

void __init init_sched_ext_class(void)
{
	s32 v;

	/* Preserve native enum retention and WRITE_ONCE's configured semantics. */
	WRITE_ONCE(v, SCX_ENQ_WAKEUP | SCX_DEQ_SLEEP | SCX_KICK_PREEMPT |
		   SCX_TG_ONLINE);
	lupos_scx_ri_init_class_body();
}

/*
 * BPF schedulers look up the SCX_* values in vmlinux BTF when they are loaded,
 * and a type gets there only if some C object uses it. The code which used these
 * is Rust now, so name them: a missing one reads as 0 in the BPF program, e.g.
 * %SCX_SLICE_DFL then gives every task a 1ns slice.
 */
static __always_inline void scx_emit_btf_enums(void)
{
	BTF_TYPE_EMIT(enum scx_public_consts);
	BTF_TYPE_EMIT(enum scx_dsq_id_flags);
	BTF_TYPE_EMIT(enum scx_ent_flags);
	BTF_TYPE_EMIT(enum scx_ent_dsq_flags);
	BTF_TYPE_EMIT(enum scx_dsq_lnode_flags);
	BTF_TYPE_EMIT(enum scx_consts);
	BTF_TYPE_EMIT(enum scx_cid_consts);
	BTF_TYPE_EMIT(enum scx_cid_sched_consts);
	BTF_TYPE_EMIT(enum scx_exit_kind);
	BTF_TYPE_EMIT(enum scx_exit_code);
	BTF_TYPE_EMIT(enum scx_exit_flags);
	BTF_TYPE_EMIT(enum scx_ops_flags);
	BTF_TYPE_EMIT(enum scx_cpu_preempt_reason);
	BTF_TYPE_EMIT(enum scx_opi);
	BTF_TYPE_EMIT(enum scx_sched_pcpu_flags);
	BTF_TYPE_EMIT(enum scx_cap_flags);
	BTF_TYPE_EMIT(enum scx_wake_flags);
	BTF_TYPE_EMIT(enum scx_enq_flags);
	BTF_TYPE_EMIT(enum scx_deq_flags);
	BTF_TYPE_EMIT(enum scx_reenq_flags);
	BTF_TYPE_EMIT(enum scx_pick_idle_cpu_flags);
	BTF_TYPE_EMIT(enum scx_kick_flags);
	BTF_TYPE_EMIT(enum scx_tg_flags);
	BTF_TYPE_EMIT(enum scx_enable_state);
	BTF_TYPE_EMIT(enum scx_ops_state);
}

static int __init scx_init(void)
{
	scx_emit_btf_enums();

/* BEGIN EXACT ASSERTIONS ext.c:10894-10965 */
	/*
	 * sched_ext_ops_cid mirrors sched_ext_ops up to and including @priv.
	 * Both bpf_scx_init_member() and bpf_scx_check_member() use offsets
	 * from struct sched_ext_ops; sched_ext_ops_cid relies on those offsets
	 * matching for the shared fields. Catch any drift at boot.
	 */
#define CID_OFFSET_MATCH(cpu_field, cid_field)					\
	BUILD_BUG_ON(offsetof(struct sched_ext_ops, cpu_field) !=		\
		     offsetof(struct sched_ext_ops_cid, cid_field))
	/* data fields used by bpf_scx_init_member() */
	CID_OFFSET_MATCH(dispatch_max_batch, dispatch_max_batch);
	CID_OFFSET_MATCH(flags, flags);
	CID_OFFSET_MATCH(name, name);
	CID_OFFSET_MATCH(timeout_ms, timeout_ms);
	CID_OFFSET_MATCH(exit_dump_len, exit_dump_len);
	CID_OFFSET_MATCH(hotplug_seq, hotplug_seq);
	CID_OFFSET_MATCH(cid_shard_size, cid_shard_size);
	CID_OFFSET_MATCH(rescue_bandwidth_ppt, rescue_bandwidth_ppt);
	CID_OFFSET_MATCH(rescue_quantum_us, rescue_quantum_us);
	CID_OFFSET_MATCH(sub_cgroup_id, sub_cgroup_id);
	/* shared callbacks: the union view requires byte-for-byte offset match */
	CID_OFFSET_MATCH(enqueue, enqueue);
	CID_OFFSET_MATCH(dequeue, dequeue);
	CID_OFFSET_MATCH(dispatch, dispatch);
	CID_OFFSET_MATCH(tick, tick);
	CID_OFFSET_MATCH(runnable, runnable);
	CID_OFFSET_MATCH(running, running);
	CID_OFFSET_MATCH(stopping, stopping);
	CID_OFFSET_MATCH(quiescent, quiescent);
	CID_OFFSET_MATCH(yield, yield);
	CID_OFFSET_MATCH(core_sched_before, core_sched_before);
	CID_OFFSET_MATCH(set_weight, set_weight);
	CID_OFFSET_MATCH(update_idle, update_idle);
	CID_OFFSET_MATCH(init_task, init_task);
	CID_OFFSET_MATCH(exit_task, exit_task);
	CID_OFFSET_MATCH(enable, enable);
	CID_OFFSET_MATCH(disable, disable);
	CID_OFFSET_MATCH(dump, dump);
	CID_OFFSET_MATCH(dump_task, dump_task);
	CID_OFFSET_MATCH(sub_attach, sub_attach);
	CID_OFFSET_MATCH(sub_detach, sub_detach);
	CID_OFFSET_MATCH(sub_caps_updated, sub_caps_updated);
	CID_OFFSET_MATCH(sub_ecaps_updated, sub_ecaps_updated);
	CID_OFFSET_MATCH(sub_cid_sched_updated, sub_cid_sched_updated);
	CID_OFFSET_MATCH(sub_child_ecaps_updated, sub_child_ecaps_updated);
	CID_OFFSET_MATCH(init_cids, init_cids);
	CID_OFFSET_MATCH(init, init);
	CID_OFFSET_MATCH(exit, exit);
	/* renamed callbacks must occupy the same slot as their cpu-form sibling */
	CID_OFFSET_MATCH(select_cpu, select_cid);
	CID_OFFSET_MATCH(set_cpumask, set_cmask);
	CID_OFFSET_MATCH(cpu_online, cid_online);
	CID_OFFSET_MATCH(cpu_offline, cid_offline);
	CID_OFFSET_MATCH(dump_cpu, dump_cid);
#ifdef CONFIG_EXT_GROUP_SCHED
	CID_OFFSET_MATCH(cgroup_init, cpuctl_init);
	CID_OFFSET_MATCH(cgroup_exit, cpuctl_exit);
	CID_OFFSET_MATCH(cgroup_prep_move, cpuctl_prep_move);
	CID_OFFSET_MATCH(cgroup_move, cpuctl_move);
	CID_OFFSET_MATCH(cgroup_cancel_move, cpuctl_cancel_move);
	CID_OFFSET_MATCH(cgroup_set_weight, cpuctl_set_weight);
	CID_OFFSET_MATCH(cgroup_set_bandwidth, cpuctl_set_bandwidth);
	CID_OFFSET_MATCH(cgroup_set_idle, cpuctl_set_idle);
#endif
	/* @priv tail must align since both share the same data block */
	CID_OFFSET_MATCH(priv, priv);
	/*
	 * cid-form must end exactly at @priv - scx_validate_ops() skips
	 * cpu_acquire/cpu_release for cid-form because reading those fields
	 * past the BPF allocation would be UB.
	 */
	BUILD_BUG_ON(offsetof(struct sched_ext_ops_cid, __end) !=
		     offsetofend(struct sched_ext_ops, priv));
#undef CID_OFFSET_MATCH
/* END EXACT ASSERTIONS */
	return lupos_scx_ri_init_body();
}
__initcall(scx_init);

/*
 * Compatibility markers for userspace. Existence of a marker function
 * represents that the kernel supports that sched-ext feature.
 *
 * scx_compat_marker_cgroup_set_bandwidth_may_sleep: advertises that
 * ops.cgroup_set_bandwidth() may be implemented as a sleepable callback.
 */
#ifdef CONFIG_EXT_GROUP_SCHED
DEFINE_SCX_COMPAT_MARKER(cgroup_set_bandwidth_may_sleep);
#endif

/* No kfunc diagnostic scope encloses any F17 helper or record. */
/* Distinct original rcu_dereference sites retain distinct lockdep state. */
struct scx_sched *lupos_scx_ri_reset_root_rcu(void)
{ return rcu_dereference(scx_root); }
struct scx_sched *lupos_scx_ri_pm_root_rcu(void)
{ return rcu_dereference(scx_root); }
bool lupos_scx_ri_likely_sched(struct scx_sched *sch)
{ return likely(sch); }
void lupos_scx_ri_info_not_loaded(void)
{ pr_info("sched_ext: BPF schedulers not loaded\n"); }
void lupos_scx_ri_for_each_sched_rcu(struct scx_exit_info *ei)
{
	struct scx_sched *sch;

	/* Exact native iterator/protection diagnostics; no extra RCU guard. */
	list_for_each_entry_rcu(sch, &scx_sched_all, all)
		lupos_scx_ri_dump_one_body(sch, ei);
}

void __init lupos_scx_ri_idle_init_masks(void)
{ scx_idle_init_masks(); }
void __init lupos_scx_ri_for_each_possible_cpu(void)
{
	s32 cpu;

	/* CONFIG-specific CPU iteration remains native, including UP behavior. */
	for_each_possible_cpu(cpu)
		lupos_scx_ri_init_cpu_body(cpu);
}
struct rq *__init lupos_scx_ri_cpu_rq(s32 cpu)
{ return cpu_rq(cpu); }
void __init lupos_scx_ri_init_local_dsq(struct rq *rq)
{
	/* F09's existing exported Rust body owns DSQ initialization. */
	BUG_ON(scx_init_dsq(&rq->scx.local_dsq, SCX_DSQ_LOCAL, NULL));
}
#ifdef CONFIG_EXT_SUB_SCHED
void __init lupos_scx_ri_init_reject_dsq(struct rq *rq)
{ BUG_ON(scx_init_dsq(&rq->scx.reject_dsq, SCX_DSQ_REJECT, NULL)); }
void __init lupos_scx_ri_rescue_init(struct rq *rq)
{ scx_rescue_init(rq); }
void __init lupos_scx_ri_init_sched_hash(void)
{ BUG_ON(rhashtable_init(&scx_sched_hash, &scx_sched_hash_params)); }
#endif /* CONFIG_EXT_SUB_SCHED */
void __init lupos_scx_ri_init_list(struct list_head *head)
{ INIT_LIST_HEAD(head); }
void __init lupos_scx_ri_alloc_cpus_to_sync(struct rq *rq, int n)
{ BUG_ON(!zalloc_cpumask_var_node(&rq->scx.cpus_to_sync, GFP_KERNEL, n)); }
void __init lupos_scx_ri_init_reenq_lock(struct rq *rq)
{
	/* Keep the exact operand spelling and this single native lock-class key. */
	raw_spin_lock_init(&rq->scx.deferred_reenq_lock);
}
void __init lupos_scx_ri_init_deferred_irq(struct rq *rq)
{ rq->scx.deferred_irq_work = IRQ_WORK_INIT_HARD(deferred_irq_workfn); }
void __init lupos_scx_ri_init_kick_irq(struct rq *rq)
{ rq->scx.kick_cpus_irq_work = IRQ_WORK_INIT_HARD(kick_cpus_irq_workfn); }
bool __init lupos_scx_ri_cpu_online(s32 cpu)
{ return cpu_online(cpu); }
void __init lupos_scx_ri_mark_online(s32 cpu)
{ cpu_rq(cpu)->scx.flags |= SCX_RQ_ONLINE; }
void __init lupos_scx_ri_register_reset_key(void)
{ register_sysrq_key('S', &sysrq_sched_ext_reset_op); }
void __init lupos_scx_ri_register_dump_key(void)
{ register_sysrq_key('D', &sysrq_sched_ext_dump_op); }

int __init lupos_scx_ri_idle_init(void)
{ return scx_idle_init(); }
int __init lupos_scx_ri_cid_kfunc_init(void)
{ return scx_cid_kfunc_init(); }
int __init lupos_scx_ri_register_pm(void)
{ return register_pm_notifier(&scx_pm_notifier); }
struct kset *__init lupos_scx_ri_create_kset(void)
{ return kset_create_and_add("sched_ext", lupos_scx_core_object_uevent_ops(), kernel_kobj); }
int __init lupos_scx_ri_create_global_group(void)
{ return sysfs_create_group(&lupos_scx_core_kset()->kobj, lupos_scx_core_object_global_attr_group()); }

/* One native printk site per original diagnostic; no format rewrite, generic
 * logging wrapper or warning waiver. Source/line metadata remains held. */
void __init lupos_scx_ri_error_kfunc_sets(int ret)
{ pr_err("sched_ext: Failed to register kfunc sets (%d)\n", ret); }
void __init lupos_scx_ri_error_idle_init(int ret)
{ pr_err("sched_ext: Failed to initialize idle tracking (%d)\n", ret); }
void __init lupos_scx_ri_error_cid_kfuncs(int ret)
{ pr_err("sched_ext: Failed to register cid kfuncs (%d)\n", ret); }
void __init lupos_scx_ri_error_cpu_ops(int ret)
{ pr_err("sched_ext: Failed to register struct_ops (%d)\n", ret); }
void __init lupos_scx_ri_error_cid_ops(int ret)
{ pr_err("sched_ext: Failed to register cid struct_ops (%d)\n", ret); }
void __init lupos_scx_ri_error_pm(int ret)
{ pr_err("sched_ext: Failed to register PM notifier (%d)\n", ret); }
void __init lupos_scx_ri_error_kset(void)
{ pr_err("sched_ext: Failed to create /sys/kernel/sched_ext\n"); }
void __init lupos_scx_ri_error_global_group(void)
{ pr_err("sched_ext: Failed to add global attributes\n"); }
