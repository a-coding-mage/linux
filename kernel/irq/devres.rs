// SPDX-License-Identifier: GPL-2.0
use core::ffi::{c_int, c_void};
use core::mem::size_of;

use crate::layout::{device, irq_affinity_desc, module};
#[cfg(CONFIG_GENERIC_IRQ_CHIP)]
use crate::layout::{irq_chip_generic, irq_chip_type, irq_flow_handler_t};
#[cfg(CONFIG_IRQ_DOMAIN)]
use crate::layout::{irq_domain, irq_domain_info};

const ENOMEM: c_int = 12;
const NUMA_NO_NODE: c_int = -1;

type IrqHandler = Option<unsafe extern "C" fn(c_int, *mut c_void) -> c_int>;
type Release = unsafe extern "C" fn(*mut device, *mut c_void);
type Match = unsafe extern "C" fn(*mut device, *mut c_void, *mut c_void) -> c_int;

#[allow(improper_ctypes)]
extern "C" {
    static lupos_devres_gfp_kernel: u32;

    fn __devres_alloc_node(
        release: Option<Release>,
        size: usize,
        gfp: u32,
        nid: c_int,
        name: *const u8,
    ) -> *mut c_void;
    fn devres_free(res: *mut c_void);
    fn devres_add(dev: *mut device, res: *mut c_void);
    fn devres_release(
        dev: *mut device,
        release: Option<Release>,
        matches: Option<Match>,
        data: *mut c_void,
    ) -> c_int;

    fn free_irq(irq: u32, dev_id: *mut c_void) -> *const c_void;
    fn request_threaded_irq(
        irq: u32,
        handler: IrqHandler,
        thread_fn: IrqHandler,
        flags: usize,
        name: *const u8,
        dev_id: *mut c_void,
    ) -> c_int;
    fn request_any_context_irq(
        irq: u32,
        handler: IrqHandler,
        flags: usize,
        name: *const u8,
        dev_id: *mut c_void,
    ) -> c_int;
    fn irq_free_descs(from: u32, cnt: u32);
    fn __irq_alloc_descs(
        irq: c_int,
        from: u32,
        cnt: u32,
        node: c_int,
        owner: *mut module,
        affinity: *const irq_affinity_desc,
    ) -> c_int;

    // In devres_helpers.c.
    fn lupos_devres_dev_name(dev: *const device) -> *const u8;
    fn lupos_devres_request_failed(
        dev: *mut device,
        rc: c_int,
        irq: u32,
        handler: IrqHandler,
        thread_fn: IrqHandler,
        name: *const u8,
    ) -> c_int;
}

/// `devres_alloc()`. Returns NULL without memory.
///
/// # Safety
/// `release` gets the memory as `T`, which must be valid when it is added to a device.
unsafe fn alloc<T>(release: Release, name: &'static core::ffi::CStr) -> *mut T {
    // SAFETY: The name is static; the rest is guaranteed by the caller.
    unsafe {
        __devres_alloc_node(
            Some(release),
            size_of::<T>(),
            lupos_devres_gfp_kernel,
            NUMA_NO_NODE,
            name.as_ptr().cast(),
        )
        .cast()
    }
}

/// Device resource management aware IRQ request/free implementation.
#[repr(C)]
struct IrqDevres {
    irq: u32,
    dev_id: *mut c_void,
}

unsafe extern "C" fn devm_irq_release(_dev: *mut device, res: *mut c_void) {
    // SAFETY: Only used for memory that has an `IrqDevres` of a requested interrupt.
    unsafe {
        let this: *mut IrqDevres = res.cast();
        free_irq((*this).irq, (*this).dev_id);
    }
}

unsafe extern "C" fn devm_irq_match(
    _dev: *mut device,
    res: *mut c_void,
    data: *mut c_void,
) -> c_int {
    // SAFETY: `res` is as in `devm_irq_release()`; `data` comes from `devm_free_irq()`.
    unsafe {
        let (this, wanted): (*mut IrqDevres, *mut IrqDevres) = (res.cast(), data.cast());
        c_int::from((*this).irq == (*wanted).irq && (*this).dev_id == (*wanted).dev_id)
    }
}

