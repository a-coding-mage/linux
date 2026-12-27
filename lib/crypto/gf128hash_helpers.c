// SPDX-License-Identifier: GPL-2.0-or-later
/*
 * Native leaves for the Rust GHASH and POLYVAL: the choice of the code for this
 * processor and the module information. The hashes are in
 * lib/crypto/gf128hash.rs.
 */
#include <crypto/gf128hash.h>
#include <linux/build_bug.h>
#include <linux/module.h>
#include <linux/stddef.h>
#include <linux/string.h>
#include <linux/unaligned.h>

void lupos_polyval_mul_generic(struct polyval_elem *a,
			       const struct polyval_elem *b);
void lupos_ghash_blocks_generic(struct polyval_elem *acc,
				const struct polyval_elem *key,
				const u8 *data, size_t nblocks);
void lupos_polyval_blocks_generic(struct polyval_elem *acc,
				  const struct polyval_elem *key,
				  const u8 *data, size_t nblocks);
void lupos_ghash_key_to_polyval(const u8 in[GHASH_BLOCK_SIZE],
				struct polyval_elem *out);
void lupos_ghash_preparekey(struct ghash_key *key,
			    const u8 raw_key[GHASH_BLOCK_SIZE]);
void lupos_ghash_mul(struct polyval_elem *acc, const struct ghash_key *key);
void lupos_ghash_blocks(struct polyval_elem *acc, const struct ghash_key *key,
			const u8 *data, size_t nblocks);
void lupos_polyval_preparekey(struct polyval_key *key,
			      const u8 raw_key[POLYVAL_BLOCK_SIZE]);
void lupos_polyval_mul(struct polyval_elem *acc, const struct polyval_key *key);
void lupos_polyval_blocks(struct polyval_elem *acc,
			  const struct polyval_key *key,
			  const u8 *data, size_t nblocks);

static_assert(offsetof(struct ghash_ctx, acc) == 8);
static_assert(offsetof(struct ghash_ctx, partial) == 24);
static_assert(sizeof(struct ghash_ctx) == 32);
static_assert(offsetof(struct polyval_ctx, acc) == 8);
static_assert(offsetof(struct polyval_ctx, partial) == 24);
static_assert(sizeof(struct polyval_ctx) == 32);

#define polyval_mul_generic lupos_polyval_mul_generic
#define ghash_blocks_generic lupos_ghash_blocks_generic
#define polyval_blocks_generic lupos_polyval_blocks_generic

#ifdef CONFIG_CRYPTO_LIB_GF128HASH_ARCH
#include "gf128hash.h" /* $(SRCARCH)/gf128hash.h */
#endif

void lupos_ghash_preparekey(struct ghash_key *key,
			    const u8 raw_key[GHASH_BLOCK_SIZE])
{
#ifdef ghash_preparekey_arch
	ghash_preparekey_arch(key, raw_key);
#else
	lupos_ghash_key_to_polyval(raw_key, &key->h);
#endif
}

void lupos_ghash_mul(struct polyval_elem *acc, const struct ghash_key *key)
{
#ifdef ghash_mul_arch
	ghash_mul_arch(acc, key);
#elif defined(ghash_blocks_arch)
	static const u8 zeroes[GHASH_BLOCK_SIZE];

	ghash_blocks_arch(acc, key, zeroes, 1);
#else
	polyval_mul_generic(acc, &key->h);
#endif
}

void lupos_ghash_blocks(struct polyval_elem *acc, const struct ghash_key *key,
			const u8 *data, size_t nblocks)
{
#ifdef ghash_blocks_arch
	ghash_blocks_arch(acc, key, data, nblocks);
#else
	ghash_blocks_generic(acc, &key->h, data, nblocks);
#endif
}

void lupos_polyval_preparekey(struct polyval_key *key,
			      const u8 raw_key[POLYVAL_BLOCK_SIZE])
{
#ifdef polyval_preparekey_arch
	polyval_preparekey_arch(key, raw_key);
#else
	memcpy(key->h.bytes, raw_key, POLYVAL_BLOCK_SIZE);
#endif
}

void lupos_polyval_mul(struct polyval_elem *acc, const struct polyval_key *key)
{
#ifdef polyval_mul_arch
	polyval_mul_arch(acc, key);
#elif defined(polyval_blocks_arch)
	static const u8 zeroes[POLYVAL_BLOCK_SIZE];

	polyval_blocks_arch(acc, key, zeroes, 1);
#else
	polyval_mul_generic(acc, &key->h);
#endif
}

void lupos_polyval_blocks(struct polyval_elem *acc,
			  const struct polyval_key *key,
			  const u8 *data, size_t nblocks)
{
#ifdef polyval_blocks_arch
	polyval_blocks_arch(acc, key, data, nblocks);
#else
	polyval_blocks_generic(acc, &key->h, data, nblocks);
#endif
}

#ifdef gf128hash_mod_init_arch
static int __init gf128hash_mod_init(void)
{
	gf128hash_mod_init_arch();
	return 0;
}
subsys_initcall(gf128hash_mod_init);

static void __exit gf128hash_mod_exit(void)
{
}
module_exit(gf128hash_mod_exit);
#endif

MODULE_DESCRIPTION("GF(2^128) polynomial hashing: GHASH and POLYVAL");
MODULE_LICENSE("GPL");
