// SPDX-License-Identifier: GPL-2.0-only
/*
 * Native leaves for the Rust CRC32 library: the choice of the code for this
 * processor and the module information. The generic code is in
 * lib/crc/crc32-main.rs.
 */
#include <linux/crc32.h>
#include <linux/export.h>
#include <linux/module.h>
#include <linux/types.h>

u32 lupos_crc32_le_base(u32 crc, const u8 *p, size_t len);
u32 lupos_crc32_be_base(u32 crc, const u8 *p, size_t len);
u32 lupos_crc32c_base(u32 crc, const u8 *p, size_t len);
u32 lupos_crc32_le(u32 crc, const u8 *p, size_t len);
u32 lupos_crc32_be(u32 crc, const u8 *p, size_t len);
u32 lupos_crc32c(u32 crc, const u8 *p, size_t len);

#define crc32_le_base lupos_crc32_le_base
#define crc32_be_base lupos_crc32_be_base
#define crc32c_base lupos_crc32c_base

#ifdef CONFIG_CRC32_ARCH
#include "crc32.h" /* $(SRCARCH)/crc32.h */

u32 crc32_optimizations(void)
{
	return crc32_optimizations_arch();
}
EXPORT_SYMBOL(crc32_optimizations);
#else
#define crc32_le_arch crc32_le_base
#define crc32_be_arch crc32_be_base
#define crc32c_arch crc32c_base
#endif

u32 lupos_crc32_le(u32 crc, const u8 *p, size_t len)
{
	return crc32_le_arch(crc, p, len);
}

u32 lupos_crc32_be(u32 crc, const u8 *p, size_t len)
{
	return crc32_be_arch(crc, p, len);
}

u32 lupos_crc32c(u32 crc, const u8 *p, size_t len)
{
	return crc32c_arch(crc, p, len);
}

#ifdef crc32_mod_init_arch
static int __init crc32_mod_init(void)
{
	crc32_mod_init_arch();
	return 0;
}
subsys_initcall(crc32_mod_init);

static void __exit crc32_mod_exit(void)
{
}
module_exit(crc32_mod_exit);
#endif

MODULE_DESCRIPTION("CRC32 library functions");
MODULE_LICENSE("GPL");
