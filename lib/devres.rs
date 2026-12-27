// SPDX-License-Identifier: GPL-2.0

use core::ffi::{c_char, c_int, c_uint, c_ulong, c_void, CStr};
use core::mem::size_of;
use core::ptr::null_mut;

use crate::layout::{device, resource, GFP_KERNEL, IORESOURCE_MEM, IORESOURCE_MEM_NONPOSTED};
use crate::layout::{iomem_resource, IORESOURCE_TYPE_BITS};
use crate::warn::warn_on;

type Gfp = c_uint;
type IoMem = *mut c_void;
type Release = unsafe extern "C" fn(dev: *mut device, res: *mut c_void);
type Match = unsafe extern "C" fn(dev: *mut device, res: *mut c_void, data: *mut c_void) -> c_int;

const ENOMEM: c_int = 12;
const EBUSY: c_int = 16;
const EINVAL: c_int = 22;

/// `enum devm_ioremap_type`.
#[repr(u32)]
#[derive(Clone, Copy, PartialEq)]
enum Map {
    Plain,
    Uc,
    Wc,
    Np,
}

// The lockdep structures inside these types are empty without lockdep.
#[allow(improper_ctypes)]
extern "C" {
    fn __devres_alloc_node(
        release: Release,
        size: usize,
        gfp: Gfp,
        node: c_int,
        name: *const c_char,
    ) -> *mut c_void;
    fn devres_free(res: *mut c_void);
    fn devres_add(dev: *mut device, res: *mut c_void);
    fn devres_release(
        dev: *mut device,
        release: Release,
        matches: Match,
        data: *mut c_void,
    ) -> c_int;

    fn dev_err_probe(dev: *const device, err: c_int, fmt: *const c_char, ...) -> c_int;
    fn devm_kasprintf(dev: *mut device, gfp: Gfp, fmt: *const c_char, ...) -> *mut c_char;
    fn devm_kstrdup(dev: *mut device, s: *const c_char, gfp: Gfp) -> *mut c_char;
    fn __devm_request_region(
        dev: *mut device,
        parent: *mut resource,
        start: u64,
        n: u64,
        name: *const c_char,
    ) -> *mut resource;
    fn __devm_release_region(dev: *mut device, parent: *mut resource, start: u64, n: u64);

    // What the architecture may define as a macro, and the device tree, in
    // devres_helpers.c.
    fn lupos_devm_map(offset: u64, size: u64, map: c_uint) -> IoMem;
    fn lupos_devm_unmap(addr: IoMem);
    fn lupos_devm_node(dev: *mut device) -> c_int;
    fn lupos_devm_name(dev: *mut device) -> *const c_char;
    fn lupos_devm_bug_on(condition: bool);
    fn lupos_devm_of_address(node: *mut c_void, index: c_int, res: *mut resource) -> c_int;
    #[cfg(CONFIG_HAS_IOPORT_MAP)]
    fn lupos_devm_ioport_map(port: c_ulong, nr: c_uint) -> IoMem;
    #[cfg(CONFIG_HAS_IOPORT_MAP)]
    fn lupos_devm_ioport_unmap(addr: IoMem);
    fn lupos_devm_wc_add(base: c_ulong, size: c_ulong) -> c_int;
    fn lupos_devm_wc_del(handle: c_int);
    fn lupos_devm_reserve_wc(start: u64, size: u64) -> c_int;
    fn lupos_devm_free_wc(start: u64, size: u64);
}

/// `IOMEM_ERR_PTR()`.
fn err_ptr(error: c_int) -> IoMem {
    error as isize as IoMem
}

/// `resource_size()`.
fn resource_size(res: &resource) -> u64 {
    (res.end as u64)
        .wrapping_sub(res.start as u64)
        .wrapping_add(1)
}

/// A device resource that is not added yet: `devres_alloc_node()`.
struct New<T> {
    data: *mut T,
    dev: *mut device,
}

