// SPDX-License-Identifier: GPL-2.0-or-later
/*
 * Native leaves for the Rust SHA-512 library: the choice of the block function for
 * this processor, the start-up self-test and the module information. The hash
 * is in lib/crypto/sha512.rs.
 */
#include <crypto/sha2.h>
#include <linux/build_bug.h>
#include <linux/kernel.h>
#include <linux/module.h>
#include <linux/stddef.h>
#include <linux/string.h>
#include "fips-sha.h"

void lupos_sha512_blocks_generic(struct sha512_block_state *state,
		const u8 *data, size_t nblocks);
void lupos_sha512_blocks(struct sha512_block_state *state,
		const u8 *data, size_t nblocks);

static_assert(offsetof(struct __sha512_ctx, bytecount_lo) == 64);
static_assert(offsetof(struct __sha512_ctx, buf) == 80);
static_assert(sizeof(struct __sha512_ctx) == 80 + SHA512_BLOCK_SIZE);
static_assert(offsetof(struct __hmac_sha512_ctx, ostate) == sizeof(struct __sha512_ctx));

#define sha512_blocks_generic lupos_sha512_blocks_generic

#ifdef CONFIG_CRYPTO_LIB_SHA512_ARCH
#include "sha512.h" /* $(SRCARCH)/sha512.h */
#else
#define sha512_blocks sha512_blocks_generic
#endif

void lupos_sha512_blocks(struct sha512_block_state *state,
		const u8 *data, size_t nblocks)
{
	sha512_blocks(state, data, nblocks);
}

#if defined(sha512_mod_init_arch) || defined(CONFIG_CRYPTO_FIPS)
static int __init sha512_mod_init(void)
{
#ifdef sha512_mod_init_arch
	sha512_mod_init_arch();
#endif
	if (fips_enabled) {
		/*
		 * FIPS cryptographic algorithm self-test.  As per the FIPS
		 * Implementation Guidance, testing HMAC-SHA512 satisfies the
		 * test requirement for SHA-384, SHA-512, and HMAC-SHA384 too.
		 */
		u8 mac[SHA512_DIGEST_SIZE];

		hmac_sha512_usingrawkey(fips_test_key, sizeof(fips_test_key),
					fips_test_data, sizeof(fips_test_data),
					mac);
		if (memcmp(fips_test_hmac_sha512_value, mac, sizeof(mac)) != 0)
			panic("sha512: FIPS self-test failed\n");
	}
	return 0;
}
subsys_initcall(sha512_mod_init);

static void __exit sha512_mod_exit(void)
{
}
module_exit(sha512_mod_exit);
#endif

MODULE_DESCRIPTION("SHA-384, SHA-512, HMAC-SHA384, and HMAC-SHA512 library functions");
MODULE_LICENSE("GPL");
