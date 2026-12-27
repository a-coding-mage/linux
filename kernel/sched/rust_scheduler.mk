# SPDX-License-Identifier: GPL-2.0-only
# CONFIG_RUST_SCHEDULER: replace core.o, fair.o, build_policy.o and build_utility.o
# with one Rust object per original source file, each followed by its C leaves.
# Included at the end of kernel/sched/Makefile, after sched_idle_clock_rust.mk.
ifeq ($(CONFIG_RUST_SCHEDULER),y)
include $(srctree)/scripts/Makefile.rust-native-policy

# Initcalls of one level run in link order, so this is the order in which
# build_policy.c and build_utility.c include the original files.
rust-sched-$(CONFIG_RUST_SCHED_CORE) += core
rust-sched-$(CONFIG_RUST_SCHED_FAIR) += fair
rust-sched-$(CONFIG_RUST_SCHED_RT) += rt
rust-sched-$(CONFIG_RUST_SCHED_SUPPORT) += cpudeadline
rust-sched-$(CONFIG_RUST_SCHED_PELT) += sched_pelt
rust-sched-$(CONFIG_RUST_SCHED_CPUTIME) += cputime
rust-sched-$(CONFIG_RUST_SCHED_DEADLINE) += deadline
rust-sched-$(CONFIG_RUST_SCHED_EXT_CORE) += ext/ext
rust-sched-$(CONFIG_RUST_SCHED_EXT_CID) += ext/cid
rust-sched-$(CONFIG_RUST_SCHED_EXT_ARENA) += ext/arena
rust-sched-$(CONFIG_RUST_SCHED_EXT_IDLE) += ext/idle
rust-sched-$(CONFIG_RUST_SCHED_EXT_SUB) += ext/sub
rust-sched-$(CONFIG_RUST_SCHED_SYSCALLS) += syscalls
rust-sched-$(CONFIG_RUST_SCHED_CPUACCT) += cpuacct
rust-sched-$(CONFIG_RUST_SCHED_CPUFREQ) += cpufreq
rust-sched-$(CONFIG_RUST_SCHED_CPUFREQ_SCHEDUTIL) += cpufreq_schedutil
rust-sched-$(CONFIG_RUST_SCHED_DEBUG) += debug
rust-sched-$(CONFIG_RUST_SCHED_STATS) += stats
rust-sched-$(CONFIG_RUST_SCHED_LOADAVG) += loadavg
rust-sched-$(CONFIG_RUST_SCHED_WAITING) += sched_waiting
rust-sched-$(CONFIG_RUST_SCHED_SUPPORT) += cpupri
rust-sched-$(CONFIG_RUST_SCHED_STOP_TASK) += stop_task
rust-sched-$(CONFIG_RUST_SCHED_TOPOLOGY) += topology
rust-sched-$(CONFIG_RUST_SCHED_CORE_COOKIE) += core_sched
rust-sched-$(CONFIG_RUST_SCHED_PSI) += psi
rust-sched-$(CONFIG_RUST_SCHED_MEMBARRIER) += membarrier
rust-sched-$(CONFIG_RUST_SCHED_ISOLATION) += isolation
rust-sched-$(CONFIG_RUST_SCHED_AUTOGROUP) += autogroup

rust-sched-leaves-core := sched_core_native
rust-sched-leaves-fair := fair_native
rust-sched-leaves-rt := rt_native
rust-sched-leaves-cpudeadline := sched_support_cpudl_primitives
rust-sched-leaves-sched_pelt := sched_pelt_native
rust-sched-leaves-cputime := cputime_primitives
rust-sched-leaves-deadline := deadline_native
rust-sched-leaves-ext/ext := ext/sched_ext_core_native \
    ext/sched_ext_core_bypass_native ext/sched_ext_core_cgroup_native \
    ext/sched_ext_core_consume_native ext/sched_ext_core_deferred_kick_native \
    ext/sched_ext_core_enqueue_native ext/sched_ext_core_exit_dump_native \
    ext/sched_ext_core_kfunc_dispatch_native \
    ext/sched_ext_core_kfunc_dsq_native \
    ext/sched_ext_core_object_lifetime_native ext/sched_ext_core_pick_native \
    ext/sched_ext_core_placement_tick_native \
    ext/sched_ext_core_query_events_native \
    ext/sched_ext_core_registration_init_native \
    ext/sched_ext_core_root_transition_native \
    ext/sched_ext_core_slice_cursor_native \
    ext/sched_ext_core_structops_btf_native \
    ext/sched_ext_core_task_lifetime_native
