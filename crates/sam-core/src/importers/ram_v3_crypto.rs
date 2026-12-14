//! Pure-Rust decryptor for password-encrypted legacy `AccountData.json` vaults (v3 format).
//!
//! Binary layout:
//! - Bytes `0..64`: ASCII 64-byte vault header
//! - Bytes `64..80`: 16-byte Argon2 salt
//! - Bytes `80..104`: 24-byte XSalsa20-Poly1305 nonce
//! - Bytes `104..`: XSalsa20-Poly1305 ciphertext (includes 16-byte Poly1305 MAC)
//! - Password pre-hash: `SHA-512(utf8_password)` -> 64 bytes
//! - KDF: `libsodium-net 0.10.0` `StrengthArgon.Moderate` (`Argon2i13`: `t=6, m=128 MiB, p=1`),
//!   with automatic fallback to modern libsodium `Moderate` (`Argon2id13`: `t=3, m=256 MiB, p=1`).
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-13): Remove internal task and local workspace path references from module docs.
//! - 1.0.0 (2026-12-13): Initial pure-Rust SHA-512 + Argon2i/id + XSalsa20-Poly1305 v3 decryptor.

use crate::error::{SamError, SamResult};
use crate::security::SecretString;
use argon2::{Algorithm, Argon2, Params, Version};
use crypto_secretbox::aead::{Aead, KeyInit};
use crypto_secretbox::{Nonce, XSalsa20Poly1305};
use sha2::{Digest, Sha512};
use zeroize::Zeroizing;

/// Exact 64-byte ASCII header prepended to password-encrypted `RAM v3.7.2` files.
pub const RAM_V3_PASSWORD_HEADER: &[u8; 64] =
    b"Roblox Account Manager created by ic3w0lf22 @ github.com .......";

/// Exact 56-byte ASCII shared entropy used by `RAM v3.7.2` Windows DPAPI mode
/// (preserving the original author's spelling `"BUY"` for byte-level compatibility).
pub const RAM_V3_DPAPI_ENTROPY: &[u8; 56] =
    b"ROBLOX ACCOUNT MANAGER | :) | BROUGHT TO YOU BUY ic3w0lf";

const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 24;
const MAC_LEN: usize = 16;
const MIN_ENCRYPTED_LEN: usize = 64 + SALT_LEN + NONCE_LEN + MAC_LEN;

/// Argon2 profile matching a specific `libsodium` build used by legacy `RAM` releases.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LegacyArgonProfile {
    /// Argon2 algorithm variant (`Argon2i` for libsodium-net 0.10.0, `Argon2id` for newer builds).
    pub algorithm: Algorithm,
    /// Memory cost in KiB (`131072` = 128 MiB or `262144` = 256 MiB).
    pub mem_kib: u32,
    /// Iteration count (`6` for Argon2i Moderate, `3` for Argon2id Moderate).
    pub time_cost: u32,
    /// Parallelism (`1` in libsodium `crypto_pwhash`).
    pub lanes: u32,
}

/// `libsodium-net 0.10.0` `StrengthArgon.Moderate` (`Argon2i13`, 128 MiB, t=6, p=1).
pub const LIBSODIUM_NET_010_MODERATE: LegacyArgonProfile = LegacyArgonProfile {
    algorithm: Algorithm::Argon2i,
    mem_kib: 131_072,
    time_cost: 6,
    lanes: 1,
};

/// Modern `libsodium` `crypto_pwhash_OPSLIMIT_MODERATE` (`Argon2id13`, 256 MiB, t=3, p=1).
pub const LIBSODIUM_MODERN_MODERATE: LegacyArgonProfile = LegacyArgonProfile {
    algorithm: Algorithm::Argon2id,
    mem_kib: 262_144,
    time_cost: 3,
    lanes: 1,
};

/// Pure-Rust decryptor for legacy password-encrypted `RAM v3.7.2` `AccountData.json` files.
pub struct LegacyRamPasswordDecryptor;

impl LegacyRamPasswordDecryptor {
    /// Returns true if `bytes` begins with the 64-byte `RAM v3.7.2` password header.
    pub fn is_password_encrypted(bytes: &[u8]) -> bool {
        bytes.len() >= RAM_V3_PASSWORD_HEADER.len()
            && &bytes[..RAM_V3_PASSWORD_HEADER.len()] == RAM_V3_PASSWORD_HEADER
    }

    /// Decrypts a `RAM v3.7.2` password-protected blob trying libsodium-net 0.10.0 Moderate
    /// (`Argon2i13`) first and falling back to modern libsodium Moderate (`Argon2id13`).
    pub fn decrypt(encrypted: &[u8], password: &SecretString) -> SamResult<Zeroizing<Vec<u8>>> {
        Self::decrypt_with_profiles(
            encrypted,
            password,
            &[LIBSODIUM_NET_010_MODERATE, LIBSODIUM_MODERN_MODERATE],
        )
    }

