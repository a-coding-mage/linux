// SPDX-License-Identifier: GPL-2.0-only
//! Native kernel crate for the AES library.
//!
//! The distinct crate basename lets Kbuild select the Rust implementation
//! without ambiguity with the retained C translation unit.

#[path = "../../rust/ffi_export.rs"]
mod ffi_export;
#[path = "aes.rs"]
mod implementation;
#[allow(dead_code)] // Not every configuration has a mode that uses it.
#[path = "memzero.rs"]
mod memzero;

pub use implementation::*;

/// Report a caller that breaks the rules.
#[allow(dead_code)] // Not every configuration has a mode that uses it.
#[cold]
fn warn() {
    #[cfg(CONFIG_BUG)]
    kernel::warn_on!(true);
}

ffi_export::export_symbol!(crypto_aes_sbox, crypto_aes_sbox, "", "");
ffi_export::export_symbol!(crypto_aes_inv_sbox, crypto_aes_inv_sbox, "", "");
ffi_export::export_symbol!(aes_enc_tab, aes_enc_tab, "", "");
ffi_export::export_symbol!(aes_dec_tab, aes_dec_tab, "", "");
ffi_export::export_symbol!(aes_expandkey, aes_expandkey, "", "");
ffi_export::export_symbol!(aes_preparekey, aes_preparekey, "", "");
ffi_export::export_symbol!(aes_prepareenckey, aes_prepareenckey, "", "");
ffi_export::export_symbol!(aes_encrypt, aes_encrypt, "", "");
ffi_export::export_symbol!(aes_decrypt, aes_decrypt, "", "");
#[cfg(CONFIG_CRYPTO_LIB_AES_CBC_MACS)]
ffi_export::export_symbol!(aes_cmac_preparekey, aes_cmac_preparekey, "GPL", "");
#[cfg(CONFIG_CRYPTO_LIB_AES_CBC_MACS)]
ffi_export::export_symbol!(aes_xcbcmac_preparekey, aes_xcbcmac_preparekey, "GPL", "");
#[cfg(CONFIG_CRYPTO_LIB_AES_CBC_MACS)]
ffi_export::export_symbol!(aes_cmac_update, aes_cmac_update, "GPL", "");
#[cfg(CONFIG_CRYPTO_LIB_AES_CBC_MACS)]
ffi_export::export_symbol!(aes_cmac_final, aes_cmac_final, "GPL", "");
#[cfg(CONFIG_CRYPTO_LIB_AES_CBC_MACS)]
ffi_export::export_symbol!(
    aes_cbcmac_update,
    aes_cbcmac_update,
    "GPL",
    "CRYPTO_INTERNAL"
);
#[cfg(CONFIG_CRYPTO_LIB_AES_CBC_MACS)]
ffi_export::export_symbol!(aes_cbcmac_final, aes_cbcmac_final, "GPL", "CRYPTO_INTERNAL");
#[cfg(CONFIG_CRYPTO_LIB_AES_ECB)]
ffi_export::export_symbol!(aes_ecb_encrypt, aes_ecb_encrypt, "GPL", "");
#[cfg(CONFIG_CRYPTO_LIB_AES_ECB)]
ffi_export::export_symbol!(aes_ecb_decrypt, aes_ecb_decrypt, "GPL", "");
#[cfg(CONFIG_CRYPTO_LIB_AES_CBC)]
ffi_export::export_symbol!(aes_cbc_encrypt, aes_cbc_encrypt, "GPL", "");
#[cfg(CONFIG_CRYPTO_LIB_AES_CBC)]
ffi_export::export_symbol!(aes_cbc_decrypt, aes_cbc_decrypt, "GPL", "");
#[cfg(CONFIG_CRYPTO_LIB_AES_CBC)]
ffi_export::export_symbol!(aes_cbc_cts_encrypt, aes_cbc_cts_encrypt, "GPL", "");
#[cfg(CONFIG_CRYPTO_LIB_AES_CBC)]
ffi_export::export_symbol!(aes_cbc_cts_decrypt, aes_cbc_cts_decrypt, "GPL", "");
#[cfg(CONFIG_CRYPTO_LIB_AES_CTR)]
ffi_export::export_symbol!(aes_ctr, aes_ctr, "GPL", "");
#[cfg(CONFIG_CRYPTO_LIB_AES_CTR)]
ffi_export::export_symbol!(aes_xctr, aes_xctr, "GPL", "");
#[cfg(CONFIG_CRYPTO_LIB_AES_XTS)]
ffi_export::export_symbol!(aes_xts_preparekey, aes_xts_preparekey, "GPL", "");
#[cfg(CONFIG_CRYPTO_LIB_AES_XTS)]
ffi_export::export_symbol!(aes_xts_encrypt, aes_xts_encrypt, "GPL", "");
#[cfg(CONFIG_CRYPTO_LIB_AES_XTS)]
ffi_export::export_symbol!(aes_xts_decrypt, aes_xts_decrypt, "GPL", "");
#[cfg(CONFIG_CRYPTO_LIB_AES_GCM)]
ffi_export::export_symbol!(aes_gcm_preparekey, aes_gcm_preparekey, "GPL", "");
#[cfg(CONFIG_CRYPTO_LIB_AES_GCM)]
ffi_export::export_symbol!(aes_gcm_init, aes_gcm_init, "GPL", "");
#[cfg(CONFIG_CRYPTO_LIB_AES_GCM)]
ffi_export::export_symbol!(aes_gcm_auth_update, aes_gcm_auth_update, "GPL", "");
#[cfg(CONFIG_CRYPTO_LIB_AES_GCM)]
ffi_export::export_symbol!(aes_gcm_encrypt_update, aes_gcm_encrypt_update, "GPL", "");
#[cfg(CONFIG_CRYPTO_LIB_AES_GCM)]
ffi_export::export_symbol!(aes_gcm_decrypt_update, aes_gcm_decrypt_update, "GPL", "");
#[cfg(CONFIG_CRYPTO_LIB_AES_GCM)]
ffi_export::export_symbol!(aes_gcm_encrypt_final, aes_gcm_encrypt_final, "GPL", "");
#[cfg(CONFIG_CRYPTO_LIB_AES_GCM)]
ffi_export::export_symbol!(aes_gcm_decrypt_final, aes_gcm_decrypt_final, "GPL", "");
#[cfg(CONFIG_CRYPTO_LIB_AES_GCM)]
ffi_export::export_symbol!(aes_gcm_encrypt, aes_gcm_encrypt, "GPL", "");
#[cfg(CONFIG_CRYPTO_LIB_AES_GCM)]
ffi_export::export_symbol!(aes_gcm_decrypt, aes_gcm_decrypt, "GPL", "");
#[cfg(CONFIG_CRYPTO_LIB_AES_CCM)]
ffi_export::export_symbol!(aes_ccm_preparekey, aes_ccm_preparekey, "GPL", "");
#[cfg(CONFIG_CRYPTO_LIB_AES_CCM)]
ffi_export::export_symbol!(aes_ccm_init, aes_ccm_init, "GPL", "");
#[cfg(CONFIG_CRYPTO_LIB_AES_CCM)]
ffi_export::export_symbol!(aes_ccm_auth_update, aes_ccm_auth_update, "GPL", "");
#[cfg(CONFIG_CRYPTO_LIB_AES_CCM)]
ffi_export::export_symbol!(aes_ccm_encrypt_update, aes_ccm_encrypt_update, "GPL", "");
#[cfg(CONFIG_CRYPTO_LIB_AES_CCM)]
ffi_export::export_symbol!(aes_ccm_decrypt_update, aes_ccm_decrypt_update, "GPL", "");
#[cfg(CONFIG_CRYPTO_LIB_AES_CCM)]
ffi_export::export_symbol!(aes_ccm_encrypt_final, aes_ccm_encrypt_final, "GPL", "");
#[cfg(CONFIG_CRYPTO_LIB_AES_CCM)]
ffi_export::export_symbol!(aes_ccm_decrypt_final, aes_ccm_decrypt_final, "GPL", "");
#[cfg(CONFIG_CRYPTO_LIB_AES_CCM)]
ffi_export::export_symbol!(aes_ccm_encrypt, aes_ccm_encrypt, "GPL", "");
#[cfg(CONFIG_CRYPTO_LIB_AES_CCM)]
ffi_export::export_symbol!(aes_ccm_decrypt, aes_ccm_decrypt, "GPL", "");
