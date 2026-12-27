// SPDX-License-Identifier: GPL-2.0
//! `WARN_ON()` and `WARN_ON_ONCE()` for Rust owners.

/// `WARN_ON_ONCE()`: the value is the condition.
macro_rules! warn_on_once {
    ($condition:expr) => {{
        static WARNED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
        let condition: bool = $condition;

        if condition && !WARNED.swap(true, core::sync::atomic::Ordering::Relaxed) {
            #[cfg(CONFIG_BUG)]
            kernel::warn_on!(true);
        }
        condition
    }};
}

pub(crate) use warn_on_once;

/// `WARN_ON()`: the value is the condition.
#[allow(unused_macros)]
macro_rules! warn_on {
    ($condition:expr) => {{
        let condition: bool = $condition;

        if condition {
            #[cfg(CONFIG_BUG)]
            kernel::warn_on!(true);
        }
        condition
    }};
}

#[allow(unused_imports)]
pub(crate) use warn_on;
