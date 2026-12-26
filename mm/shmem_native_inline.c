// SPDX-License-Identifier: GPL-2.0-only
/* Compiler-generated wrappers of explicitly allowlisted native header inline
 * functions. This is executable native runtime, not metadata. No shmem.c owner
 * body is included. The combined build must generate this prerequisite first. */
#include "shmem_native_bindings.h"

/* The generated definitions have no C callers, so bindgen emits no prototypes. */
__diag_push();
__diag_ignore_all("-Wmissing-declarations",
		  "Wrappers are declared only in the generated Rust bindings");
__diag_ignore_all("-Wmissing-prototypes",
		  "Wrappers are declared only in the generated Rust bindings");
#include <rust/bindings/shmem_native_static.c>
__diag_pop();
