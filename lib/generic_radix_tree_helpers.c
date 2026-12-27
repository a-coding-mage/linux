// SPDX-License-Identifier: GPL-2.0-only
/*
 * Native leaf for the Rust generic radix tree: the allocation of a node. The
 * tree is in lib/generic-radix-tree.rs.
 */
#include <linux/generic-radix-tree.h>

struct genradix_node *lupos_genradix_alloc_node(gfp_t gfp);

static_assert(sizeof(struct genradix_node) == 512);
static_assert(sizeof(struct genradix_iter) == 16);

struct genradix_node *lupos_genradix_alloc_node(gfp_t gfp)
{
	return genradix_alloc_node(gfp);
}
