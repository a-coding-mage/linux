// SPDX-License-Identifier: GPL-2.0 OR MIT
/*
 * Native leaves for the Rust BLAKE2b hash: the choice of the compression
 * function for this processor and the module information. The hash is in
 * lib/crypto/blake2b.rs.
 */
#include <crypto/blake2b.h>
#include <linux/build_bug.h>
#include <linux/kernel.h>
#include <linux/module.h>
#include <linux/stddef.h>

void lupos_blake2b_compress_generic(struct blake2b_ctx *ctx,
		const u8 *data, size_t nblocks, u32 inc);
void lupos_blake2b_compress(struct blake2b_ctx *ctx,
		const u8 *data, size_t nblocks, u32 inc);

static_assert(offsetof(struct blake2b_ctx, t) == 64);
static_assert(offsetof(struct blake2b_ctx, f) == 80);
static_assert(offsetof(struct blake2b_ctx, buf) == 96);
static_assert(offsetof(struct blake2b_ctx, buflen) == 224);
static_assert(offsetof(struct blake2b_ctx, outlen) == 228);

#define blake2b_compress_generic lupos_blake2b_compress_generic

#ifdef CONFIG_CRYPTO_LIB_BLAKE2B_ARCH
#include "blake2b.h" /* $(SRCARCH)/blake2b.h */
#else
#define blake2b_compress blake2b_compress_generic
#endif

void lupos_blake2b_compress(struct blake2b_ctx *ctx,
		const u8 *data, size_t nblocks, u32 inc)
{
	blake2b_compress(ctx, data, nblocks, inc);
}

#ifdef blake2b_mod_init_arch
static int __init blake2b_mod_init(void)
{
	blake2b_mod_init_arch();
	return 0;
}
subsys_initcall(blake2b_mod_init);

static void __exit blake2b_mod_exit(void)
{
}
module_exit(blake2b_mod_exit);
#endif

MODULE_DESCRIPTION("BLAKE2b hash function");
MODULE_LICENSE("GPL");
