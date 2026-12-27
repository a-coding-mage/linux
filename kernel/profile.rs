// SPDX-License-Identifier: GPL-2.0-only
/*
 *  linux/kernel/profile.c
 *  Simple profiling. Manages a direct-mapped profile hit count buffer,
 *  with configurable resolution, support for restricting the cpus on
 *  which profiling is done, and switching between cpu time and
 *  schedule() calls via kernel command line parameters passed at boot.
 *
 *  Scheduler profiling support, Arjan van de Ven and Ingo Molnar,
 *	Red Hat, July 2004
 *  Consolidation of architecture support code for profiling,
 *	Nadia Yvette Chambers, Oracle, July 2004
 *  Amortized hit count accounting via per-cpu open-addressed hashtables
 *	to resolve timer interrupt livelocks, Nadia Yvette Chambers,
 *	Oracle, 2004
 */
use core::ffi::{c_int, c_void};
use core::ptr::null_mut;
use core::sync::atomic::{AtomicI32, AtomicPtr, AtomicU16, AtomicUsize, Ordering::Relaxed};

const ENOMEM: c_int = 12;
const EFAULT: isize = 14;
const EINVAL: c_int = 22;

const CPU_PROFILING: c_int = 1;
const SCHED_PROFILING: c_int = 2;
const KVM_PROFILING: c_int = 4;

/// A counter is an int, as is the step at the start of /proc/profile.
const COUNTER: usize = size_of::<c_int>();

#[allow(improper_ctypes)]
extern "C" {
    static _stext: [u8; 0];
    static _etext: [u8; 0];

    fn get_option(string: *mut *mut u8, value: *mut c_int) -> c_int;

    // In profile_helpers.c.
    fn lupos_profile_print_enabled(what: *const u8, shift: u32);
    fn lupos_profile_print_too_large(shift: u32);
    fn lupos_profile_alloc(bytes: usize) -> *mut AtomicI32;
    fn lupos_profile_kernel_pc(pc: *mut usize) -> bool;
    #[cfg(CONFIG_PROC_FS)]
    fn lupos_profile_put_byte(value: u8, to: *mut u8) -> bool;
    #[cfg(CONFIG_PROC_FS)]
    fn lupos_profile_copy_to_user(to: *mut u8, from: *const c_void, count: usize) -> bool;
}

/// What is profiled, or 0. Modules test it before they call `profile_hits()`.
#[no_mangle]
#[allow(non_upper_case_globals)]
#[link_section = ".data..read_mostly"]
pub static prof_on: AtomicI32 = AtomicI32::new(0);

/// The counters. Hits can come while they are allocated, by a write to
/// /sys/kernel/profiling; they are not counted before the buffer is there.
static BUFFER: AtomicPtr<AtomicI32> = AtomicPtr::new(null_mut());

/// How many counters there are.
static LEN: AtomicUsize = AtomicUsize::new(0);

/// How many bytes of the text, as a shift, share a counter.
static SHIFT: AtomicU16 = AtomicU16::new(0);

/// Set the shift from a parameter.
fn set_shift(value: c_int) {
    SHIFT.store(value.clamp(0, usize::BITS as c_int - 1) as u16, Relaxed);
}

/// Whether the string starts with `prefix`, which has no NUL.
///
/// # Safety
/// `string` ends with a NUL.
unsafe fn starts_with(string: *const u8, prefix: &[u8]) -> bool {
    // SAFETY: The comparison stops at the end of the string, which differs from the prefix.
    prefix
        .iter()
        .enumerate()
        .all(|(i, byte)| unsafe { *string.add(i) } == *byte)
}

/// The parameter "profile=", or a write to /sys/kernel/profiling.
///
/// # Safety
/// `string` ends with a NUL. Calls are serialized.
#[no_mangle]
pub unsafe extern "C" fn lupos_profile_setup(mut string: *mut u8) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let mut value = 0;

        let (what, name) = if starts_with(string, b"schedule") {
            (SCHED_PROFILING, c"schedule")
        } else if starts_with(string, b"kvm") {
            (KVM_PROFILING, c"kvm")
        } else {
            if get_option(&mut string, &mut value) != 0 {
                set_shift(value);
                prof_on.store(CPU_PROFILING, Relaxed);
                lupos_profile_print_enabled(core::ptr::null(), u32::from(SHIFT.load(Relaxed)));
            }
            return;
        };

        prof_on.store(what, Relaxed);
        let length = name.to_bytes().len();
        if *string.add(length) == b',' {
            string = string.add(length + 1);
        }
        if get_option(&mut string, &mut value) != 0 {
            set_shift(value);
        }
        lupos_profile_print_enabled(name.as_ptr().cast(), u32::from(SHIFT.load(Relaxed)));
    }
}

