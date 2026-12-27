# SPDX-License-Identifier: GPL-2.0-only
obj-y	= printk.o
# Keep printk_safe's original object slot and translation-unit identity.
ifeq ($(CONFIG_RUST_PRINTK_SAFE),y)
printk-safe-provider := printk_safe_rust.o printk_safe_helpers.o
$(obj)/printk_safe_rust.o: modfile := kernel/printk/printk_safe
else
printk-safe-provider := printk_safe.o
endif
obj-$(CONFIG_PRINTK)	+= $(printk-safe-provider) nbcon.o
obj-$(CONFIG_A11Y_BRAILLE_CONSOLE)	+= braille.o
obj-$(CONFIG_PRINTK_INDEX)	+= index.o

obj-$(CONFIG_PRINTK)                 += printk_support.o
printk_support-y	             := printk_ringbuffer.o
printk_support-$(CONFIG_SYSCTL)	     += sysctl.o

obj-$(CONFIG_PRINTK_RINGBUFFER_KUNIT_TEST) += printk_ringbuffer_kunit_test.o
