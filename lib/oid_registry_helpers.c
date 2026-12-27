// SPDX-License-Identifier: GPL-2.0-or-later
/*
 * Generated tables and module information for the Rust OID registry, which is
 * in lib/oid_registry.rs.
 */
#include <linux/build_bug.h>
#include <linux/module.h>
#include <linux/oid_registry.h>
#include "oid_registry_data.c"

struct lupos_oid_tables {
	const unsigned short *index;
	const unsigned char *data;
	const void *search;
	unsigned int nr;
};

extern const struct lupos_oid_tables lupos_oid_tables;

/* The Rust entry is a byte for the hash, one for the OID and padding. */
static_assert(sizeof(oid_search_table[0]) == 4);
static_assert(OID__NR < 256);

const struct lupos_oid_tables lupos_oid_tables = {
	.index = oid_index,
	.data = oid_data,
	.search = oid_search_table,
	.nr = OID__NR,
};

MODULE_DESCRIPTION("OID Registry");
MODULE_AUTHOR("Red Hat, Inc.");
MODULE_LICENSE("GPL");