/// Request an interrupt with `request`, which gets the name, and free it with the device.
/// With `context`, a positive result is not a failure.
///
/// # Safety
/// `dev` is valid. `request` requests `irq` for `dev_id`.
unsafe fn request(
    dev: *mut device,
    irq: u32,
    mut name: *const u8,
    dev_id: *mut c_void,
    context: bool,
    request: impl FnOnce(*const u8) -> c_int,
) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let dr: *mut IrqDevres = alloc(devm_irq_release, c"devm_irq_release");
        if dr.is_null() {
            return -ENOMEM;
        }

        if name.is_null() {
            name = lupos_devres_dev_name(dev);
        }

        let rc = request(name);
        if rc < 0 || rc > 0 && !context {
            devres_free(dr.cast());
            return rc;
        }

        dr.write(IrqDevres { irq, dev_id });
        devres_add(dev, dr.cast());
        rc
    }
}

/// Allocate an interrupt line for a managed device with error logging.
///
/// `dev` is the device to request the interrupt for, and `irq` the interrupt line to
/// allocate. `handler` is called when the interrupt occurs. `thread_fn` is called in a
/// threaded interrupt context; NULL for devices which handle everything in `handler`.
/// `irqflags` are the interrupt type flags, `devname` is an ascii name for the claiming
/// device, dev_name(dev) if NULL, and `dev_id` is a cookie passed back to the handler
/// function.
///
/// Except for the extra `dev` argument, this function takes the same
/// arguments and performs the same function as request_threaded_irq().
/// Interrupts requested with this function will be automatically freed on
/// driver detach.
///
/// If an interrupt allocated with this function needs to be freed
/// separately, devm_free_irq() must be used.
///
/// When the request fails, an error message is printed with contextual
/// information (device name, interrupt number, handler functions and
/// error code). Don't add extra error messages at the call sites.
///
/// Return: 0 on success or a negative error number.
///
/// # Safety
/// As for `request_threaded_irq()`, and `dev` is valid.
#[no_mangle]
pub unsafe extern "C" fn devm_request_threaded_irq(
    dev: *mut device,
    irq: u32,
    handler: IrqHandler,
    thread_fn: IrqHandler,
    irqflags: usize,
    devname: *const u8,
    dev_id: *mut c_void,
) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let rc = request(dev, irq, devname, dev_id, false, |name| {
            request_threaded_irq(irq, handler, thread_fn, irqflags, name, dev_id)
        });
        if rc >= 0 {
            return rc;
        }
        lupos_devres_request_failed(dev, rc, irq, handler, thread_fn, devname)
    }
}

/// Allocate an interrupt line for a managed device with error logging.
///
/// The arguments are those of `devm_request_threaded_irq()`, without the thread.
///
/// Except for the extra `dev` argument, this function takes the same
/// arguments and performs the same function as request_any_context_irq().
/// Interrupts requested with this function will be automatically freed on
/// driver detach.
///
/// If an interrupt allocated with this function needs to be freed
/// separately, devm_free_irq() must be used.
///
/// When the request fails, an error message is printed with contextual
/// information (device name, interrupt number, handler functions and
/// error code). Don't add extra error messages at the call sites.
///
/// Return: IRQC_IS_HARDIRQ or IRQC_IS_NESTED on success, or a negative error
/// number.
///
/// # Safety
/// As for `request_any_context_irq()`, and `dev` is valid.
#[no_mangle]
pub unsafe extern "C" fn devm_request_any_context_irq(
    dev: *mut device,
    irq: u32,
    handler: IrqHandler,
    irqflags: usize,
    devname: *const u8,
    dev_id: *mut c_void,
) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let rc = request(dev, irq, devname, dev_id, true, |name| {
            request_any_context_irq(irq, handler, irqflags, name, dev_id)
        });
        if rc >= 0 {
            return rc;
        }
        lupos_devres_request_failed(dev, rc, irq, handler, None, devname)
    }
}

