// SPDX-License-Identifier: GPL-2.0-or-later
/*
 * Native leaves for the Rust SHA-1 library: the choice of the block function for
 * this processor, the start-up self-test and the module information. The hash
 * is in lib/crypto/sha1.rs.
 */
#include <crypto/sha1.h>
#include <linux/build_bug.h>
#include <linux/kernel.h>
#include <linux/module.h>
#include <linux/stddef.h>
#include <linux/string.h>
#include "fips-sha.h"

void lupos_sha1_blocks_generic(struct sha1_block_state *state,
		const u8 *data, size_t nblocks);
void lupos_sha1_blocks(struct sha1_block_state *state,
		const u8 *data, size_t nblocks);

static_assert(offsetof(struct sha1_ctx, bytecount) == 24);
static_assert(offsetof(struct sha1_ctx, buf) == 32);
static_assert(sizeof(struct sha1_ctx) == 32 + SHA1_BLOCK_SIZE);
static_assert(offsetof(struct hmac_sha1_ctx, ostate) == sizeof(struct sha1_ctx));

#define sha1_blocks_generic lupos_sha1_blocks_generic

#ifdef CONFIG_CRYPTO_LIB_SHA1_ARCH
#include "sha1.h" /* $(SRCARCH)/sha1.h */
#else
#define sha1_blocks sha1_blocks_generic
#endif

void lupos_sha1_blocks(struct sha1_block_state *state,
		const u8 *data, size_t nblocks)
{
	sha1_blocks(state, data, nblocks);
}

#if defined(sha1_mod_init_arch) || defined(CONFIG_CRYPTO_FIPS)
static int __init sha1_mod_init(void)
{
#ifdef sha1_mod_init_arch
	sha1_mod_init_arch();
#endif
	if (fips_enabled) {
		/*
		 * FIPS cryptographic algorithm self-test.  As per the FIPS
		 * Implementation Guidance, testing HMAC-SHA1 satisfies the test
		 * requirement for SHA-1 too.
		 */
		u8 mac[SHA1_DIGEST_SIZE];

		hmac_sha1_usingrawkey(fips_test_key, sizeof(fips_test_key),
				      fips_test_data, sizeof(fips_test_data),
				      mac);
		if (memcmp(fips_test_hmac_sha1_value, mac, sizeof(mac)) != 0)
			panic("sha1: FIPS self-test failed\n");
	}
	return 0;
}
subsys_initcall(sha1_mod_init);

static void __exit sha1_mod_exit(void)
{
}
module_exit(sha1_mod_exit);
#endif

MODULE_DESCRIPTION("SHA-1 and HMAC-SHA1 library functions");
MODULE_LICENSE("GPL");
