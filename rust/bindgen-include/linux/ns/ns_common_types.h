/* SPDX-License-Identifier: GPL-2.0 */
/*
 * Seen by bindgen only: rust/Makefile puts this directory first in its include
 * path. The C header and C code are not affected.
 *
 * bindgen 0.71 drops tagged anonymous members, here the "struct ns_tree;" of
 * struct ns_common, and pads the hole without giving access to its fields. Put
 * the member in a union with a named view of the same storage. The C code in
 * the headers keeps using the promoted fields.
 */
#ifndef _RUST_BINDGEN_NS_COMMON_TYPES_H
#define _RUST_BINDGEN_NS_COMMON_TYPES_H

/* Complete the tag first, so that its definition is not rewritten. */
#include <linux/ns/nstree_types.h>
#define ns_tree { union { struct ns_tree; struct ns_tree rust_ns_tree; }; }
#include_next <linux/ns/ns_common_types.h>
#undef ns_tree

#endif