impl<T> New<T> {
    /// # Safety
    /// `dev` is valid, and `release` works with a `T`.
    unsafe fn new(dev: *mut device, release: Release, name: &CStr) -> Option<Self> {
        // SAFETY: Guaranteed by the caller.
        let data = unsafe {
            let node = lupos_devm_node(dev);
            __devres_alloc_node(release, size_of::<T>(), GFP_KERNEL, node, name.as_ptr())
        }
        .cast::<T>();
        if data.is_null() {
            return None;
        }
        Some(Self { data, dev })
    }

    /// `devres_add()`: from now on the resource belongs to the device.
    fn add(self, value: T) {
        let this = core::mem::ManuallyDrop::new(self);
        // SAFETY: The resource is new, so nothing else uses it, and the device is valid.
        unsafe {
            this.data.write(value);
            devres_add(this.dev, this.data.cast());
        }
    }
}

impl<T> Drop for New<T> {
    fn drop(&mut self) {
        // SAFETY: The resource was never added to a device.
        unsafe { devres_free(self.data.cast()) };
    }
}

/// Unmaps the memory of a device resource.
///
/// # Safety
/// `res` is the data of such a resource.
#[no_mangle]
pub unsafe extern "C" fn devm_ioremap_release(_dev: *mut device, res: *mut c_void) {
    // SAFETY: Guaranteed by the caller.
    unsafe { lupos_devm_unmap(*res.cast::<IoMem>()) };
}

/// `devm_ioremap_match()` and `devm_ioport_map_match()`.
unsafe extern "C" fn matches(_dev: *mut device, res: *mut c_void, data: *mut c_void) -> c_int {
    // SAFETY: The resource is an address.
    c_int::from(unsafe { *res.cast::<IoMem>() } == data)
}

/// `__devm_ioremap()`.
///
/// # Safety
/// `dev` is valid.
unsafe fn ioremap(dev: *mut device, offset: u64, size: u64, map: Map) -> IoMem {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let Some(new) = New::new(dev, devm_ioremap_release, c"devm_ioremap_release") else {
            return null_mut();
        };

        let addr = lupos_devm_map(offset, size, map as c_uint);
        if !addr.is_null() {
            new.add(addr);
        }
        addr
    }
}

/// Managed ioremap().
///
/// Map is automatically unmapped on driver detach.
///
/// # Safety
/// `dev` is valid.
#[no_mangle]
pub unsafe extern "C" fn devm_ioremap(dev: *mut device, offset: u64, size: u64) -> IoMem {
    // SAFETY: Guaranteed by the caller.
    unsafe { ioremap(dev, offset, size, Map::Plain) }
}

/// Managed ioremap_uc().
///
/// Map is automatically unmapped on driver detach.
///
/// # Safety
/// `dev` is valid.
#[no_mangle]
pub unsafe extern "C" fn devm_ioremap_uc(dev: *mut device, offset: u64, size: u64) -> IoMem {
    // SAFETY: Guaranteed by the caller.
    unsafe { ioremap(dev, offset, size, Map::Uc) }
}

/// Managed ioremap_wc().
///
/// Map is automatically unmapped on driver detach.
///
/// # Safety
/// `dev` is valid.
#[no_mangle]
pub unsafe extern "C" fn devm_ioremap_wc(dev: *mut device, offset: u64, size: u64) -> IoMem {
    // SAFETY: Guaranteed by the caller.
    unsafe { ioremap(dev, offset, size, Map::Wc) }
}

/// Managed iounmap().
///
/// `addr` must have been mapped using devm_ioremap*().
///
/// # Safety
/// `dev` is valid.
#[no_mangle]
pub unsafe extern "C" fn devm_iounmap(dev: *mut device, addr: IoMem) {
    // SAFETY: Guaranteed by the caller.
    warn_on!(unsafe { devres_release(dev, devm_ioremap_release, matches, addr) } != 0);
}

