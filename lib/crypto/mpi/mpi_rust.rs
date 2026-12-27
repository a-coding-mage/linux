// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the multiprecision library.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation units.

#[path = "mpi-add.rs"]
mod add;
#[path = "generic_mpih-add1.rs"]
mod add_n;
#[path = "generic_mpih-mul2.rs"]
mod addmul_1;
#[path = "mpi-bit.rs"]
mod bit;
#[path = "mpih-cmp.rs"]
mod cmp;
#[path = "mpi-cmp.rs"]
mod compare;
#[path = "mpi-div.rs"]
mod div;
#[path = "../../../rust/ffi_export.rs"]
mod ffi_export;
#[path = "mpi-inline_header.rs"]
mod inline;
#[path = "mpi-internal_header.rs"]
mod internal;
#[path = "mpih-div.rs"]
mod limb_div;
#[path = "mpih-mul.rs"]
mod limb_mul;
#[path = "longlong_header.rs"]
mod longlong;
#[path = "generic_mpih-lshift.rs"]
mod lshift;
#[path = "mpi-mod.rs"]
mod modulo;
#[path = "mpi-mul.rs"]
mod mul;
#[path = "generic_mpih-mul1.rs"]
mod mul_1;
#[path = "mpi-pow.rs"]
mod pow;
#[path = "generic_mpih-rshift.rs"]
mod rshift;
#[path = "generic_mpih-sub1.rs"]
mod sub_n;
#[path = "mpi-sub-ui.rs"]
mod sub_ui;
#[path = "generic_mpih-mul3.rs"]
mod submul_1;
#[path = "mpiutil.rs"]
mod util;

pub use add::*;
pub use add_n::*;
pub use addmul_1::*;
pub use bit::*;
pub use cmp::*;
pub use compare::*;
pub use div::*;
pub use limb_div::*;
pub use limb_mul::*;
pub use lshift::*;
pub use modulo::*;
pub use mul::*;
pub use mul_1::*;
pub use pow::*;
pub use rshift::*;
pub use sub_n::*;
pub use sub_ui::*;
pub use submul_1::*;
pub use util::*;

ffi_export::export_symbol!(mpi_add, mpi_add, "GPL", "");
ffi_export::export_symbol!(mpi_addm, mpi_addm, "GPL", "");
ffi_export::export_symbol!(mpi_alloc, mpi_alloc, "GPL", "");
ffi_export::export_symbol!(mpi_cmp, mpi_cmp, "GPL", "");
ffi_export::export_symbol!(mpi_cmp_ui, mpi_cmp_ui, "GPL", "");
ffi_export::export_symbol!(mpi_free, mpi_free, "GPL", "");
ffi_export::export_symbol!(mpi_get_nbits, mpi_get_nbits, "GPL", "");
ffi_export::export_symbol!(mpi_mul, mpi_mul, "GPL", "");
ffi_export::export_symbol!(mpi_mulm, mpi_mulm, "GPL", "");
ffi_export::export_symbol!(mpi_powm, mpi_powm, "GPL", "");
ffi_export::export_symbol!(mpi_rshift, mpi_rshift, "GPL", "");
ffi_export::export_symbol!(mpi_set_bit, mpi_set_bit, "GPL", "");
ffi_export::export_symbol!(mpi_sub, mpi_sub, "GPL", "");
ffi_export::export_symbol!(mpi_sub_ui, mpi_sub_ui, "GPL", "");
ffi_export::export_symbol!(mpi_subm, mpi_subm, "GPL", "");
ffi_export::export_symbol!(mpi_test_bit, mpi_test_bit, "GPL", "");
