// SPDX-License-Identifier: GPL-2.0
// Copyright (C) 2007 Red Hat, Inc., Ingo Molnar; IBM Corporation.
// Rust source owner for kernel/sched/fair.c. Native ABI comes from the configured
// original scheduler headers and extracted private declarations, never replicas.
// SOURCE-COMMIT: d482bb509b7d065808de40ce78b5bca39f40b783
// RECONCILED-SOURCE-COMMIT: e1d84f501551943a11f4c5271e9f5c85d7e15168
// Generated native ABI declarations inherit only the existing bindings crate
// policy; handwritten scheduler code retains the kernel's ordinary diagnostics.
//! Rust source owner of kernel/sched/fair.c.
#![allow(missing_docs, non_upper_case_globals)]
// Without these features some helpers, arguments and blocks have no user left,
// as with the inline functions in the C unit.
#![cfg_attr(
    not(all(
        CONFIG_SMP,
        CONFIG_SCHEDSTATS,
        CONFIG_FAIR_GROUP_SCHED,
        CONFIG_CFS_BANDWIDTH,
        CONFIG_NUMA_BALANCING
    )),
    allow(dead_code, unused_mut, unused_unsafe, unused_variables)
)]
use kernel::bindings::sched_fair_native as b;
use b::fair_sched_class;
use core::cmp::{max, min};
use core::ptr::{addr_of, addr_of_mut, null_mut};
use kernel::ffi::{c_int, c_long, c_uint, c_ulong};
#[cfg(CONFIG_CFS_BANDWIDTH)]
const RUNTIME_INF: u64 = b::RUST_FAIR_RUNTIME_INF as u64;
include!("fair_once.rs");
macro_rules! feat {
    ($name:ident) => {
        b::$name()
    };
}
macro_rules! read_once {
    ($value:expr) => {
        FairOnce::read_once(addr_of!($value))
    };
}
macro_rules! write_once {
    ($value:expr, $new:expr) => {
        FairOnce::write_once(addr_of_mut!($value), $new)
    };
}
include!("fair_foundation.rs");
include!("fair_tail.rs");
