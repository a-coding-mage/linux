# SPDX-License-Identifier: GPL-2.0

obj-y := irqdesc.o handle.o manage.o $(if $(CONFIG_RUST_IRQ_SPURIOUS),spurious_rust.o spurious_helpers.o,spurious.o) $(if $(CONFIG_RUST_IRQ_RESEND),resend_rust.o resend_helpers.o,resend.o) chip.o dummychip.o $(if $(CONFIG_RUST_IRQ_DEVRES),devres_rust.o devres_helpers.o,devres.o) kexec.o
obj-$(CONFIG_GENERIC_IRQ_CHIP) += generic-chip.o
obj-$(CONFIG_GENERIC_IRQ_PROBE) += $(if $(CONFIG_RUST_IRQ_AUTOPROBE),autoprobe_rust.o autoprobe_helpers.o,autoprobe.o)
obj-$(CONFIG_IRQ_DOMAIN) += irqdomain.o
obj-$(CONFIG_IRQ_SIM) += irq_sim.o
obj-$(CONFIG_PROC_FS) += proc.o
obj-$(CONFIG_GENERIC_PENDING_IRQ) += $(if $(CONFIG_RUST_IRQ_MIGRATION),migration_rust.o migration_helpers.o,migration.o)
obj-$(CONFIG_GENERIC_IRQ_MIGRATION) += cpuhotplug.o
obj-$(CONFIG_PM_SLEEP) += pm.o
obj-$(CONFIG_GENERIC_MSI_IRQ) += msi.o
obj-$(CONFIG_GENERIC_IRQ_IPI) += ipi.o
obj-$(CONFIG_GENERIC_IRQ_IPI_MUX) += ipi-mux.o
obj-$(CONFIG_SMP) += $(if $(CONFIG_RUST_IRQ_AFFINITY),affinity_rust.o affinity_helpers.o,affinity.o)
obj-$(CONFIG_GENERIC_IRQ_DEBUGFS) += debugfs.o
obj-$(CONFIG_GENERIC_IRQ_MATRIX_ALLOCATOR) += matrix.o
obj-$(CONFIG_IRQ_KUNIT_TEST) += irq_test.o
obj-$(CONFIG_REFCOUNT_INTERRUPT_KUNIT_TEST) += refcount_interrupt_test.o

include $(src)/irq_core_rust.mk