/// Allocate the counters, if profiling is enabled.
///
/// # Safety
/// Called at boot, or once later by a write to /sys/kernel/profiling.
#[no_mangle]
pub unsafe extern "C" fn profile_init() -> c_int {
    if prof_on.load(Relaxed) == 0 {
        return 0;
    }

    // only text is profiled
    let shift = SHIFT.load(Relaxed);
    let len = (&raw const _etext as usize - &raw const _stext as usize) >> shift;
    LEN.store(len, Relaxed);

    // SAFETY: The leaves have no requirements.
    unsafe {
        if len == 0 {
            lupos_profile_print_too_large(u32::from(shift));
            prof_on.store(0, Relaxed);
            return -EINVAL;
        }

        let buffer = lupos_profile_alloc(len * COUNTER);
        BUFFER.store(buffer, Relaxed);
        if buffer.is_null() {
            return -ENOMEM;
        }
    }
    0
}

/// Count hits of an address of the text.
#[no_mangle]
pub extern "C" fn profile_hits(kind: c_int, pc: *mut c_void, hits: u32) {
    let buffer = BUFFER.load(Relaxed);
    if prof_on.load(Relaxed) != kind || buffer.is_null() {
        return;
    }

    let index = (pc as usize).wrapping_sub(&raw const _stext as usize) >> SHIFT.load(Relaxed);
    if index < LEN.load(Relaxed) {
        // SAFETY: The buffer has room for `LEN` counters, and is never freed.
        unsafe { (*buffer.add(index)).fetch_add(hits as c_int, Relaxed) };
    }
}

/// Count the interrupted code, if it is the kernel's.
///
/// # Safety
/// Only called by the timer interrupt.
#[no_mangle]
pub unsafe extern "C" fn profile_tick(kind: c_int) {
    let mut pc = 0;

    // This is the old kernel-only legacy profiling
    // SAFETY: Guaranteed by the caller.
    if unsafe { lupos_profile_kernel_pc(&mut pc) } && prof_on.load(Relaxed) == kind {
        profile_hits(kind, pc as *mut c_void, 1);
    }
}

/// How many counters there are.
#[cfg(CONFIG_PROC_FS)]
#[no_mangle]
pub extern "C" fn lupos_profile_len() -> usize {
    LEN.load(Relaxed)
}

/// Forget all hits.
#[cfg(CONFIG_PROC_FS)]
#[no_mangle]
pub extern "C" fn lupos_profile_reset() {
    let buffer = BUFFER.load(Relaxed);
    for index in 0..LEN.load(Relaxed) {
        // SAFETY: The buffer has room for `LEN` counters. The file only exists with them.
        unsafe { (*buffer.add(index)).store(0, Relaxed) };
    }
}

/// This function accesses profiling information. The returned data is
/// binary: the sampling step and the actual contents of the profile
/// buffer. Use of the program readprofile is recommended in order to
/// get meaningful info out of these data.
///
/// # Safety
/// Only called to read /proc/profile, which exists if there are counters.
#[cfg(CONFIG_PROC_FS)]
#[no_mangle]
pub unsafe extern "C" fn lupos_profile_read(
    mut buf: *mut u8,
    mut count: usize,
    ppos: *mut i64,
) -> isize {
    // SAFETY: Guaranteed by the caller; the leaves check the addresses of user space.
    unsafe {
        let mut p = *ppos as usize;
        let step = ((1usize << SHIFT.load(Relaxed)) as u32).to_ne_bytes();
        let size = (LEN.load(Relaxed) + 1) * COUNTER;

        if p >= size {
            return 0;
        }
        count = count.min(size - p);

        let mut read = 0;
        while p < COUNTER && count > 0 {
            if !lupos_profile_put_byte(step[p], buf) {
                return -EFAULT;
            }
            buf = buf.wrapping_add(1);
            p += 1;
            count -= 1;
            read += 1;
        }
        // With `count` 0, `p` can still be in the step.
        let from = BUFFER
            .load(Relaxed)
            .cast::<u8>()
            .wrapping_add(p)
            .wrapping_sub(COUNTER);
        if !lupos_profile_copy_to_user(buf, from.cast(), count) {
            return -EFAULT;
        }
        read += count;
        *ppos += read as i64;
        read as isize
    }
}