/// Free an interrupt.
///
/// Except for the extra `dev` argument, this function takes the
/// same arguments and performs the same function as free_irq().
/// This function instead of free_irq() should be used to manually
/// free IRQs allocated with devm_request_irq().
///
/// # Safety
/// `dev` is valid. The caller can sleep.
#[no_mangle]
pub unsafe extern "C" fn devm_free_irq(dev: *mut device, irq: u32, dev_id: *mut c_void) {
    let mut wanted = IrqDevres { irq, dev_id };

    // SAFETY: Guaranteed by the caller; `wanted` is only used in the call.
    let rc = unsafe {
        devres_release(
            dev,
            Some(devm_irq_release),
            Some(devm_irq_match),
            (&raw mut wanted).cast(),
        )
    };
    crate::warn::warn_on!(rc != 0);
}

struct IrqDescDevres {
    from: u32,
    cnt: u32,
}

unsafe extern "C" fn devm_irq_desc_release(_dev: *mut device, res: *mut c_void) {
    // SAFETY: Only used for memory that has an `IrqDescDevres` of allocated descriptors.
    unsafe {
        let this: *mut IrqDescDevres = res.cast();
        irq_free_descs((*this).from, (*this).cnt);
    }
}

/// Allocate and initialize a range of irq descriptors for a managed device.
///
/// `dev` is the device to allocate the descriptors for. A specific irq number is
/// allocated if `irq` >= 0; else the search starts from the number `from`. `cnt` is the
/// number of consecutive irqs to allocate, `node` the preferred node on which the irq
/// descriptor should be allocated, and `owner` the owning module (can be NULL).
/// `affinity` is an optional pointer to an irq_affinity_desc array of size `cnt`
/// which hints where the irq descriptors should be allocated
/// and which default affinities to use.
///
/// Returns the first irq number or error code.
///
/// Note: Use the provided wrappers (devm_irq_alloc_desc*) for simplicity.
///
/// # Safety
/// The pointers are valid or, where it is allowed, NULL. The caller can sleep.
#[no_mangle]
pub unsafe extern "C" fn __devm_irq_alloc_descs(
    dev: *mut device,
    irq: c_int,
    from: u32,
    cnt: u32,
    node: c_int,
    owner: *mut module,
    affinity: *const irq_affinity_desc,
) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let dr: *mut IrqDescDevres = alloc(devm_irq_desc_release, c"devm_irq_desc_release");
        if dr.is_null() {
            return -ENOMEM;
        }

        let base = __irq_alloc_descs(irq, from, cnt, node, owner, affinity);
        if base < 0 {
            devres_free(dr.cast());
            return base;
        }

        dr.write(IrqDescDevres {
            from: base as u32,
            cnt,
        });
        devres_add(dev, dr.cast());
        base
    }
}

#[cfg(CONFIG_GENERIC_IRQ_CHIP)]
#[allow(improper_ctypes)]
extern "C" {
    fn lupos_devres_zalloc(dev: *mut device, size: usize) -> *mut c_void;
    fn irq_init_generic_chip(
        gc: *mut irq_chip_generic,
        name: *const u8,
        num_ct: c_int,
        irq_base: u32,
        reg_base: *mut c_void,
        handler: irq_flow_handler_t,
    );
    fn irq_setup_generic_chip(gc: *mut irq_chip_generic, msk: u32, flags: u32, clr: u32, set: u32);
    fn irq_remove_generic_chip(gc: *mut irq_chip_generic, msk: u32, clr: u32, set: u32);
}

/// Allocate and initialize a generic chip for a managed device.
///
/// `dev` is the device to allocate the generic chip for, `name` the name of the irq chip,
/// `num_ct` the number of irq_chip_type instances associated with this, `irq_base` the
/// interrupt base nr for this chip, `reg_base` the register base address (virtual), and
/// `handler` the default flow handler associated with this chip.
///
/// Returns an initialized irq_chip_generic structure. The chip defaults
/// to the primary (index 0) irq_chip_type and `handler`
///
/// # Safety
/// The pointers are valid, and `name` as long as the chip. The caller can sleep.
#[cfg(CONFIG_GENERIC_IRQ_CHIP)]
#[no_mangle]
pub unsafe extern "C" fn devm_irq_alloc_generic_chip(
    dev: *mut device,
    name: *const u8,
    num_ct: c_int,
    irq_base: u32,
    reg_base: *mut c_void,
    handler: irq_flow_handler_t,
) -> *mut irq_chip_generic {
    // struct_size(): a size that does not fit cannot be allocated.
    let size = (num_ct as usize)
        .saturating_mul(size_of::<irq_chip_type>())
        .saturating_add(size_of::<irq_chip_generic>());

    // SAFETY: Guaranteed by the caller.
    unsafe {
        let gc: *mut irq_chip_generic = lupos_devres_zalloc(dev, size).cast();
        if !gc.is_null() {
            irq_init_generic_chip(gc, name, num_ct, irq_base, reg_base, handler);
        }
        gc
    }
}

