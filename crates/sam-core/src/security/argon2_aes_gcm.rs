//! `vault.samv` authenticated encryption engine using Argon2id + AES-256-GCM.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-13): Remove internal task/spec tags from module docs.
//! - 1.0.0 (2026-12-13): Initial Argon2id + AES-256-GCM cipher binding the 64-byte VaultHeaderV1 as AAD.

use crate::error::{SamError, SamResult};
use crate::security::{
    SecretString, VAULT_FORMAT_MAJOR, VAULT_FORMAT_MINOR, VAULT_HEADER_LEN, VaultHeaderV1,
    VaultKdfMode,
};
use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use argon2::{Algorithm, Argon2, Params, Version};
use rand::RngCore;
use rand::rngs::OsRng;
use zeroize::Zeroizing;

/// Production Argon2id memory parameter (64 MiB = 65536 KiB).
pub const DEFAULT_ARGON_MEM_KIB: u32 = 65_536;

/// Production Argon2id iteration parameter (`t = 3`).
pub const DEFAULT_ARGON_TIME: u32 = 3;

/// Production Argon2id parallelism parameter (`p = 4`).
pub const DEFAULT_ARGON_LANES: u32 = 4;

/// Maximum decompressed vault payload size (64 MiB) to defend against malformed zstd streams.
const MAX_DECOMPRESSED_VAULT_BYTES: usize = 64 * 1024 * 1024;

/// Keying material used to seal or open a `vault.samv` binary blob.
#[derive(Clone)]
pub enum VaultUnlockKey {
    /// Master Password mode (`KDF_MODE = 0x01`) deriving a 256-bit key via Argon2id.
    MasterPassword(SecretString),
    /// OS Keyring / DPAPI mode (`KDF_MODE = 0x02`) supplying a 256-bit raw DEK directly.
    OsKeyringDek(Zeroizing<[u8; 32]>),
}

/// Configurable Argon2id KDF cost parameters for Master Password vaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Argon2KdfParams {
    /// Memory size in KiB.
    pub mem_kib: u32,
    /// Number of iterations.
    pub time: u32,
    /// Parallelism degree (lanes).
    pub lanes: u32,
}

impl Default for Argon2KdfParams {
    fn default() -> Self {
        Self {
            mem_kib: DEFAULT_ARGON_MEM_KIB,
            time: DEFAULT_ARGON_TIME,
            lanes: DEFAULT_ARGON_LANES,
        }
    }
}

/// Authenticated cipher sealing and opening `vault.samv` binary payloads.
pub struct Argon2AesGcmCipher;

impl Argon2AesGcmCipher {
    /// Encrypts `plaintext` using production Argon2id defaults (64 MiB, t=3, p=4) or a raw DEK.
    pub fn seal(
        plaintext: &[u8],
        key: &VaultUnlockKey,
        compress_zstd: bool,
    ) -> SamResult<Vec<u8>> {
        Self::seal_with_params(plaintext, key, compress_zstd, Argon2KdfParams::default())
    }

    /// Encrypts `plaintext` with explicit Argon2id parameters, binding the 64-byte header as AAD.
    pub fn seal_with_params(
        plaintext: &[u8],
        key: &VaultUnlockKey,
        compress_zstd: bool,
        params: Argon2KdfParams,
    ) -> SamResult<Vec<u8>> {
        let mut salt = [0u8; 16];
        let mut nonce_bytes = [0u8; 12];
        OsRng.fill_bytes(&mut salt);
        OsRng.fill_bytes(&mut nonce_bytes);

        let (kdf_mode, mem_kib, time, lanes, derived_key) = match key {
            VaultUnlockKey::MasterPassword(password) => {
                let dk = derive_argon2id_key(password.expose_secret().as_bytes(), &salt, params)?;
                (
                    VaultKdfMode::MasterPasswordArgon2id,
                    params.mem_kib,
                    params.time,
                    params.lanes,
                    dk,
                )
            }
            VaultUnlockKey::OsKeyringDek(raw_dek) => (
                VaultKdfMode::OsKeyringWrappedDek,
                0,
                0,
                0,
                raw_dek.clone(),
            ),
        };

        let header = VaultHeaderV1 {
            format_major: VAULT_FORMAT_MAJOR,
            format_minor: VAULT_FORMAT_MINOR,
            kdf_mode,
            zstd_compressed: compress_zstd,
            argon_mem_kib: mem_kib,
            argon_time: time,
            argon_lanes: lanes,
            kdf_salt: salt,
            aes_gcm_nonce: nonce_bytes,
        };
        let header_bytes = header.to_bytes();

        let body = if compress_zstd {
            Zeroizing::new(
                zstd::bulk::compress(plaintext, 3)
                    .map_err(|err| SamError::crypto(format!("Vault zstd compression failed: {err}")))?,
            )
        } else {
            Zeroizing::new(plaintext.to_vec())
        };

        let cipher = Aes256Gcm::new_from_slice(&*derived_key)
            .map_err(|_| SamError::crypto("Failed to initialize AES-256-GCM cipher"))?;
        let nonce = Nonce::from_slice(&nonce_bytes);
        let ciphertext = cipher
            .encrypt(
                nonce,
                Payload {
                    msg: body.as_slice(),
                    aad: &header_bytes,
                },
            )
            .map_err(|_| SamError::crypto("AES-256-GCM vault encryption failed"))?;

        let mut output = Vec::with_capacity(VAULT_HEADER_LEN + ciphertext.len());
        output.extend_from_slice(&header_bytes);
        output.extend_from_slice(&ciphertext);
        Ok(output)
    }

