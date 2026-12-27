# SPDX-License-Identifier: GPL-2.0
#
# Makefile for the linux kernel.
#

# Defined before obj-y: the included *_rust.mk files expand obj-y with :=.
ifeq ($(CONFIG_RUST_KSYMS_COMMON),y)
ksyms-common-provider := ksyms_common_rust.o ksyms_common_helpers.o
$(obj)/ksyms_common_rust.o: modfile := kernel/ksyms_common
else
ksyms-common-provider := ksyms_common.o
endif
ifeq ($(CONFIG_RUST_EXEC_DOMAIN),y)
exec-domain-provider := exec_domain_rust.o exec_domain_helpers.o
$(obj)/exec_domain_rust.o: modfile := kernel/exec_domain
else
exec-domain-provider := exec_domain.o
endif
ifeq ($(CONFIG_RUST_ELFCOREHDR),y)
elfcorehdr-provider := elfcorehdr_rust.o elfcorehdr_helpers.o
$(obj)/elfcorehdr_rust.o: modfile := kernel/elfcorehdr
else
elfcorehdr-provider := elfcorehdr.o
endif
ifeq ($(CONFIG_RUST_RANGE),y)
range-provider := range_rust.o
$(obj)/range_rust.o: modfile := kernel/range
else
range-provider := range.o
endif

obj-y     = fork.o $(exec-domain-provider) $(if $(CONFIG_RUST_EXEC_STATE),exec_state_rust.o exec_state_helpers.o,exec_state.o) panic.o \
	    cpu.o exit.o softirq.o resource.o \
	    sysctl.o capability.o ptrace.o user.o \
	    signal.o sys.o umh.o workqueue.o pid.o task_work.o \
	    $(if $(CONFIG_RUST_KERNEL_EXTABLE),extable_rust.o extable_helpers.o,extable.o) params.o \
	    kthread.o sys_ni.o nsproxy.o nstree.o $(if $(CONFIG_RUST_NSCOMMON),nscommon_rust.o nscommon_helpers.o,nscommon.o) \
	    notifier.o $(if $(CONFIG_RUST_KSYSFS),ksysfs_rust.o ksysfs_helpers.o,ksysfs.o) cred.o reboot.o \
	    $(if $(CONFIG_RUST_ASYNC),async_rust.o async_helpers.o,async.o) $(range-provider) smpboot.o ucount.o \
	    $(if $(CONFIG_RUST_REGSET),regset_rust.o regset_helpers.o,regset.o) \
	    $(ksyms-common-provider)

include $(srctree)/kernel/fork_rust.mk
include $(srctree)/kernel/pid_rust.mk
include $(srctree)/kernel/exit_rust.mk
include $(srctree)/kernel/softirq_rust.mk
include $(srctree)/kernel/panic_rust.mk
include $(srctree)/kernel/kthread_rust.mk
include $(srctree)/kernel/task_work_rust.mk
include $(srctree)/kernel/nsproxy_rust.mk
include $(srctree)/kernel/cred_rust.mk
include $(srctree)/kernel/umh_rust.mk
include $(srctree)/kernel/ucount_rust.mk
include $(srctree)/kernel/nstree_rust.mk
include $(srctree)/kernel/user_accounting_rust.mk
include $(srctree)/kernel/capability_boot_rust.mk
include $(srctree)/kernel/smpboot_rust.mk
include $(srctree)/kernel/notifier_rust.mk

obj-$(CONFIG_MULTIUSER) += groups.o
obj-$(CONFIG_VHOST_TASK) += vhost_task.o

ifdef CONFIG_FUNCTION_TRACER
# Do not trace internal ftrace files
CFLAGS_REMOVE_irq_work.o = $(CC_FLAGS_FTRACE)
endif

# Branch profiling isn't noinstr-safe
ifdef CONFIG_TRACE_BRANCH_PROFILING
CFLAGS_context_tracking.o += -DDISABLE_BRANCH_PROFILING
endif

# Prevents flicker of uninteresting __do_softirq()/__local_bh_disable_ip()
# in coverage traces.
KCOV_INSTRUMENT_softirq.o := n
# Avoid KCSAN instrumentation in softirq ("No shared variables, all the data
# are CPU local" => assume no data races), to reduce overhead in interrupts.
KCSAN_SANITIZE_softirq.o = n
# These are called from save_stack_trace() on slub debug path,
# and produce insane amounts of uninteresting coverage.
KCOV_INSTRUMENT_extable.o := n
KCOV_INSTRUMENT_stacktrace.o := n
# Don't self-instrument.
KCOV_INSTRUMENT_kcov.o := n
# If sanitizers detect any issues in kcov, it may lead to recursion
# via printk, etc.
KASAN_SANITIZE_kcov.o := n
KCSAN_SANITIZE_kcov.o := n
UBSAN_SANITIZE_kcov.o := n
KMSAN_SANITIZE_kcov.o := n

