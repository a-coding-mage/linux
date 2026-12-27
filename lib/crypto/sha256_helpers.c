// SPDX-License-Identifier: GPL-2.0-or-later
/*
 * Native leaves for the Rust SHA-256 library: the choice of the block function for
 * this processor, the start-up self-test and the module information. The hash
 * is in lib/crypto/sha256.rs.
 */
#include <crypto/sha2.h>
#include <linux/build_bug.h>
#include <linux/kernel.h>
#include <linux/module.h>
#include <linux/stddef.h>
#include <linux/string.h>
#include "fips-sha.h"

void lupos_sha256_blocks_generic(struct sha256_block_state *state,
		const u8 *data, size_t nblocks);
void lupos_sha256_blocks(struct sha256_block_state *state,
		const u8 *data, size_t nblocks);
bool lupos_sha256_finup_2x_arch(const struct __sha256_ctx *ctx,
				const u8 *data1, const u8 *data2, size_t len,
				u8 *out1, u8 *out2);
bool lupos_sha256_finup_2x_is_optimized_arch(void);

static_assert(offsetof(struct __sha256_ctx, bytecount) == 32);
static_assert(offsetof(struct __sha256_ctx, buf) == 40);
static_assert(sizeof(struct __sha256_ctx) == 40 + SHA256_BLOCK_SIZE);
static_assert(offsetof(struct __hmac_sha256_ctx, ostate) == sizeof(struct __sha256_ctx));

#define sha256_blocks_generic lupos_sha256_blocks_generic

#ifdef CONFIG_CRYPTO_LIB_SHA256_ARCH
#include "sha256.h" /* $(SRCARCH)/sha256.h */
#else
#define sha256_blocks sha256_blocks_generic
#endif

void lupos_sha256_blocks(struct sha256_block_state *state,
		const u8 *data, size_t nblocks)
{
	sha256_blocks(state, data, nblocks);
}

#ifndef sha256_finup_2x_arch
static bool sha256_finup_2x_arch(const struct __sha256_ctx *ctx,
				 const u8 *data1, const u8 *data2, size_t len,
				 u8 out1[SHA256_DIGEST_SIZE],
				 u8 out2[SHA256_DIGEST_SIZE])
{
	return false;
}
static bool sha256_finup_2x_is_optimized_arch(void)
{
	return false;
}
#endif

bool lupos_sha256_finup_2x_arch(const struct __sha256_ctx *ctx,
				const u8 *data1, const u8 *data2, size_t len,
				u8 *out1, u8 *out2)
{
	return sha256_finup_2x_arch(ctx, data1, data2, len, out1, out2);
}

bool lupos_sha256_finup_2x_is_optimized_arch(void)
{
	return sha256_finup_2x_is_optimized_arch();
}

#if defined(sha256_mod_init_arch) || defined(CONFIG_CRYPTO_FIPS)
static int __init sha256_mod_init(void)
{
#ifdef sha256_mod_init_arch
	sha256_mod_init_arch();
#endif
	if (fips_enabled) {
		/*
		 * FIPS cryptographic algorithm self-test.  As per the FIPS
		 * Implementation Guidance, testing HMAC-SHA256 satisfies the
		 * test requirement for SHA-224, SHA-256, and HMAC-SHA224 too.
		 */
		u8 mac[SHA256_DIGEST_SIZE];

		hmac_sha256_usingrawkey(fips_test_key, sizeof(fips_test_key),
					fips_test_data, sizeof(fips_test_data),
					mac);
		if (memcmp(fips_test_hmac_sha256_value, mac, sizeof(mac)) != 0)
			panic("sha256: FIPS self-test failed\n");
	}
	return 0;
}
subsys_initcall(sha256_mod_init);

static void __exit sha256_mod_exit(void)
{
}
module_exit(sha256_mod_exit);
#endif

MODULE_DESCRIPTION("SHA-224, SHA-256, HMAC-SHA224, and HMAC-SHA256 library functions");
MODULE_LICENSE("GPL");
