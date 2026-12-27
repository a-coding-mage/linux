// SPDX-License-Identifier: GPL-2.0 OR MIT
/*
 * Native leaves for the Rust BLAKE2s hash: the choice of the compression
 * function for this processor and the module information. The hash is in
 * lib/crypto/blake2s.rs.
 */
#include <crypto/blake2s.h>
#include <linux/build_bug.h>
#include <linux/kernel.h>
#include <linux/module.h>
#include <linux/stddef.h>

void lupos_blake2s_compress_generic(struct blake2s_ctx *ctx,
		const u8 *data, size_t nblocks, u32 inc);
void lupos_blake2s_compress(struct blake2s_ctx *ctx,
		const u8 *data, size_t nblocks, u32 inc);

static_assert(offsetof(struct blake2s_ctx, t) == 32);
static_assert(offsetof(struct blake2s_ctx, f) == 40);
static_assert(offsetof(struct blake2s_ctx, buf) == 48);
static_assert(offsetof(struct blake2s_ctx, buflen) == 112);
static_assert(offsetof(struct blake2s_ctx, outlen) == 116);

#define blake2s_compress_generic lupos_blake2s_compress_generic

#ifdef CONFIG_CRYPTO_LIB_BLAKE2S_ARCH
#include "blake2s.h" /* $(SRCARCH)/blake2s.h */
#else
#define blake2s_compress blake2s_compress_generic
#endif

void lupos_blake2s_compress(struct blake2s_ctx *ctx,
		const u8 *data, size_t nblocks, u32 inc)
{
	blake2s_compress(ctx, data, nblocks, inc);
}

#ifdef blake2s_mod_init_arch
static int __init blake2s_mod_init(void)
{
	blake2s_mod_init_arch();
	return 0;
}
subsys_initcall(blake2s_mod_init);
#endif

MODULE_DESCRIPTION("BLAKE2s hash function");
MODULE_AUTHOR("Jason A. Donenfeld <Jason@zx2c4.com>");