/// `__devm_ioremap_resource()`.
///
/// # Safety
/// `dev` is null or valid, and `res` is null or valid.
unsafe fn ioremap_resource(dev: *mut device, res: *const resource, map: Map) -> IoMem {
    let mut map = map;

    // SAFETY: Guaranteed by the caller. The arguments match the formats.
    unsafe {
        lupos_devm_bug_on(dev.is_null());

        // resource_type()
        if res.is_null()
            || (*res).flags as u64 & u64::from(IORESOURCE_TYPE_BITS) != u64::from(IORESOURCE_MEM)
        {
            let fmt = c"invalid resource %pR\n".as_ptr();
            return err_ptr(dev_err_probe(dev, -EINVAL, fmt, res));
        }

        if map == Map::Plain && (*res).flags as u64 & u64::from(IORESOURCE_MEM_NONPOSTED) != 0 {
            map = Map::Np;
        }

        let start = (*res).start as u64;
        let size = resource_size(&*res);

        let name = lupos_devm_name(dev);
        let pretty_name = if !(*res).name.is_null() {
            devm_kasprintf(dev, GFP_KERNEL, c"%s %s".as_ptr(), name, (*res).name)
        } else {
            devm_kstrdup(dev, name, GFP_KERNEL)
        };
        if pretty_name.is_null() {
            let fmt = c"can't generate pretty name for resource %pR\n".as_ptr();
            return err_ptr(dev_err_probe(dev, -ENOMEM, fmt, res));
        }

        let iomem = &raw mut iomem_resource;
        if __devm_request_region(dev, iomem, start, size, pretty_name).is_null() {
            let fmt = c"can't request region for resource %pR\n".as_ptr();
            return err_ptr(dev_err_probe(dev, -EBUSY, fmt, res));
        }

        let dest_ptr = ioremap(dev, start, size, map);
        if dest_ptr.is_null() {
            __devm_release_region(dev, iomem, start, size);
            let fmt = c"ioremap failed for resource %pR\n".as_ptr();
            return err_ptr(dev_err_probe(dev, -ENOMEM, fmt, res));
        }
        dest_ptr
    }
}

/// Check, request region, and ioremap resource.
///
/// Checks that a resource is a valid memory region, requests the memory
/// region and ioremaps it. All operations are managed and will be undone
/// on driver detach.
///
/// Usage example:
///
///	res = platform_get_resource(pdev, IORESOURCE_MEM, 0);
///	base = devm_ioremap_resource(&pdev->dev, res);
///	if (IS_ERR(base))
///		return PTR_ERR(base);
///
/// Return: a pointer to the remapped memory or an ERR_PTR() encoded error code
/// on failure.
///
/// # Safety
/// `dev` is valid, and `res` is null or valid.
#[no_mangle]
pub unsafe extern "C" fn devm_ioremap_resource(dev: *mut device, res: *const resource) -> IoMem {
    // SAFETY: Guaranteed by the caller.
    unsafe { ioremap_resource(dev, res, Map::Plain) }
}

/// Write-combined variant of devm_ioremap_resource().
///
/// Return: a pointer to the remapped memory or an ERR_PTR() encoded error code
/// on failure.
///
/// # Safety
/// `dev` is valid, and `res` is null or valid.
#[no_mangle]
pub unsafe extern "C" fn devm_ioremap_resource_wc(dev: *mut device, res: *const resource) -> IoMem {
    // SAFETY: Guaranteed by the caller.
    unsafe { ioremap_resource(dev, res, Map::Wc) }
}

/// Requests a resource and maps the memory mapped IO for a given device_node managed by a
/// given device.
///
/// Checks that a resource is a valid memory region, requests the memory
/// region and ioremaps it. All operations are managed and will be undone
/// on driver detach of the device.
///
/// This is to be used when a device requests/maps resources described
/// by other device tree nodes (children or otherwise). `size` receives the size of the
/// resource, if it is not null.
///
/// Return: a pointer to the requested and mapped memory or an ERR_PTR() encoded
/// error code on failure.
///
/// Please Note: This is not a one-to-one replacement for of_iomap() because the
/// of_iomap() function does not track whether the region is already mapped. If
/// two drivers try to map the same memory, the of_iomap() function will succeed
/// but the devm_of_iomap() function will return -EBUSY.
///
/// # Safety
/// `dev` and `node` are valid, and `size` is null or valid.
#[no_mangle]
pub unsafe extern "C" fn devm_of_iomap(
    dev: *mut device,
    node: *mut c_void,
    index: c_int,
    size: *mut u64,
) -> IoMem {
    // SAFETY: Guaranteed by the caller. All zeroes is a valid resource.
    unsafe {
        let mut res: resource = core::mem::zeroed();

        if lupos_devm_of_address(node, index, &mut res) != 0 {
            return err_ptr(-EINVAL);
        }
        if !size.is_null() {
            *size = resource_size(&res);
        }
        devm_ioremap_resource(dev, &res)
    }
}

