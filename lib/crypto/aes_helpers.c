// SPDX-License-Identifier: GPL-2.0
/*
 * Native leaves for the Rust AES library: the choice of the code for this
 * processor, the start-up call and the module information. The block cipher and
 * its modes are in lib/crypto/aes.rs.
 *
 * Copyright (C) 2017-2019 Linaro Ltd <ard.biesheuvel@linaro.org>
 * Copyright 2026 Google LLC
 */
#include <crypto/aes-cbc-macs.h>
#include <crypto/aes-ccm.h>
#include <crypto/aes-gcm.h>
#include <crypto/aes-xts.h>
#include <crypto/aes.h>
#include <linux/build_bug.h>
#include <linux/cache.h>
#include <linux/export.h>
#include <linux/fips.h>
#include <linux/module.h>
#include <linux/stddef.h>

void lupos_aes_expandkey_generic(u32 rndkeys[], u32 *inv_rndkeys,
				 const u8 *in_key, int key_len);
void lupos_aes_encrypt_generic(const u32 rndkeys[], int nrounds,
			       u8 out[AES_BLOCK_SIZE],
			       const u8 in[AES_BLOCK_SIZE]);
void lupos_aes_decrypt_generic(const u32 inv_rndkeys[], int nrounds,
			       u8 out[AES_BLOCK_SIZE],
			       const u8 in[AES_BLOCK_SIZE]);
void lupos_aes_fips_test(void);
void lupos_aes_preparekey(union aes_enckey_arch *k,
			  union aes_invkey_arch *inv_k,
			  const u8 *in_key, int key_len, int nrounds);
void lupos_aes_encrypt(const struct aes_enckey *key, u8 out[AES_BLOCK_SIZE],
		       const u8 in[AES_BLOCK_SIZE]);
void lupos_aes_decrypt(const struct aes_key *key, u8 out[AES_BLOCK_SIZE],
		       const u8 in[AES_BLOCK_SIZE]);
bool lupos_aes_cbcmac_blocks_arch(u8 h[AES_BLOCK_SIZE],
				  const struct aes_enckey *key, const u8 *data,
				  size_t nblocks, bool enc_before,
				  bool enc_after);

/* The Rust code reads its tables into the cache in steps of 64 bytes. */
static_assert(L1_CACHE_BYTES >= 64);
static_assert(sizeof(union aes_enckey_arch) == AES_MAX_KEYLENGTH);
static_assert(sizeof(union aes_invkey_arch) == AES_MAX_KEYLENGTH);
static_assert(offsetof(struct aes_enckey, k) == 16);
static_assert(offsetof(struct aes_key, inv_k) == 256);
static_assert(sizeof(struct aes_key) == 496);
static_assert(offsetof(struct crypto_aes_ctx, key_dec) == 240);
static_assert(offsetof(struct crypto_aes_ctx, key_length) == 480);
static_assert(offsetof(struct aes_cmac_key, k_final) == 256);
static_assert(sizeof(struct aes_cmac_key) == 288);
static_assert(offsetof(struct aes_cmac_ctx, h) == 16);
static_assert(sizeof(struct aes_cmac_ctx) == 32);
static_assert(offsetof(struct aes_cbcmac_ctx, h) == 16);
static_assert(sizeof(struct aes_cbcmac_ctx) == 32);
static_assert(offsetof(struct aes_xts_key, tweak_key) == 496);
static_assert(sizeof(struct aes_xts_key) == 752);
static_assert(sizeof(struct ghash_key) == 16);
static_assert(offsetof(struct ghash_ctx, acc) == 8);
static_assert(offsetof(struct ghash_ctx, partial) == 24);
static_assert(offsetof(struct aes_gcm_key, ghash) == 256);
static_assert(offsetof(struct aes_gcm_key, authtag_len) == 272);
static_assert(offsetof(struct aes_gcm_ctx, ctr) == 40);
static_assert(offsetof(struct aes_gcm_ctx, keystream) == 56);
static_assert(offsetof(struct aes_gcm_ctx, j0_enc) == 72);
static_assert(offsetof(struct aes_gcm_ctx, ad_len) == 88);
static_assert(sizeof(struct aes_gcm_ctx) == 104);
static_assert(offsetof(struct aes_ccm_key, authtag_len) == 256);
static_assert(offsetof(struct aes_ccm_ctx, mac) == 8);
static_assert(offsetof(struct aes_ccm_ctx, ctr) == 24);
static_assert(offsetof(struct aes_ccm_ctx, keystream) == 40);
static_assert(offsetof(struct aes_ccm_ctx, s0) == 56);
static_assert(offsetof(struct aes_ccm_ctx, ad_remaining) == 72);
static_assert(offsetof(struct aes_ccm_ctx, partial_len) == 88);
static_assert(offsetof(struct aes_ccm_ctx, ad_padded) == 92);
static_assert(sizeof(struct aes_ccm_ctx) == 96);

