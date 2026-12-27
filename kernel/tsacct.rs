// SPDX-License-Identifier: GPL-2.0-or-later
/*
 * tsacct.c - System accounting over taskstats interface
 *
 * Copyright (C) Jay Lan,	<jlan@sgi.com>
 */

use core::ffi::{c_int, c_uint, c_ulong};

use crate::layout::{mm_struct, pid_namespace, task_struct, taskstats, user_namespace, PAGE_SIZE};

const NSEC_PER_USEC: u64 = 1000;

const PF_EXITING: c_uint = 0x0000_0004;
const PF_FORKNOEXEC: c_uint = 0x0000_0040;
const PF_SUPERPRIV: c_uint = 0x0000_0100;
const PF_DUMPCORE: c_uint = 0x0000_0200;
const PF_SIGNALED: c_uint = 0x0000_0400;
const PF_KTHREAD: c_uint = 0x0020_0000;

const AFORK: u8 = 0x01;
const ASU: u8 = 0x02;
const ACORE: u8 = 0x08;
const AXSIG: u8 = 0x10;

const KB: u64 = 1024;
const KB_MASK: u64 = !(KB - 1);

/// `struct lupos_tsacct_ids` in tsacct_helpers.c.
#[repr(C)]
#[derive(Default)]
struct Ids {
    pid: u32,
    tgid: u32,
    ppid: u32,
    uid: u32,
    gid: u32,
    nice: c_int,
}

// The clocks, the counters of the memory, the IDs in a namespace and the lock-free reads
// of the CPU time, in tsacct_helpers.c.
#[allow(improper_ctypes)]
extern "C" {
    static lupos_tsacct_tick_nsec: u64;

    fn ktime_get() -> i64;
    fn mmput(mm: *mut mm_struct);
    fn get_task_mm(task: *mut task_struct) -> *mut mm_struct;

    fn lupos_tsacct_get_ids(
        user_ns: *mut user_namespace,
        pid_ns: *mut pid_namespace,
        tsk: *mut task_struct,
        ids: *mut Ids,
    );
    fn lupos_tsacct_group_start_time(tsk: *mut task_struct) -> u64;
    fn lupos_tsacct_start_seconds(tsk: *mut task_struct) -> i64;
    fn lupos_tsacct_cputime(tsk: *mut task_struct, utime: *mut u64, stime: *mut u64);
    fn lupos_tsacct_cputime_scaled(tsk: *mut task_struct, utime: *mut u64, stime: *mut u64);
    fn lupos_tsacct_rss(mm: *mut mm_struct) -> c_ulong;
    fn lupos_tsacct_hiwater_rss(mm: *mut mm_struct) -> c_ulong;
    fn lupos_tsacct_hiwater_vm(mm: *mut mm_struct) -> c_ulong;
    fn lupos_tsacct_irq_save() -> usize;
    fn lupos_tsacct_irq_restore(flags: usize);
}

/// fill in basic accounting fields
///
/// # Safety
/// The arguments are valid.
#[no_mangle]
pub unsafe extern "C" fn bacct_add_tsk(
    user_ns: *mut user_namespace,
    pid_ns: *mut pid_namespace,
    stats: *mut taskstats,
    tsk: *mut task_struct,
) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        // calculate task elapsed time in nsec
        let now_ns = ktime_get() as u64;
        // store whole group time first, or tsk's own if it's been released
        // Convert to micro seconds
        let start = lupos_tsacct_group_start_time(tsk);
        (*stats).ac_tgetime = now_ns.wrapping_sub(start) / NSEC_PER_USEC;
        let delta = now_ns.wrapping_sub((*tsk).start_time) / NSEC_PER_USEC;
        (*stats).ac_etime = delta;
        // Convert to seconds for btime (note y2106 limit)
        let btime = lupos_tsacct_start_seconds(tsk);
        (*stats).ac_btime = btime.clamp(0, i64::from(u32::MAX)) as u32;
        // Setting the clock back after suspend can make btime negative.
        (*stats).ac_btime64 = btime.max(0) as u64;

        let flags = (*tsk).flags;
        if flags & PF_EXITING != 0 {
            (*stats).ac_exitcode = (*tsk).exit_code as u32;
        }
        if (*tsk).exit_signal >= 0 && flags & PF_FORKNOEXEC != 0 {
            (*stats).ac_flag |= AFORK;
        }
        if flags & PF_SUPERPRIV != 0 {
            (*stats).ac_flag |= ASU;
        }
        if flags & PF_DUMPCORE != 0 {
            (*stats).ac_flag |= ACORE;
        }
        if flags & PF_SIGNALED != 0 {
            (*stats).ac_flag |= AXSIG;
        }

        let mut ids = Ids::default();
        lupos_tsacct_get_ids(user_ns, pid_ns, tsk, &mut ids);
        (*stats).ac_nice = ids.nice as u8;
        (*stats).ac_sched = (*tsk).policy as u8;
        (*stats).ac_pid = ids.pid;
        (*stats).ac_tgid = ids.tgid;
        (*stats).ac_ppid = ids.ppid;
        (*stats).ac_uid = ids.uid;
        (*stats).ac_gid = ids.gid;

        let (mut utime, mut stime) = (0, 0);
        lupos_tsacct_cputime(tsk, &mut utime, &mut stime);
        (*stats).ac_utime = utime / NSEC_PER_USEC;
        (*stats).ac_stime = stime / NSEC_PER_USEC;

        lupos_tsacct_cputime_scaled(tsk, &mut utime, &mut stime);
        (*stats).ac_utimescaled = utime / NSEC_PER_USEC;
        (*stats).ac_stimescaled = stime / NSEC_PER_USEC;

        (*stats).ac_minflt = (*tsk).min_flt as u64;
        (*stats).ac_majflt = (*tsk).maj_flt as u64;

        // strscpy_pad(): the name of a task may change while it is copied.
        let from = &raw const (*tsk).comm;
        let to = &mut *(&raw mut (*stats).ac_comm);
        to.fill(0);
        for (i, to) in to.iter_mut().enumerate().take((*from).len() - 1) {
            let c = (&raw const (*from)[i]).read_volatile();
            if c == 0 {
                break;
            }
            *to = c;
        }
    }
}