    /// Verifies the 64-byte header, decrypts ciphertext with header AAD, and optionally decompresses.
    pub fn open(blob: &[u8], key: &VaultUnlockKey) -> SamResult<Zeroizing<Vec<u8>>> {
        let header = VaultHeaderV1::from_bytes(blob)?;
        let header_bytes = &blob[..VAULT_HEADER_LEN];
        let ciphertext = &blob[VAULT_HEADER_LEN..];
        if ciphertext.len() < 16 {
            return Err(SamError::vault_corrupted(
                "Vault ciphertext is shorter than the 16-byte GCM tag",
            ));
        }

        let derived_key = match (header.kdf_mode, key) {
            (VaultKdfMode::MasterPasswordArgon2id, VaultUnlockKey::MasterPassword(password)) => {
                let params = Argon2KdfParams {
                    mem_kib: header.argon_mem_kib,
                    time: header.argon_time,
                    lanes: header.argon_lanes,
                };
                derive_argon2id_key(password.expose_secret().as_bytes(), &header.kdf_salt, params)?
            }
            (VaultKdfMode::OsKeyringWrappedDek, VaultUnlockKey::OsKeyringDek(raw_dek)) => {
                raw_dek.clone()
            }
            _ => {
                return Err(SamError::crypto(
                    "Vault unlock key mode does not match vault header KDF mode",
                ));
            }
        };

        let cipher = Aes256Gcm::new_from_slice(&*derived_key)
            .map_err(|_| SamError::crypto("Failed to initialize AES-256-GCM cipher"))?;
        let nonce = Nonce::from_slice(&header.aes_gcm_nonce);
        let decrypted = Zeroizing::new(
            cipher
                .decrypt(
                    nonce,
                    Payload {
                        msg: ciphertext,
                        aad: header_bytes,
                    },
                )
                .map_err(|_| {
                    SamError::crypto(
                        "Vault decryption failed (invalid master password or tampered ciphertext)",
                    )
                })?,
        );

        if header.zstd_compressed {
            let plain = zstd::bulk::decompress(decrypted.as_slice(), MAX_DECOMPRESSED_VAULT_BYTES)
                .map_err(|err| {
                    SamError::vault_corrupted(format!("Vault zstd decompression failed: {err}"))
                })?;
            Ok(Zeroizing::new(plain))
        } else {
            Ok(decrypted)
        }
    }
}

fn derive_argon2id_key(
    password: &[u8],
    salt: &[u8; 16],
    cfg: Argon2KdfParams,
) -> SamResult<Zeroizing<[u8; 32]>> {
    let params = Params::new(cfg.mem_kib, cfg.time, cfg.lanes, Some(32))
        .map_err(|err| SamError::crypto(format!("Invalid Argon2id parameters: {err}")))?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut output = Zeroizing::new([0u8; 32]);
    argon2
        .hash_password_into(password, salt, &mut *output)
        .map_err(|err| SamError::crypto(format!("Argon2id key derivation failed: {err}")))?;
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_with_production_argon2id_and_rejects_any_bit_flip()
    -> Result<(), Box<dyn std::error::Error>> {
        let key = VaultUnlockKey::MasterPassword(SecretString::new("StrataMasterPass!2026"));
        let payload = br#"{"accounts":[{"username":"strata_test_user"}]}"#;

        let sealed = Argon2AesGcmCipher::seal(payload, &key, true)?;
        assert!(sealed.len() > VAULT_HEADER_LEN + 16);

        let opened = Argon2AesGcmCipher::open(&sealed, &key)?;
        assert_eq!(opened.as_slice(), payload);

        // Wrong password must fail authentication.
        let wrong_key = VaultUnlockKey::MasterPassword(SecretString::new("WrongPassword"));
        assert!(Argon2AesGcmCipher::open(&sealed, &wrong_key).is_err());

        // Single-bit flip in header (offset 10: minor version) must fail CRC + AAD.
        let mut tampered_header = sealed.clone();
        tampered_header[10] ^= 0x01;
        assert!(Argon2AesGcmCipher::open(&tampered_header, &key).is_err());

        // Single-bit flip in header WITH recomputed CRC must STILL fail AES-GCM AAD!
        let mut tampered_aad = sealed.clone();
        tampered_aad[10] ^= 0x01;
        let new_crc = crc32c::crc32c(&tampered_aad[0..56]);
        tampered_aad[56..60].copy_from_slice(&new_crc.to_le_bytes());
        assert!(Argon2AesGcmCipher::open(&tampered_aad, &key).is_err());

        // Single-bit flip in ciphertext must fail AES-GCM authentication tag.
        let mut tampered_ct = sealed.clone();
        let last = tampered_ct.len() - 1;
        tampered_ct[last] ^= 0x80;
        assert!(Argon2AesGcmCipher::open(&tampered_ct, &key).is_err());
        Ok(())
    }

    #[test]
    fn supports_os_keyring_dek_mode_without_compression() -> Result<(), Box<dyn std::error::Error>> {
        let key = VaultUnlockKey::OsKeyringDek(Zeroizing::new([0x42u8; 32]));
        let payload = b"vault-dek-payload";
        let sealed = Argon2AesGcmCipher::seal(payload, &key, false)?;
        let opened = Argon2AesGcmCipher::open(&sealed, &key)?;
        assert_eq!(opened.as_slice(), payload);
        Ok(())
    }
}
