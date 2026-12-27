/* SPDX-License-Identifier: GPL-2.0 */

use core::ffi::{c_int, c_void};
use core::mem::size_of;
use core::ptr::null_mut;

use crate::layout::device;

const ENXIO: isize = 6;
const ENOMEM: isize = 12;

/// `IORESOURCE_SYSTEM_RAM`: `IORESOURCE_MEM | IORESOURCE_SYSRAM`.
const IORESOURCE_SYSTEM_RAM: usize = 0x0100_0200;
const IORES_DESC_NONE: usize = 0;

const REGION_INTERSECTS: c_int = 0;
const REGION_MIXED: c_int = 2;

const MEMREMAP_WB: usize = 1 << 0;
const MEMREMAP_WT: usize = 1 << 1;
const MEMREMAP_WC: usize = 1 << 2;

type Release = unsafe extern "C" fn(dev: *mut device, res: *mut c_void);
type Match = unsafe extern "C" fn(dev: *mut device, res: *mut c_void, data: *mut c_void) -> c_int;

// A device has empty structures without lockdep.
#[allow(improper_ctypes)]
extern "C" {
    fn region_intersects(offset: u64, size: usize, flags: usize, desc: usize) -> c_int;
    fn arch_memremap_wb(offset: u64, size: usize, flags: usize) -> *mut c_void;
    fn ioremap_wt(offset: u64, size: usize) -> *mut c_void;
    fn ioremap_wc(offset: u64, size: usize) -> *mut c_void;
    fn devres_add(dev: *mut device, res: *mut c_void);
    fn devres_free(res: *mut c_void);
    fn devres_release(
        dev: *mut device,
        release: Release,
        matches: Match,
        data: *mut c_void,
    ) -> c_int;

    // The page tables, the messages and the name of the resource, in iomem_helpers.c.
    fn lupos_iomem_ram_address(offset: u64, size: usize, flags: usize) -> *mut c_void;
    fn lupos_iomem_unmap(addr: *mut c_void);
    fn lupos_iomem_warn_mixed(offset: u64, size: usize);
    fn lupos_iomem_warn_ram(offset: u64, size: usize);
    fn lupos_iomem_warn_unmanaged();
    fn lupos_iomem_devres_alloc(
        dev: *mut device,
        release: Release,
        size: usize,
    ) -> *mut *mut c_void;
}

/// `ERR_PTR()`.
fn err_ptr(error: isize) -> *mut c_void {
    core::ptr::without_provenance_mut((-error) as usize)
}

/// Remap an iomem_resource as cacheable memory.
///
/// `flags` is any of MEMREMAP_WB, MEMREMAP_WT, MEMREMAP_WC, MEMREMAP_ENC, MEMREMAP_DEC.
///
/// memremap() is "ioremap" for cases where it is known that the resource
/// being mapped does not have i/o side effects and the __iomem
/// annotation is not applicable. In the case of multiple flags, the different
/// mapping types will be attempted in the order listed below until one of
/// them succeeds.
///
/// MEMREMAP_WB - matches the default mapping for System RAM on
/// the architecture.  This is usually a read-allocate write-back cache.
/// Moreover, if MEMREMAP_WB is specified and the requested remap region is RAM
/// memremap() will bypass establishing a new mapping and instead return
/// a pointer into the direct map.
///
/// MEMREMAP_WT - establish a mapping whereby writes either bypass the
/// cache or are written through to memory and never exist in a
/// cache-dirty state with respect to program visibility.  Attempts to
/// map System RAM with this mapping type will fail.
///
/// MEMREMAP_WC - establish a writecombine mapping, whereby writes may
/// be coalesced together (e.g. in the CPU's write buffers), but is otherwise
/// uncached. Attempts to map System RAM with this mapping type will fail.
#[no_mangle]
pub extern "C" fn memremap(offset: u64, size: usize, flags: usize) -> *mut c_void {
    // SAFETY: These functions check the range themselves.
    unsafe {
        let is_ram = region_intersects(offset, size, IORESOURCE_SYSTEM_RAM, IORES_DESC_NONE);
        let mut addr = null_mut();

        if flags == 0 {
            return null_mut();
        }

        if is_ram == REGION_MIXED {
            lupos_iomem_warn_mixed(offset, size);
            return null_mut();
        }

        // Try all mapping types requested until one returns non-NULL
        if flags & MEMREMAP_WB != 0 {
            // MEMREMAP_WB is special in that it can be satisfied
            // from the direct map.  Some archs depend on the
            // capability of memremap() to autodetect cases where
            // the requested range is potentially in System RAM.
            if is_ram == REGION_INTERSECTS {
                addr = lupos_iomem_ram_address(offset, size, flags);
            }
            if addr.is_null() {
                addr = arch_memremap_wb(offset, size, flags);
            }
        }

        // If we don't have a mapping yet and other request flags are
        // present then we will be attempting to establish a new virtual
        // address mapping.  Enforce that this mapping is not aliasing
        // System RAM.
        if addr.is_null() && is_ram == REGION_INTERSECTS && flags != MEMREMAP_WB {
            lupos_iomem_warn_ram(offset, size);
            return null_mut();
        }

        if addr.is_null() && flags & MEMREMAP_WT != 0 {
            addr = ioremap_wt(offset, size);
        }

        if addr.is_null() && flags & MEMREMAP_WC != 0 {
            addr = ioremap_wc(offset, size);
        }

        addr
    }
}

/// Undo `memremap()`.
///
/// # Safety
/// `addr` is what `memremap()` returned.
#[no_mangle]
pub unsafe extern "C" fn memunmap(addr: *mut c_void) {
    // SAFETY: Guaranteed by the caller.
    unsafe { lupos_iomem_unmap(addr) };
}

/// `devm_memremap_release()`.
unsafe extern "C" fn release(_dev: *mut device, res: *mut c_void) {
    // SAFETY: The resource is the address.
    unsafe { memunmap(*res.cast()) };
}

/// `devm_memremap_match()`.
unsafe extern "C" fn matches(_dev: *mut device, res: *mut c_void, data: *mut c_void) -> c_int {
    // SAFETY: The resource is the address.
    c_int::from(unsafe { *res.cast::<*mut c_void>() } == data)
}

/// `memremap()`, undone when the driver leaves the device. Returns an error pointer.
///
/// # Safety
/// `dev` is valid.
#[no_mangle]
pub unsafe extern "C" fn devm_memremap(
    dev: *mut device,
    offset: u64,
    size: usize,
    flags: usize,
) -> *mut c_void {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let res = lupos_iomem_devres_alloc(dev, release, size_of::<*mut c_void>());
        if res.is_null() {
            return err_ptr(ENOMEM);
        }

        let addr = memremap(offset, size, flags);
        if addr.is_null() {
            devres_free(res.cast());
            return err_ptr(ENXIO);
        }

        *res = addr;
        devres_add(dev, res.cast());
        addr
    }
}

/// Undo `devm_memremap()`.
///
/// # Safety
/// `dev` is valid, and `addr` is what `devm_memremap()` returned for it.
#[no_mangle]
pub unsafe extern "C" fn devm_memunmap(dev: *mut device, addr: *mut c_void) {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        if devres_release(dev, release, matches, addr) != 0 {
            lupos_iomem_warn_unmanaged();
        }
    }
}