CONTEXT_ANALYSIS_kcov.o := y
CFLAGS_kcov.o := $(call cc-option, -fno-conserve-stack) -fno-stack-protector

obj-y += sched/
obj-y += locking/
obj-y += power/
obj-y += printk/
obj-y += irq/
obj-y += rcu/
obj-y += livepatch/
obj-y += liveupdate/
obj-y += dma/
obj-y += entry/
obj-y += unwind/
obj-$(CONFIG_MODULES) += module/

obj-$(CONFIG_KCMP) += $(if $(CONFIG_RUST_KCMP),kcmp_rust.o kcmp_helpers.o,kcmp.o)
obj-$(CONFIG_FREEZER) += freezer.o
obj-$(CONFIG_PROFILING) += $(if $(CONFIG_RUST_PROFILE),profile_rust.o profile_helpers.o,profile.o)
obj-$(CONFIG_STACKTRACE) += stacktrace.o
obj-y += time/
obj-$(CONFIG_FUTEX) += futex/
obj-$(CONFIG_GENERIC_ISA_DMA) += $(if $(CONFIG_RUST_ISA_DMA_CHANNELS),dma_rust.o dma_helpers.o,dma.o)
obj-$(CONFIG_SMP) += smp.o
ifneq ($(CONFIG_SMP),y)
obj-y += up.o
endif
obj-$(CONFIG_UID16) += $(if $(CONFIG_RUST_UID16),uid16_rust.o uid16_helpers.o,uid16.o)
obj-$(CONFIG_MODULE_SIG_FORMAT) += module_signature.o
obj-$(CONFIG_KALLSYMS) += kallsyms.o
obj-$(CONFIG_KALLSYMS_SELFTEST) += kallsyms_selftest.o
obj-$(CONFIG_BSD_PROCESS_ACCT) += acct.o
obj-$(CONFIG_VMCORE_INFO) += vmcore_info.o $(elfcorehdr-provider)
obj-$(CONFIG_CRASH_RESERVE) += crash_reserve.o
obj-$(CONFIG_KEXEC_CORE) += kexec_core.o
obj-$(CONFIG_CRASH_DUMP) += crash_core.o
obj-$(CONFIG_CRASH_DM_CRYPT) += crash_dump_dm_crypt.o
obj-$(CONFIG_CRASH_DUMP_KUNIT_TEST) += crash_core_test.o
obj-$(CONFIG_KEXEC) += kexec.o
obj-$(CONFIG_KEXEC_FILE) += kexec_file.o
obj-$(CONFIG_KEXEC_ELF) += kexec_elf.o
obj-$(CONFIG_BACKTRACE_SELF_TEST) += backtracetest.o
obj-$(CONFIG_COMPAT) += $(if $(CONFIG_RUST_COMPAT),compat_rust.o compat_helpers.o,compat.o)
obj-$(CONFIG_CGROUPS) += cgroup/
obj-$(CONFIG_UTS_NS) += $(if $(CONFIG_RUST_UTS_NS),utsname_rust.o utsname_helpers.o,utsname.o)
obj-$(CONFIG_USER_NS) += user_namespace.o
obj-$(CONFIG_PID_NS) += pid_namespace.o
obj-$(CONFIG_IKCONFIG) += configs.o
obj-$(CONFIG_IKHEADERS) += kheaders.o
obj-$(CONFIG_SMP) += stop_machine.o
obj-$(CONFIG_AUDIT) += audit.o auditfilter.o
obj-$(CONFIG_AUDITSYSCALL) += auditsc.o audit_watch.o audit_fsnotify.o audit_tree.o
obj-$(CONFIG_GCOV_KERNEL) += gcov/
obj-$(CONFIG_KCOV) += kcov.o
obj-$(CONFIG_KPROBES) += kprobes.o
obj-$(CONFIG_FAIL_FUNCTION) += fail_function.o
obj-$(CONFIG_KGDB) += debug/
obj-$(CONFIG_DETECT_HUNG_TASK) += hung_task.o
obj-$(CONFIG_LOCKUP_DETECTOR) += watchdog.o
obj-$(CONFIG_HARDLOCKUP_DETECTOR_BUDDY) += watchdog_buddy.o
obj-$(CONFIG_HARDLOCKUP_DETECTOR_PERF) += watchdog_perf.o
obj-$(CONFIG_SECCOMP) += seccomp.o
obj-$(CONFIG_RELAY) += relay.o
obj-$(CONFIG_SYSCTL) += $(if $(CONFIG_RUST_UTSNAME_SYSCTL),utsname_sysctl_rust.o utsname_sysctl_helpers.o,utsname_sysctl.o)
obj-$(CONFIG_TASK_DELAY_ACCT) += delayacct.o
obj-$(CONFIG_TASKSTATS) += taskstats.o $(if $(CONFIG_RUST_TSACCT),tsacct_rust.o tsacct_helpers.o,tsacct.o)
obj-$(CONFIG_TRACEPOINTS) += tracepoint.o
obj-$(CONFIG_LATENCYTOP) += latencytop.o
obj-$(CONFIG_FUNCTION_TRACER) += trace/
obj-$(CONFIG_TRACING) += trace/
obj-$(CONFIG_TRACE_CLOCK) += trace/
obj-$(CONFIG_RING_BUFFER) += trace/
obj-$(CONFIG_TRACEPOINTS) += trace/
obj-$(CONFIG_RETHOOK) += trace/
obj-$(CONFIG_IRQ_WORK) += irq_work.o
obj-$(CONFIG_CPU_PM) += cpu_pm.o
obj-$(CONFIG_BPF) += bpf/
obj-$(CONFIG_KCSAN) += kcsan/
obj-$(CONFIG_SHADOW_CALL_STACK) += scs.o
obj-$(CONFIG_HAVE_STATIC_CALL) += static_call.o
obj-$(CONFIG_HAVE_STATIC_CALL_INLINE) += static_call_inline.o
obj-$(CONFIG_CFI) += cfi.o

