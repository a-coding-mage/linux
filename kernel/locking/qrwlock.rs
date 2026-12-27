// SPDX-License-Identifier: GPL-2.0-or-later
/*
 * Queued read/write locks
 *
 * (C) Copyright 2013-2014 Hewlett-Packard Development Company, L.P.
 *
 * Authors: Waiman Long <waiman.long@hp.com>
 */

use core::ffi::{c_int, c_uint};
use core::hint::spin_loop;
use core::sync::atomic::AtomicI32;
use core::sync::atomic::Ordering::{Acquire, Relaxed};

use crate::layout::qrwlock;

/// A writer is waiting.
const WAITING: c_int = 0x100;
/// A writer holds the lock.
const LOCKED: c_int = 0x0ff;
/// Reader count bias.
const READER: c_int = 1 << 9;

const SPIN: c_uint = 1 << 0;
const READ: c_uint = 1 << 1;
const WRITE: c_uint = 1 << 2;

// The spinlock, the interrupt state and the tracepoints, in qrwlock_helpers.c.
extern "C" {
    fn lupos_qrwlock_in_interrupt() -> bool;
    fn lupos_qrwlock_lock(lock: *mut qrwlock);
    fn lupos_qrwlock_unlock(lock: *mut qrwlock);
    fn lupos_qrwlock_contention_begin(lock: *mut qrwlock, flags: c_uint);
    fn lupos_qrwlock_contention_end(lock: *mut qrwlock);
}

/// Wait until no writer holds the lock.
#[inline(always)]
fn wait_for_writer(cnts: &AtomicI32) {
    while cnts.load(Acquire) & LOCKED != 0 {
        spin_loop();
    }
}

/// Acquire read lock of a queued rwlock, which the inline fast path did not get.
///
/// # Safety
/// `lock` is valid and the caller has added its reader.
#[no_mangle]
#[link_section = ".spinlock.text"]
pub unsafe extern "C" fn queued_read_lock_slowpath(lock: *mut qrwlock) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let cnts = AtomicI32::from_ptr((&raw mut (*lock).__bindgen_anon_1).cast());

        // Readers come here when they cannot get the lock without waiting
        if lupos_qrwlock_in_interrupt() {
            // Readers in interrupt context will get the lock immediately
            // if the writer is just waiting (not holding the lock yet),
            // so spin with ACQUIRE semantics until the lock is available
            // without waiting in the queue.
            wait_for_writer(cnts);
            return;
        }
        cnts.fetch_sub(READER, Relaxed);

        lupos_qrwlock_contention_begin(lock, SPIN | READ);

        // Put the reader into the wait queue
        lupos_qrwlock_lock(lock);
        cnts.fetch_add(READER, Relaxed);

        // The ACQUIRE semantics of the following spinning code ensure
        // that accesses can't leak upwards out of our subsequent critical
        // section in the case that the lock is currently held for write.
        wait_for_writer(cnts);

        // Signal the next one in queue to become queue head
        lupos_qrwlock_unlock(lock);

        lupos_qrwlock_contention_end(lock);
    }
}

/// Acquire write lock of a queued rwlock, which the inline fast path did not get.
///
/// # Safety
/// `lock` is valid.
#[no_mangle]
#[link_section = ".spinlock.text"]
pub unsafe extern "C" fn queued_write_lock_slowpath(lock: *mut qrwlock) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let cnts = AtomicI32::from_ptr((&raw mut (*lock).__bindgen_anon_1).cast());
        let try_lock = |old| cnts.compare_exchange(old, LOCKED, Acquire, Relaxed).is_ok();

        lupos_qrwlock_contention_begin(lock, SPIN | WRITE);

        // Put the writer into the wait queue
        lupos_qrwlock_lock(lock);

        // Try to acquire the lock directly if no reader is present
        if cnts.load(Relaxed) != 0 || !try_lock(0) {
            // Set the waiting flag to notify readers that a writer is pending
            cnts.fetch_or(WAITING, Relaxed);

            // When no more readers or writers, set the locked flag
            loop {
                while cnts.load(Relaxed) != WAITING {
                    spin_loop();
                }
                if try_lock(WAITING) {
                    break;
                }
            }
        }

        lupos_qrwlock_unlock(lock);

        lupos_qrwlock_contention_end(lock);
    }
}