    /// Decrypts a `RAM v3.7.2` blob trying the supplied ordered list of Argon2 profiles.
    pub fn decrypt_with_profiles(
        encrypted: &[u8],
        password: &SecretString,
        profiles: &[LegacyArgonProfile],
    ) -> SamResult<Zeroizing<Vec<u8>>> {
        if encrypted.len() < MIN_ENCRYPTED_LEN {
            return Err(SamError::legacy_import(format!(
                "Legacy RAM encrypted file is truncated ({} bytes < {MIN_ENCRYPTED_LEN})",
                encrypted.len()
            )));
        }
        if !Self::is_password_encrypted(encrypted) {
            return Err(SamError::legacy_import(
                "Missing 64-byte RAM v3 password encryption header",
            ));
        }

        let salt = &encrypted[64..80];
        let nonce_bytes = &encrypted[80..104];
        let ciphertext = &encrypted[104..];

        // Match AccountManager.cs:422 `CryptoHash.Hash(password)` (SHA-512 of UTF-8 password).
        let password_hash = Zeroizing::new(Sha512::digest(password.expose_secret().as_bytes()));
        let nonce = Nonce::from_slice(nonce_bytes);

        for profile in profiles {
            let derived_key = derive_legacy_key(password_hash.as_slice(), salt, *profile)?;
            let cipher = XSalsa20Poly1305::new_from_slice(derived_key.as_slice())
                .map_err(|_| SamError::crypto("Failed to initialize XSalsa20-Poly1305 cipher"))?;
            if let Ok(plaintext) = cipher.decrypt(nonce, ciphertext) {
                return Ok(Zeroizing::new(plaintext));
            }
        }

        Err(SamError::legacy_import(
            "Failed to decrypt legacy RAM v3 vault (invalid password or corrupted ciphertext)",
        ))
    }
}

fn derive_legacy_key(
    sha512_password: &[u8],
    salt: &[u8],
    profile: LegacyArgonProfile,
) -> SamResult<Zeroizing<[u8; 32]>> {
    let params = Params::new(profile.mem_kib, profile.time_cost, profile.lanes, Some(32))
        .map_err(|err| SamError::crypto(format!("Invalid legacy Argon2 parameters: {err}")))?;
    let argon2 = Argon2::new(profile.algorithm, Version::V0x13, params);
    let mut key = Zeroizing::new([0u8; 32]);
    argon2
        .hash_password_into(sha512_password, salt, &mut *key)
        .map_err(|err| SamError::crypto(format!("Legacy Argon2 key derivation failed: {err}")))?;
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seal_legacy_ram_fixture(
        plaintext: &[u8],
        password: &str,
        profile: LegacyArgonProfile,
    ) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        let salt = [0x11u8; 16];
        let nonce_bytes = [0x22u8; 24];
        let sha512 = Sha512::digest(password.as_bytes());
        let key = derive_legacy_key(sha512.as_slice(), &salt, profile)?;
        let cipher = XSalsa20Poly1305::new_from_slice(key.as_slice())?;
        let ct = cipher
            .encrypt(Nonce::from_slice(&nonce_bytes), plaintext)
            .map_err(|_| "fixture encrypt failed")?;

        let mut blob = Vec::new();
        blob.extend_from_slice(RAM_V3_PASSWORD_HEADER);
        blob.extend_from_slice(&salt);
        blob.extend_from_slice(&nonce_bytes);
        blob.extend_from_slice(&ct);
        Ok(blob)
    }

    #[test]
    fn decrypts_both_argon2i_and_argon2id_ram_v3_byte_layouts()
    -> Result<(), Box<dyn std::error::Error>> {
        let sample_json = br#"[{"Username":"LegacyUser","SecurityToken":"_|WARNING:-TEST"}]"#;
        let pass = SecretString::new("RamLegacyPass2026");

        // Fast profiles verify exact SHA-512 + Argon2i/Argon2id + XSalsa20-Poly1305 framing.
        let fast_i = LegacyArgonProfile {
            algorithm: Algorithm::Argon2i,
            mem_kib: 8_192,
            time_cost: 2,
            lanes: 1,
        };
        let fast_id = LegacyArgonProfile {
            algorithm: Algorithm::Argon2id,
            mem_kib: 8_192,
            time_cost: 2,
            lanes: 1,
        };

        let blob_i = seal_legacy_ram_fixture(sample_json, pass.expose_secret(), fast_i)?;
        assert!(LegacyRamPasswordDecryptor::is_password_encrypted(&blob_i));
        let plain_i =
            LegacyRamPasswordDecryptor::decrypt_with_profiles(&blob_i, &pass, &[fast_i, fast_id])?;
        assert_eq!(plain_i.as_slice(), sample_json);

        let blob_id = seal_legacy_ram_fixture(sample_json, pass.expose_secret(), fast_id)?;
        let plain_id = LegacyRamPasswordDecryptor::decrypt_with_profiles(
            &blob_id,
            &pass,
            &[fast_i, fast_id],
        )?;
        assert_eq!(plain_id.as_slice(), sample_json);

        let wrong = SecretString::new("WrongPassword");
        assert!(
            LegacyRamPasswordDecryptor::decrypt_with_profiles(&blob_i, &wrong, &[fast_i, fast_id])
                .is_err()
        );
        Ok(())
    }
}