obj-$(CONFIG_PERF_EVENTS) += events/

obj-$(CONFIG_USER_RETURN_NOTIFIER) += user-return-notifier.o
obj-$(CONFIG_PADATA) += padata.o
obj-$(CONFIG_JUMP_LABEL) += jump_label.o
obj-$(CONFIG_CONTEXT_TRACKING) += context_tracking.o
obj-$(CONFIG_TORTURE_TEST) += torture.o

obj-$(CONFIG_HAS_IOMEM) += $(if $(CONFIG_RUST_MEMREMAP),iomem_rust.o iomem_helpers.o,iomem.o)
obj-$(CONFIG_RSEQ) += rseq.o
ifeq ($(CONFIG_RUST_RSEQ),y)
obj-y += rseq_helpers.o
RUSTFLAGS_rseq.o += -Zfunction-sections=n
$(obj)/rseq.o: $(src)/rseq.rs $(objtree)/rust/bindings/rseq_generated.rs FORCE
	+$(call if_changed_rule,rustc_o_rs)

# Explicit targets have no implicit stem; keep the canonical owner identity.
$(addprefix $(obj)/,rseq.o rseq.s rseq.ll rseq.rsi .rust-listing/rseq.o): private modname-multi = \
    $(sort $(foreach m,$(multi-obj-ym),\
        $(if $(filter $(target-stem).o,$(call suffix-search,$m,.o,-objs -y -m)),$(m:.o=))))

# Inspection uses the selected source and its canonical per-object policy.
$(addprefix $(obj)/,rseq.s rseq.ll rseq.rsi): private target-stem := rseq
$(addprefix $(obj)/,rseq.s rseq.ll rseq.rsi): private part-of-builtin = $(if $(filter $(obj)/rseq.o,$(real-obj-y) $(lib-y)),y)
$(addprefix $(obj)/,rseq.s rseq.ll rseq.rsi): private part-of-module = $(if $(filter $(obj)/rseq.o,$(real-obj-m)),y)
$(obj)/rseq.s: $(src)/rseq.rs $(objtree)/rust/bindings/rseq_generated.rs FORCE
	+$(call if_changed_dep,rustc_s_rs)
$(obj)/rseq.ll: $(src)/rseq.rs $(objtree)/rust/bindings/rseq_generated.rs FORCE
	+$(call if_changed_dep,rustc_ll_rs)
$(obj)/rseq.rsi: $(src)/rseq.rs $(objtree)/rust/bindings/rseq_generated.rs FORCE
	+$(call if_changed_dep,rustc_rsi_rs)

# Debug information belongs only to this unlinked listing object.
$(obj)/.rust-listing/rseq.o: private target-stem := rseq
$(obj)/.rust-listing/rseq.o: private part-of-builtin = $(if $(filter $(obj)/rseq.o,$(real-obj-y) $(lib-y)),y)
$(obj)/.rust-listing/rseq.o: private part-of-module = $(if $(filter $(obj)/rseq.o,$(real-obj-m)),y)
$(obj)/.rust-listing/rseq.o: private override RUSTFLAGS_KERNEL += -Cdebuginfo=2
$(obj)/.rust-listing/rseq.o: private override RUSTFLAGS_MODULE += -Cdebuginfo=2
$(obj)/.rust-listing/rseq.o: private override KBUILD_CFLAGS += -g
$(obj)/.rust-listing/rseq.o: $(src)/rseq.rs $(objtree)/rust/bindings/rseq_generated.rs FORCE
	+$(call if_changed_rule,rustc_o_rs)