/// fill in extended accounting fields
///
/// # Safety
/// The arguments are valid.
#[no_mangle]
pub unsafe extern "C" fn xacct_add_tsk(stats: *mut taskstats, p: *mut task_struct) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        // convert pages-nsec/1024 to Mbyte-usec, see update_integrals()
        let mbyte_usec = |mem: u64| mem.wrapping_mul(PAGE_SIZE as u64) / (1000 * KB);
        (*stats).coremem = mbyte_usec((*p).acct_rss_mem1);
        (*stats).virtmem = mbyte_usec((*p).acct_vm_mem1);

        let mm = get_task_mm(p);
        if !mm.is_null() {
            // adjust to KB unit
            let kb = |pages: c_ulong| pages.wrapping_mul(PAGE_SIZE as u64) / KB;
            (*stats).hiwater_rss = kb(lupos_tsacct_hiwater_rss(mm));
            (*stats).hiwater_vm = kb(lupos_tsacct_hiwater_vm(mm));
            mmput(mm);
        }

        let io = &(*p).ioac;
        (*stats).read_char = io.rchar & KB_MASK;
        (*stats).write_char = io.wchar & KB_MASK;
        (*stats).read_syscalls = io.syscr & KB_MASK;
        (*stats).write_syscalls = io.syscw & KB_MASK;
        #[cfg(CONFIG_TASK_IO_ACCOUNTING)]
        {
            (*stats).read_bytes = io.read_bytes & KB_MASK;
            (*stats).write_bytes = io.write_bytes & KB_MASK;
            (*stats).cancelled_write_bytes = io.cancelled_write_bytes & KB_MASK;
        }
        #[cfg(not(CONFIG_TASK_IO_ACCOUNTING))]
        {
            (*stats).read_bytes = 0;
            (*stats).write_bytes = 0;
            (*stats).cancelled_write_bytes = 0;
        }
    }
}

/// `__acct_update_integrals()`.
///
/// # Safety
/// `tsk` is valid, and its memory stays.
unsafe fn update_integrals(tsk: *mut task_struct, utime: u64, stime: u64) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let mm = (*tsk).mm;
        if mm.is_null() || (*tsk).flags & PF_KTHREAD != 0 {
            return;
        }

        let time = stime.wrapping_add(utime);
        let delta = time.wrapping_sub((*tsk).acct_timexpd);

        if delta < lupos_tsacct_tick_nsec {
            return;
        }

        (*tsk).acct_timexpd = time;
        // Divide by 1024 to avoid overflow, and to avoid division.
        // The final unit reported to userspace is Mbyte-usecs,
        // the rest of the math is done in xacct_add_tsk.
        let integral = |pages: u64| delta.wrapping_mul(pages) >> 10;
        let rss = integral(lupos_tsacct_rss(mm));
        let total = integral((&raw const (*mm).__bindgen_anon_1.total_vm).read_volatile() as u64);
        (*tsk).acct_rss_mem1 = (*tsk).acct_rss_mem1.wrapping_add(rss);
        (*tsk).acct_vm_mem1 = (*tsk).acct_vm_mem1.wrapping_add(total);
    }
}

/// update mm integral fields in task_struct
///
/// # Safety
/// `tsk` is valid.
#[no_mangle]
pub unsafe extern "C" fn acct_update_integrals(tsk: *mut task_struct) {
    let (mut utime, mut stime) = (0, 0);

    // SAFETY: Guaranteed by the caller.
    unsafe {
        let flags = lupos_tsacct_irq_save();
        lupos_tsacct_cputime(tsk, &mut utime, &mut stime);
        update_integrals(tsk, utime, stime);
        lupos_tsacct_irq_restore(flags);
    }
}

/// update mm integral after cputime update
///
/// # Safety
/// `tsk` is valid.
#[no_mangle]
pub unsafe extern "C" fn acct_account_cputime(tsk: *mut task_struct) {
    // SAFETY: Guaranteed by the caller.
    unsafe { update_integrals(tsk, (*tsk).utime, (*tsk).stime) };
}

/// clear the mm integral fields in task_struct
///
/// # Safety
/// `tsk` is valid.
#[no_mangle]
pub unsafe extern "C" fn acct_clear_integrals(tsk: *mut task_struct) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        (*tsk).acct_timexpd = 0;
        (*tsk).acct_rss_mem1 = 0;
        (*tsk).acct_vm_mem1 = 0;
    }
}
