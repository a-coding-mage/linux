// SPDX-License-Identifier: GPL-2.0-or-later
/*
 * Native leaves for the Rust firmware tables: the messages, and the export, whose
 * namespace depends on the configuration. The parser is in lib/fw_table.rs.
 */
#include <linux/acpi.h>
#include <linux/build_bug.h>
#include <linux/fw_table.h>
#include <linux/printk.h>
#include <linux/stddef.h>

void lupos_fw_table_err_length(const char *id, int proc_id);
void lupos_fw_table_warn_ignored(const char *id, int proc_id,
				 unsigned int ignored, int count);

static_assert(sizeof(struct acpi_subtable_header) == 2);
static_assert(offsetof(struct acpi_subtable_header, length) == 1);
static_assert(sizeof(struct acpi_hmat_structure) == 8);
static_assert(offsetof(struct acpi_hmat_structure, length) == 4);
static_assert(sizeof(struct acpi_prmt_module_header) == 4);
static_assert(offsetof(struct acpi_prmt_module_header, length) == 2);
static_assert(sizeof(struct acpi_cedt_header) == 4);
static_assert(offsetof(struct acpi_cedt_header, length) == 2);
static_assert(sizeof(struct acpi_cdat_header) == 4);
static_assert(offsetof(struct acpi_cdat_header, length) == 2);
static_assert(offsetof(struct acpi_table_header, length) == 4);
static_assert(offsetof(struct acpi_table_cdat, length) == 0);
static_assert(sizeof(struct acpi_table_cdat) == 16);
static_assert(offsetof(struct acpi_subtable_proc, handler_arg) == 16);
static_assert(offsetof(struct acpi_subtable_proc, count) == 32);
static_assert(sizeof(struct acpi_subtable_proc) == 40);

void lupos_fw_table_err_length(const char *id, int proc_id)
{
	pr_err("[%4.4s:0x%02x] Invalid zero length\n", id, proc_id);
}

void lupos_fw_table_warn_ignored(const char *id, int proc_id,
				 unsigned int ignored, int count)
{
	pr_warn("[%4.4s:0x%02x] ignored %i entries of %i found\n",
		id, proc_id, ignored, count);
}

EXPORT_SYMBOL_FWTBL_LIB(cdat_table_parse);
