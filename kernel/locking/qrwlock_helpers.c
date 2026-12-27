// SPDX-License-Identifier: GPL-2.0-or-later
/*
 * Native leaves for the Rust slow paths of the queued rwlock: the spinlock, the interrupt
 * state and the tracepoints. The slow paths are in kernel/locking/qrwlock.rs.
 */

#include <linux/build_bug.h>
#include <linux/hardirq.h>
#include <linux/spinlock.h>
#include <trace/events/lock.h>

static_assert(_QW_WAITING == 0x100 && _QW_LOCKED == 0x0ff && _QR_BIAS == 1U << 9);
static_assert(LCB_F_SPIN == 1 && LCB_F_READ == 2 && LCB_F_WRITE == 4);
static_assert(offsetof(struct qrwlock, cnts) == 0);

bool lupos_qrwlock_in_interrupt(void);
void lupos_qrwlock_lock(struct qrwlock *lock);
void lupos_qrwlock_unlock(struct qrwlock *lock);
void lupos_qrwlock_contention_begin(struct qrwlock *lock, unsigned int flags);
void lupos_qrwlock_contention_end(struct qrwlock *lock);

bool __lockfunc lupos_qrwlock_in_interrupt(void)
{
	return in_interrupt();
}

void __lockfunc lupos_qrwlock_lock(struct qrwlock *lock)
	__context_unsafe(/* Rust unlocks */)
{
	arch_spin_lock(&lock->wait_lock);
}

void __lockfunc lupos_qrwlock_unlock(struct qrwlock *lock)
	__context_unsafe(/* Rust locks */)
{
	arch_spin_unlock(&lock->wait_lock);
}

void __lockfunc lupos_qrwlock_contention_begin(struct qrwlock *lock, unsigned int flags)
{
	trace_contention_begin(lock, flags);
}

void __lockfunc lupos_qrwlock_contention_end(struct qrwlock *lock)
{
	trace_contention_end(lock, 0);
}