// Generic iomap devres
#[cfg(CONFIG_HAS_IOPORT_MAP)]
mod ioport {
    use super::*;

    unsafe extern "C" fn devm_ioport_map_release(_dev: *mut device, res: *mut c_void) {
        // SAFETY: The resource is an address from the function below.
        unsafe { lupos_devm_ioport_unmap(*res.cast::<IoMem>()) };
    }

    /// Managed ioport_map().
    ///
    /// Map is automatically unmapped on driver detach.
    ///
    /// Return: a pointer to the remapped memory or NULL on failure.
    ///
    /// # Safety
    /// `dev` is valid.
    #[no_mangle]
    pub unsafe extern "C" fn devm_ioport_map(dev: *mut device, port: c_ulong, nr: c_uint) -> IoMem {
        // SAFETY: Guaranteed by the caller.
        unsafe {
            let name = c"devm_ioport_map_release";
            let Some(new) = New::new(dev, devm_ioport_map_release, name) else {
                return null_mut();
            };

            let addr = lupos_devm_ioport_map(port, nr);
            if !addr.is_null() {
                new.add(addr);
            }
            addr
        }
    }

    /// Managed ioport_unmap().
    ///
    /// `addr` must have been mapped using devm_ioport_map().
    ///
    /// # Safety
    /// `dev` is valid.
    #[no_mangle]
    pub unsafe extern "C" fn devm_ioport_unmap(dev: *mut device, addr: IoMem) {
        // SAFETY: Guaranteed by the caller.
        warn_on!(unsafe { devres_release(dev, devm_ioport_map_release, matches, addr) } != 0);
    }
}

#[cfg(CONFIG_HAS_IOPORT_MAP)]
pub use ioport::*;

unsafe extern "C" fn devm_arch_phys_ac_add_release(_dev: *mut device, res: *mut c_void) {
    // SAFETY: The resource is a handle from the function below.
    unsafe { lupos_devm_wc_del(*res.cast::<c_int>()) };
}

/// Managed arch_phys_wc_add().
///
/// Adds a WC MTRR using arch_phys_wc_add() and sets up a release callback.
/// See arch_phys_wc_add() for more information.
///
/// # Safety
/// `dev` is valid.
#[no_mangle]
pub unsafe extern "C" fn devm_arch_phys_wc_add(
    dev: *mut device,
    base: c_ulong,
    size: c_ulong,
) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let name = c"devm_arch_phys_ac_add_release";
        let Some(new) = New::new(dev, devm_arch_phys_ac_add_release, name) else {
            return -ENOMEM;
        };

        let ret = lupos_devm_wc_add(base, size);
        if ret >= 0 {
            new.add(ret);
        }
        ret
    }
}

/// `struct arch_io_reserve_memtype_wc_devres`.
struct Memtype {
    start: u64,
    size: u64,
}

unsafe extern "C" fn devm_arch_io_free_memtype_wc_release(_dev: *mut device, res: *mut c_void) {
    // SAFETY: The resource is from the function below.
    unsafe {
        let this = &*res.cast::<Memtype>();
        lupos_devm_free_wc(this.start, this.size);
    }
}

/// Managed arch_io_reserve_memtype_wc().
///
/// Reserves a memory type using arch_io_reserve_memtype_wc() and sets up
/// a release callback.
///
/// # Safety
/// `dev` is valid.
#[no_mangle]
pub unsafe extern "C" fn devm_arch_io_reserve_memtype_wc(
    dev: *mut device,
    start: u64,
    size: u64,
) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let name = c"devm_arch_io_free_memtype_wc_release";
        let Some(new) = New::new(dev, devm_arch_io_free_memtype_wc_release, name) else {
            return -ENOMEM;
        };

        let ret = lupos_devm_reserve_wc(start, size);
        if ret >= 0 {
            new.add(Memtype { start, size });
        }
        ret
    }
}
