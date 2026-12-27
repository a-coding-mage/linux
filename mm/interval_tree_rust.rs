// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the reverse mapping interval trees.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "interval_tree.rs"]
mod implementation;
#[path = "../lib/native_rbtree.rs"]
mod rbtree;

/// The structures of the C headers.
mod layout {
    use core::mem::offset_of;
    use kernel::bindings;
    pub(crate) use kernel::bindings::{address_space, anon_vma, anon_vma_chain, vm_area_struct};

    type Shared = bindings::vm_area_struct__bindgen_ty_3;

    pub(crate) const PAGE_SHIFT: u32 = bindings::PAGE_SHIFT;
    pub(crate) const VMA_RB: usize = offset_of!(vm_area_struct, shared) + offset_of!(Shared, rb);
    pub(crate) const VMA_SUBTREE_LAST: usize =
        offset_of!(vm_area_struct, shared) + offset_of!(Shared, rb_subtree_last);
    pub(crate) const AVC_RB: usize = offset_of!(anon_vma_chain, rb);
    pub(crate) const AVC_SUBTREE_LAST: usize = offset_of!(anon_vma_chain, rb_subtree_last);

    /// `vm_start` and `vm_end`.
    ///
    /// # Safety
    /// `vma` is valid.
    #[inline(always)]
    pub(crate) unsafe fn vma_range(vma: *const vm_area_struct) -> (usize, usize) {
        // SAFETY: Guaranteed by the caller. The other member of the union is only
        // for freed VMAs.
        unsafe {
            let range = &raw const (*vma).__bindgen_anon_1.__bindgen_anon_1;
            ((*range).vm_start, (*range).vm_end)
        }
    }

    /// The report of `VM_WARN_ON_ONCE_VMA()`.
    ///
    /// # Safety
    /// `vma` is valid.
    #[cfg(CONFIG_DEBUG_VM)]
    #[cold]
    pub(crate) unsafe fn warn_vma(vma: *const vm_area_struct) {
        use core::ffi::c_void;
        use core::sync::atomic::{AtomicBool, Ordering};
        extern "C" {
            fn dump_vma(vma: *const c_void);
        }
        static WARNED: AtomicBool = AtomicBool::new(false);

        if !WARNED.swap(true, Ordering::Relaxed) {
            // SAFETY: Guaranteed by the caller.
            unsafe { dump_vma(vma.cast()) };
            #[cfg(CONFIG_BUG)]
            kernel::warn_on!(true);
        }
    }

    /// `WARN_ON_ONCE()`.
    #[cfg(CONFIG_DEBUG_VM_RB)]
    pub(crate) fn warn_once(condition: bool) {
        use core::sync::atomic::{AtomicBool, Ordering};
        static WARNED: AtomicBool = AtomicBool::new(false);

        if condition && !WARNED.swap(true, Ordering::Relaxed) {
            #[cfg(CONFIG_BUG)]
            kernel::warn_on!(true);
        }
    }
}

pub use implementation::*;
pub use rbtree::RbRootCached;