#[cfg(CONFIG_GENERIC_IRQ_CHIP)]
struct IrqGenericChipDevres {
    gc: *mut irq_chip_generic,
    msk: u32,
    clr: u32,
    set: u32,
}

#[cfg(CONFIG_GENERIC_IRQ_CHIP)]
unsafe extern "C" fn devm_irq_remove_generic_chip(_dev: *mut device, res: *mut c_void) {
    // SAFETY: Only used for memory that has an `IrqGenericChipDevres` of a chip in use.
    unsafe {
        let this: *mut IrqGenericChipDevres = res.cast();
        irq_remove_generic_chip((*this).gc, (*this).msk, (*this).clr, (*this).set);
    }
}

/// Setup a range of interrupts with a generic chip for a managed device.
///
/// `dev` is the device to setup the generic chip for, `gc` the generic irq chip holding
/// all data, `msk` a bitmask holding the irqs to initialize relative to gc->irq_base,
/// `flags` the flags for initialization, `clr` the IRQ_* bits to clear, and `set` the
/// IRQ_* bits to set.
///
/// Set up max. 32 interrupts starting from gc->irq_base. Note, this
/// initializes all interrupts to the primary irq_chip_type and its
/// associated handler.
///
/// # Safety
/// The pointers are valid. The caller can sleep.
#[cfg(CONFIG_GENERIC_IRQ_CHIP)]
#[no_mangle]
pub unsafe extern "C" fn devm_irq_setup_generic_chip(
    dev: *mut device,
    gc: *mut irq_chip_generic,
    msk: u32,
    flags: u32,
    clr: u32,
    set: u32,
) -> c_int {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        let dr: *mut IrqGenericChipDevres = alloc(
            devm_irq_remove_generic_chip,
            c"devm_irq_remove_generic_chip",
        );
        if dr.is_null() {
            return -ENOMEM;
        }

        irq_setup_generic_chip(gc, msk, flags, clr, set);

        dr.write(IrqGenericChipDevres { gc, msk, clr, set });
        devres_add(dev, dr.cast());
    }
    0
}

#[cfg(CONFIG_IRQ_DOMAIN)]
#[allow(improper_ctypes)]
extern "C" {
    fn irq_domain_instantiate(info: *const irq_domain_info) -> *mut irq_domain;
    fn irq_domain_remove(domain: *mut irq_domain);
}

#[cfg(CONFIG_IRQ_DOMAIN)]
unsafe extern "C" fn devm_irq_domain_remove(_dev: *mut device, res: *mut c_void) {
    // SAFETY: Only used for memory that has a pointer to a domain.
    unsafe { irq_domain_remove(*res.cast::<*mut irq_domain>()) }
}

/// Instantiate a new irq domain data for a managed device.
///
/// `dev` is the device to instantiate the domain for, and `info` has the information for
/// this domain.
///
/// Return: A pointer to the instantiated irq domain or an ERR_PTR value.
///
/// # Safety
/// The pointers are valid. The caller can sleep.
#[cfg(CONFIG_IRQ_DOMAIN)]
#[no_mangle]
pub unsafe extern "C" fn devm_irq_domain_instantiate(
    dev: *mut device,
    info: *const irq_domain_info,
) -> *mut irq_domain {
    const MAX_ERRNO: usize = 4095;

    // SAFETY: Guaranteed by the caller.
    unsafe {
        let dr: *mut *mut irq_domain = alloc(devm_irq_domain_remove, c"devm_irq_domain_remove");
        if dr.is_null() {
            return core::ptr::null_mut::<irq_domain>().wrapping_byte_sub(ENOMEM as usize);
        }

        let domain = irq_domain_instantiate(info);
        if (domain as usize) < MAX_ERRNO.wrapping_neg() {
            *dr = domain;
            devres_add(dev, dr.cast());
        } else {
            devres_free(dr.cast());
        }
        domain
    }
}