quiet_cmd_rseq_rust_lst_elf = LD      $@
      cmd_rseq_rust_lst_elf = $(LD) $(ld_flags) -r -o $@ $<
$(obj)/.rust-listing-elf/rseq.o: $(obj)/.rust-listing/rseq.o FORCE
	$(call if_changed,rseq_rust_lst_elf)
# Keep makelst's real System.map behavior, including creation and deletion.
quiet_cmd_rseq_rust_lst = MKLST   $@
      cmd_rseq_rust_lst = : System.map=$(if $(wildcard System.map),present,absent); \
	$(CONFIG_SHELL) $(srctree)/scripts/makelst $< System.map $(OBJDUMP) > $@
$(obj)/rseq.lst: $(obj)/.rust-listing-elf/rseq.o $(srctree)/scripts/makelst \
	$(wildcard System.map) FORCE
	$(call if_changed,rseq_rust_lst)
targets += rseq.s rseq.ll rseq.rsi rseq.lst \
	.rust-listing/rseq.o .rust-listing-elf/rseq.o
endif
obj-$(CONFIG_WATCH_QUEUE) += watch_queue.o

obj-$(CONFIG_RESOURCE_KUNIT_TEST) += resource_kunit.o
obj-$(CONFIG_SYSCTL_KUNIT_TEST) += sysctl-test.o

CFLAGS_kstack_erase.o += $(DISABLE_KSTACK_ERASE)
CFLAGS_kstack_erase.o += $(call cc-option,-mgeneral-regs-only)
obj-$(CONFIG_KSTACK_ERASE) += kstack_erase.o
KASAN_SANITIZE_kstack_erase.o := n
KCSAN_SANITIZE_kstack_erase.o := n
KCOV_INSTRUMENT_kstack_erase.o := n

obj-$(CONFIG_SCF_TORTURE_TEST) += scftorture.o

$(obj)/configs.o: $(obj)/config_data.gz

targets += config_data config_data.gz
$(obj)/config_data.gz: $(obj)/config_data FORCE
	$(call if_changed,gzip)

filechk_cat = cat $<

$(obj)/config_data: $(KCONFIG_CONFIG) FORCE
	$(call filechk,cat)

# kheaders_data.tar.xz
$(obj)/kheaders.o: $(obj)/kheaders_data.tar.xz

quiet_cmd_kheaders_data = GEN     $@
      cmd_kheaders_data = "$<" "$@" "$(obj)/kheaders-srclist" "$(obj)/kheaders-objlist" "$(KBUILD_BUILD_TIMESTAMP)"
      cmd_kheaders_data_dep = cat $(depfile) >> $(dot-target).cmd; rm -f $(depfile)

define rule_kheaders_data
	$(call cmd_and_savecmd,kheaders_data)
	$(call cmd,kheaders_data_dep)
endef

targets += kheaders_data.tar.xz
$(obj)/kheaders_data.tar.xz: $(src)/gen_kheaders.sh $(obj)/kheaders-srclist $(obj)/kheaders-objlist $(obj)/kheaders.md5 FORCE
	$(call if_changed_rule,kheaders_data)

# generated headers in objtree
#
# include/generated/utsversion.h is ignored because it is generated
# after gen_kheaders.sh is executed. (utsversion.h is unneeded for kheaders)
filechk_kheaders_objlist = \
	for d in include "arch/$(SRCARCH)/include"; do \
		find "$${d}/generated" ! -path "include/generated/utsversion.h" -a -name "*.h" -print; \
	done

$(obj)/kheaders-objlist: FORCE
	$(call filechk,kheaders_objlist)

# non-generated headers in srctree
filechk_kheaders_srclist = \
	for d in include "arch/$(SRCARCH)/include"; do \
		find "$(srctree)/$${d}" -path "$(srctree)/$${d}/generated" -prune -o -name "*.h" -print; \
	done

$(obj)/kheaders-srclist: FORCE
	$(call filechk,kheaders_srclist)

# Some files are symlinks. If symlinks are changed, kheaders_data.tar.xz should
# be rebuilt.
filechk_kheaders_md5sum = xargs -r -a $< stat -c %N | md5sum

$(obj)/kheaders.md5: $(obj)/kheaders-srclist FORCE
	$(call filechk,kheaders_md5sum)

clean-files := kheaders.md5 kheaders-srclist kheaders-objlist

# Private inspection sidecars remain cleanable after deselection.
clean-files += .rust-listing/ .rust-listing-elf/

# Rust owners of conditionally added objects must see the complete obj-y list.
include $(srctree)/kernel/groups_rust.mk
include $(srctree)/kernel/stop_machine_rust.mk
include $(srctree)/kernel/irq_work_rust.mk
include $(srctree)/kernel/freezer_rust.mk