rust-sched-leaves-ext/cid := ext/sched_ext_cid_native
rust-sched-leaves-ext/arena := ext/sched_ext_arena_native
rust-sched-leaves-ext/idle := ext/sched_ext_idle_native \
    ext/sched_ext_idle_metadata
rust-sched-leaves-ext/sub := ext/sched_ext_sub_native \
    ext/sched_ext_sub_branch_native ext/sched_ext_sub_caps_native \
    ext/sched_ext_sub_ecaps_native ext/sched_ext_sub_lifecycle_native \
    ext/sched_ext_sub_rescue_native ext/sched_ext_sub_metadata
rust-sched-leaves-syscalls := sched_syscalls_primitives \
    sched_syscalls_registration
rust-sched-leaves-cpuacct := sched_cpuacct_primitives
rust-sched-leaves-cpufreq := sched_cpufreq_hooks
rust-sched-leaves-cpufreq_schedutil := sched_cpufreq_schedutil
rust-sched-leaves-debug := sched_debug_native sched_debug_registration
rust-sched-leaves-stats := sched_stats_primitives
rust-sched-leaves-loadavg := sched_loadavg_primitives
rust-sched-leaves-sched_waiting := sched_waiting_native
rust-sched-leaves-cpupri := sched_support_cpupri_primitives
rust-sched-leaves-stop_task := sched_stop_task_native
rust-sched-leaves-topology := sched_topology_primitives \
    sched_topology_build_primitives sched_topology_cache_primitives \
    sched_topology_energy_primitives sched_topology_groups_primitives \
    sched_topology_init_primitives sched_topology_numa_primitives \
    sched_topology_root_primitives
rust-sched-leaves-core_sched := sched_core_cookie_native
rust-sched-leaves-psi := psi_native
rust-sched-leaves-membarrier := sched_membarrier_primitives
rust-sched-leaves-isolation := sched_isolation_primitives
rust-sched-leaves-autogroup := sched_autogroup_primitives

rust-sched-utility := autogroup core_sched cpuacct cpufreq cpufreq_schedutil cpupri debug isolation \
    loadavg membarrier psi sched_waiting stats stop_task topology

rust-sched-objs = $(foreach r,$(1),$(r).o $(addsuffix .o,$(rust-sched-leaves-$(r))))
rust-sched-policy-y := $(filter-out core fair $(rust-sched-utility),$(rust-sched-y))
rust-sched-utility-y := $(filter $(rust-sched-utility),$(rust-sched-y))
obj-y := $(patsubst core.o,$(call rust-sched-objs,core),$(obj-y))
obj-y := $(patsubst fair.o,$(call rust-sched-objs,fair),$(obj-y))
obj-y := $(patsubst build_policy.o,$(call rust-sched-objs,$(rust-sched-policy-y)),$(obj-y))
obj-y := $(patsubst build_utility.o,$(call rust-sched-objs,$(rust-sched-utility-y)),$(obj-y))

# Leaves keep the flags of the object that their code came from.
CFLAGS_sched_core_native.o += $(CFLAGS_core.o)
CFLAGS_fair_native.o += $(CFLAGS_fair.o)
CONTEXT_ANALYSIS_sched_core_native.o := y
CONTEXT_ANALYSIS_fair_native.o := y

# rustc would name core.rs after the core library itself.
RUSTFLAGS_core.o += --crate-name sched_core
RUST_ALLOWED_FEATURES_core.o += link_llvm_intrinsics

# C leaves whose bodies Clang may inline into their Rust root. The flags must be
# those of the leaf's own object, so its name replaces the target's.
define rust-sched-inline-rule
$$(obj)/$(1).inline.ll: private target-stem := $(1)
$$(obj)/$(1).inline.ll: private basetarget := $(notdir $(1))
$$(obj)/$(1).inline.ll: private part-of-builtin := y
$$(obj)/$(1).inline.ll: private part-of-module :=
$$(obj)/$(1).inline.ll: $$(src)/$(1).c $$(rust-native-policy-inputs) FORCE
	$$(call if_changed_dep,rust_native_inline)
