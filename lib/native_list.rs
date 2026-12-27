// SPDX-License-Identifier: GPL-2.0
//! `struct list_head` for Rust owners of C data structures, with the corruption
//! checks that the configuration selects in include/linux/list.h.

/// `struct list_head`.
#[repr(C)]
pub(crate) struct ListHead {
    pub(crate) next: *mut ListHead,
    pub(crate) prev: *mut ListHead,
}

#[cfg(CONFIG_LIST_HARDENED)]
extern "C" {
    fn __list_add_valid_or_report(
        new: *mut ListHead,
        prev: *mut ListHead,
        next: *mut ListHead,
    ) -> bool;
    fn __list_del_entry_valid_or_report(entry: *mut ListHead) -> bool;
}

/// # Safety
/// `prev` and `next` are neighbours in a list.
#[cfg(CONFIG_LIST_HARDENED)]
#[inline(always)]
unsafe fn add_valid(new: *mut ListHead, prev: *mut ListHead, next: *mut ListHead) -> bool {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if !cfg!(CONFIG_DEBUG_LIST) {
            if (*next).prev == prev && (*prev).next == next && new != prev && new != next {
                return true;
            }
            __list_add_valid_or_report(new, prev, next);
            return false;
        }
        __list_add_valid_or_report(new, prev, next)
    }
}

/// # Safety
/// `entry` is in a list or initialised.
#[cfg(CONFIG_LIST_HARDENED)]
#[inline(always)]
unsafe fn del_valid(entry: *mut ListHead) -> bool {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if !cfg!(CONFIG_DEBUG_LIST) {
            if (*(*entry).prev).next == entry && (*(*entry).next).prev == entry {
                return true;
            }
            __list_del_entry_valid_or_report(entry);
            return false;
        }
        __list_del_entry_valid_or_report(entry)
    }
}

/// `__list_add()`.
///
/// # Safety
/// `prev` and `next` are neighbours in a list and `new` is valid.
#[inline(always)]
unsafe fn add_between(new: *mut ListHead, prev: *mut ListHead, next: *mut ListHead) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        #[cfg(CONFIG_LIST_HARDENED)]
        if !add_valid(new, prev, next) {
            return;
        }

        (*next).prev = new;
        (*new).next = next;
        (*new).prev = prev;
        (&raw mut (*prev).next).write_volatile(new);
    }
}

/// `list_add()`: insert after `head`.
///
/// # Safety
/// `head` is in a list and `new` is valid.
#[inline(always)]
pub(crate) unsafe fn list_add(new: *mut ListHead, head: *mut ListHead) {
    // SAFETY: Guaranteed by the caller.
    unsafe { add_between(new, head, (*head).next) }
}

/// `list_add_tail()`: insert before `head`.
///
/// # Safety
/// `head` is in a list and `new` is valid.
#[inline(always)]
pub(crate) unsafe fn list_add_tail(new: *mut ListHead, head: *mut ListHead) {
    // SAFETY: Guaranteed by the caller.
    unsafe { add_between(new, (*head).prev, head) }
}

/// `list_del_init()`.
///
/// # Safety
/// `entry` is in a list or initialised.
#[inline(always)]
pub(crate) unsafe fn list_del_init(entry: *mut ListHead) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        #[cfg(CONFIG_LIST_HARDENED)]
        let valid = del_valid(entry);
        #[cfg(not(CONFIG_LIST_HARDENED))]
        let valid = true;

        if valid {
            let (next, prev) = ((*entry).next, (*entry).prev);
            (*next).prev = prev;
            (&raw mut (*prev).next).write_volatile(next);
        }
        (&raw mut (*entry).next).write_volatile(entry);
        (&raw mut (*entry).prev).write_volatile(entry);
    }
}

/// `list_empty()`.
///
/// # Safety
/// `head` is initialised.
#[inline(always)]
pub(crate) unsafe fn list_empty(head: *const ListHead) -> bool {
    // SAFETY: Guaranteed by the caller.
    unsafe { (&raw const (*head).next).read_volatile().cast_const() == head }
}

/// `list_del()`.
///
/// # Safety
/// `entry` is in a list.
#[allow(dead_code)]
#[inline(always)]
pub(crate) unsafe fn list_del(entry: *mut ListHead) {
    // `LIST_POISON1` and `LIST_POISON2`.
    #[cfg(CONFIG_ILLEGAL_POINTER_VALUE = "0xdead000000000000")]
    const DELTA: usize = 0xdead_0000_0000_0000;
    #[cfg(not(CONFIG_ILLEGAL_POINTER_VALUE = "0xdead000000000000"))]
    const DELTA: usize = 0;

    // SAFETY: Guaranteed by the caller.
    unsafe {
        #[cfg(CONFIG_LIST_HARDENED)]
        let valid = del_valid(entry);
        #[cfg(not(CONFIG_LIST_HARDENED))]
        let valid = true;

        if valid {
            let (next, prev) = ((*entry).next, (*entry).prev);
            (*next).prev = prev;
            (&raw mut (*prev).next).write_volatile(next);
        }
        (*entry).next = (0x100 + DELTA) as *mut ListHead;
        (*entry).prev = (0x122 + DELTA) as *mut ListHead;
    }
}
