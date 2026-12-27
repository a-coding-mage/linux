// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the NTP state machine.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "ntp.rs"]
mod implementation;

/// The structures of the C headers.
mod layout {
    #[cfg(any(CONFIG_GENERIC_CMOS_UPDATE, CONFIG_RTC_SYSTOHC))]
    pub(crate) use kernel::bindings::timezone;
    pub(crate) use kernel::bindings::{__kernel_timex, timespec64, CONFIG_HZ};

    /// Only passed on to C.
    #[allow(non_camel_case_types)]
    #[repr(C)]
    pub struct audit_ntp_data {
        _opaque: [u8; 0],
    }
}

pub use implementation::*;