#define aes_expandkey_generic lupos_aes_expandkey_generic
#define aes_encrypt_generic lupos_aes_encrypt_generic
#define aes_decrypt_generic lupos_aes_decrypt_generic

#ifdef CONFIG_CRYPTO_LIB_AES_ARCH
#include "aes.h" /* $(SRCARCH)/aes.h */
#if defined(aes_ecb_encrypt_arch) || defined(aes_ecb_decrypt_arch) || \
	defined(aes_cbc_encrypt_arch) || defined(aes_cbc_decrypt_arch) || \
	defined(aes_cbc_cts_encrypt_arch) || \
	defined(aes_cbc_cts_decrypt_arch) || defined(aes_ctr_arch) || \
	defined(aes_xctr_arch) || defined(aes_xts_encrypt_arch) || \
	defined(aes_xts_decrypt_arch) || \
	defined(aes_gcm_encrypt_update_arch) || \
	defined(aes_gcm_decrypt_update_arch)
#error "lib/crypto/aes.rs does not call this optimized AES mode yet"
#endif
#if defined(aes_cbcmac_blocks_arch) && !defined(CONFIG_ARM64)
#error "lib/crypto/aes.rs calls the optimized AES-CBC-MAC only on arm64"
#endif
#else
static void aes_preparekey_arch(union aes_enckey_arch *k,
				union aes_invkey_arch *inv_k,
				const u8 *in_key, int key_len, int nrounds)
{
	aes_expandkey_generic(k->rndkeys, inv_k ? inv_k->inv_rndkeys : NULL,
			      in_key, key_len);
}

static void aes_encrypt_arch(const struct aes_enckey *key,
			     u8 out[AES_BLOCK_SIZE],
			     const u8 in[AES_BLOCK_SIZE])
{
	aes_encrypt_generic(key->k.rndkeys, key->nrounds, out, in);
}

static void aes_decrypt_arch(const struct aes_key *key,
			     u8 out[AES_BLOCK_SIZE],
			     const u8 in[AES_BLOCK_SIZE])
{
	aes_decrypt_generic(key->inv_k.inv_rndkeys, key->nrounds, out, in);
}
#endif

void lupos_aes_preparekey(union aes_enckey_arch *k,
			  union aes_invkey_arch *inv_k,
			  const u8 *in_key, int key_len, int nrounds)
{
	aes_preparekey_arch(k, inv_k, in_key, key_len, nrounds);
}

void lupos_aes_encrypt(const struct aes_enckey *key, u8 out[AES_BLOCK_SIZE],
		       const u8 in[AES_BLOCK_SIZE])
{
	aes_encrypt_arch(key, out, in);
}

void lupos_aes_decrypt(const struct aes_key *key, u8 out[AES_BLOCK_SIZE],
		       const u8 in[AES_BLOCK_SIZE])
{
	aes_decrypt_arch(key, out, in);
}

#if defined(CONFIG_ARM64) && IS_ENABLED(CONFIG_CRYPTO_LIB_AES_CBC_MACS)
bool lupos_aes_cbcmac_blocks_arch(u8 h[AES_BLOCK_SIZE],
				  const struct aes_enckey *key, const u8 *data,
				  size_t nblocks, bool enc_before,
				  bool enc_after)
{
#ifdef aes_cbcmac_blocks_arch
	return aes_cbcmac_blocks_arch(h, key, data, nblocks, enc_before,
				      enc_after);
#else
	return false;
#endif
}
#endif

static int __init aes_mod_init(void)
{
#ifdef aes_mod_init_arch
	aes_mod_init_arch();
#endif
#ifdef CONFIG_CRYPTO_FIPS
	if (fips_enabled)
		lupos_aes_fips_test();
#endif
	return 0;
}
subsys_initcall(aes_mod_init);

static void __exit aes_mod_exit(void)
{
}
module_exit(aes_mod_exit);

MODULE_DESCRIPTION("AES block cipher");
MODULE_AUTHOR("Ard Biesheuvel <ard.biesheuvel@linaro.org>");
MODULE_AUTHOR("Eric Biggers <ebiggers@kernel.org>");
MODULE_LICENSE("GPL v2");
