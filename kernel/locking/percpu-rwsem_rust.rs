// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for per-CPU reader-writer semaphores.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../../lib/native_barrier.rs"]
mod barrier;
#[path = "../../rust/ffi_export.rs"]
mod ffi_export;
#[path = "percpu-rwsem.rs"]
mod implementation;
#[allow(dead_code)]
#[path = "../../lib/native_list.rs"]
mod list;
#[allow(dead_code)]
#[path = "../../lib/native_percpu.rs"]
mod percpu;

/// The structures of the C headers.
mod layout {
    pub(crate) use kernel::bindings::{
        list_head, lock_class_key, percpu_rw_semaphore, rcu_sync, rcuwait, task_struct,
        wait_queue_entry, wait_queue_head,
    };
}

pub use implementation::*;

ffi_export::export_symbol!(__percpu_init_rwsem, __percpu_init_rwsem, "GPL", "");
ffi_export::export_symbol!(percpu_free_rwsem, percpu_free_rwsem, "GPL", "");
ffi_export::export_symbol!(__percpu_down_read, __percpu_down_read, "GPL", "");
ffi_export::export_symbol!(percpu_is_read_locked, percpu_is_read_locked, "GPL", "");
ffi_export::export_symbol!(percpu_down_write, percpu_down_write, "GPL", "");
ffi_export::export_symbol!(percpu_up_write, percpu_up_write, "GPL", "");
ffi_export::export_symbol!(__percpu_up_read, __percpu_up_read, "GPL", "");
