# SPDX-License-Identifier: GPL-2.0
# Retain owner admission and native header prerequisites. Only the canonical
# sched_ext_bindgen.mk owns a generated target or parameter input.

sched-ext-native-headers += \
    $(srctree)/kernel/sched/ext/sched_ext_idle_bindings.h \
    $(srctree)/kernel/sched/ext/internal.h $(srctree)/kernel/sched/ext/idle.h \
    $(srctree)/kernel/sched/ext/cid.h $(srctree)/kernel/sched/ext/sub.h