targets += $(1).inline.ll
endef
rust-sched-inline = $(if $(rust-native-policy),$(patsubst %,$(obj)/%.inline.ll,$(rust-sched-leaves-$(1))))
ifeq ($(rust-native-policy),y)
$(foreach r,$(rust-sched-y),$(foreach l,$(rust-sched-leaves-$(r)),$(eval $(call rust-sched-inline-rule,$(l)))))
endif

# $(1): root, for example "rt" or "ext/cid". ext/idle and idle share a stem, so
# the policy owner is named here instead of being derived from the stem.
define rust-sched-rules
RUSTFLAGS_$(notdir $(1)).o += -Zfunction-sections=n
RUSTC_OUT_DIR_$(notdir $(1)).o = $$(dir $$@).$$(notdir $$@).rustc/
rust-sched-targets-$(1) := $$(addprefix $$(obj)/$(1),.o .s .ll .rsi) \
    $$(obj)/.rust-sched-listing/$(1).o
$$(rust-sched-targets-$(1)): private target-stem := $(notdir $(1))
$$(rust-sched-targets-$(1)): private rust-native-policy-owner := $$(obj)/$(1)
$$(rust-sched-targets-$(1)): private rust-native-inline := $(call rust-sched-inline,$(1))
$$(filter-out %.rsi %.lst,$$(rust-sched-targets-$(1))): $(call rust-sched-inline,$(1))
$$(rust-sched-targets-$(1)): private part-of-builtin := y
$$(rust-sched-targets-$(1)): private part-of-module :=
$$(obj)/$(1).o: $$(src)/$(1).rs $$(objtree)/rust/bindings.o $$(rust-native-policy-inputs) FORCE
	+$$(call if_changed_rule,$$(if $$(rust-native-policy),rust_native_o,rustc_o_rs))
$$(obj)/$(1).s: $$(src)/$(1).rs $$(objtree)/rust/bindings.o $$(rust-native-policy-inputs) FORCE
	+$$(call if_changed_dep,$$(if $$(rust-native-policy),rust_native_s,rustc_s_rs))
$$(obj)/$(1).ll: $$(src)/$(1).rs $$(objtree)/rust/bindings.o $$(rust-native-policy-inputs) FORCE
	+$$(call if_changed_dep,$$(if $$(rust-native-policy),rust_native_ll,rustc_ll_rs))
$$(obj)/$(1).rsi: $$(src)/$(1).rs $$(objtree)/rust/bindings.o FORCE
	+$$(call if_changed_dep,sched_idle_clock_rsi)
$$(obj)/.rust-sched-listing/$(1).o: private override RUSTFLAGS_KERNEL += -Cdebuginfo=2
$$(obj)/.rust-sched-listing/$(1).o: private override KBUILD_CFLAGS += -g
$$(obj)/.rust-sched-listing/$(1).o: $$(src)/$(1).rs $$(objtree)/rust/bindings.o $$(rust-native-policy-inputs) FORCE
	+$$(call if_changed_rule,$$(if $$(rust-native-policy),rust_native_o,rustc_o_rs))
$$(obj)/.rust-sched-listing-elf/$(1).o: $$(obj)/.rust-sched-listing/$(1).o FORCE
	$$(call if_changed,sched_idle_clock_lst_elf)
$$(obj)/$(1).lst: $$(obj)/.rust-sched-listing-elf/$(1).o \
    $$(srctree)/scripts/makelst $$(wildcard System.map) FORCE
	$$(call if_changed,sched_idle_clock_lst)
targets += $(1).s $(1).ll $(1).rsi $(1).lst \
    .rust-sched-listing/$(1).o .rust-sched-listing-elf/$(1).o
clean-files += $$(foreach e,o s ll rsi,$$(dir $(1)).$(notdir $(1)).$$(e).rustc/)
endef
$(foreach r,$(rust-sched-y),$(eval $(call rust-sched-rules,$(r))))
clean-files += .rust-sched-listing/ .rust-sched-listing-elf/
endif
