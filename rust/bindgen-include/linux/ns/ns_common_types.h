/* SPDX-License-Identifier: GPL-2.0 */
/*
 * Seen by bindgen only: rust/Makefile puts this directory first in its include
 * path. The C header and C code are not affected.
 *
 * bindgen 0.71 drops tagged anonymous members, here the "struct ns_tree;" arm
 * of the union that ends struct ns_common. The union then has the size of its
 * other arm, so ns_common and every namespace that embeds it are too small in
 * Rust, and the members that follow "ns" in struct net, user_namespace and
 * others have wrong offsets. Give the same arm a second, named view.
 */
#ifndef _RUST_BINDGEN_NS_COMMON_TYPES_H
#define _RUST_BINDGEN_NS_COMMON_TYPES_H

/* Complete the tag first, so that its definition is not rewritten. */
#include <linux/ns/nstree_types.h>
#define ns_tree ns_tree; struct ns_tree rust_ns_tree
#include_next <linux/ns/ns_common_types.h>
#undef ns_tree

#endif
