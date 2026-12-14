//! Fixed 64-byte binary header for `vault.samv` v1.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-13): Remove internal task/spec tags from module docs.
//! - 1.0.0 (2026-12-13): Initial 64-byte VaultHeaderV1 encoder/decoder with CRC32C validation.

use crate::error::{SamError, SamResult};

/// Fixed size of the binary `vault.samv` header in bytes.
pub const VAULT_HEADER_LEN: usize = 64;

/// 8-byte binary magic signature (PNG-style corruption detector for `SAM`).
pub const VAULT_MAGIC: [u8; 8] = [0x89, b'S', b'A', b'M', 0x0D, 0x0A, 0x1A, 0x0A];

/// Supported vault format major version.
pub const VAULT_FORMAT_MAJOR: u16 = 1;

/// Supported vault format minor version.
pub const VAULT_FORMAT_MINOR: u16 = 0;

/// Flag bit 0: indicates the plaintext JSON payload is compressed with zstd prior to encryption.
pub const FLAG_ZSTD_COMPRESSED: u8 = 0x01;

/// Key derivation / key wrapping mode encoded at header byte offset 12.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum VaultKdfMode {
    /// 256-bit key derived from a user Master Password via Argon2id.
    MasterPasswordArgon2id = 0x01,
    /// 256-bit DEK managed by the OS native keyring (Windows DPAPI / Keychain / Keystore).
    OsKeyringWrappedDek = 0x02,
}

impl VaultKdfMode {
    /// Decodes a raw byte into [`VaultKdfMode`].
    pub fn from_byte(raw: u8) -> SamResult<Self> {
        match raw {
            0x01 => Ok(Self::MasterPasswordArgon2id),
            0x02 => Ok(Self::OsKeyringWrappedDek),
            other => Err(SamError::vault_corrupted(format!(
                "Unsupported vault KDF mode byte: 0x{other:02X}"
            ))),
        }
    }
}

/// Parsed representation of the 64-byte `vault.samv` binary header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultHeaderV1 {
    /// Major format version (`1`).
    pub format_major: u16,
    /// Minor format version (`0`).
    pub format_minor: u16,
    /// Key derivation or wrapping mode.
    pub kdf_mode: VaultKdfMode,
    /// Whether zstd compression was applied before AES-256-GCM encryption.
    pub zstd_compressed: bool,
    /// Argon2id memory cost in KiB (`65536` for Master Password mode; `0` for OS Keyring mode).
    pub argon_mem_kib: u32,
    /// Argon2id time cost / iterations (`3` for Master Password mode; `0` for OS Keyring mode).
    pub argon_time: u32,
    /// Argon2id parallelism / lanes (`4` for Master Password mode; `0` for OS Keyring mode).
    pub argon_lanes: u32,
    /// 16-byte CSPRNG salt.
    pub kdf_salt: [u8; 16],
    /// 12-byte CSPRNG AES-256-GCM nonce regenerated on every write.
    pub aes_gcm_nonce: [u8; 12],
}

impl VaultHeaderV1 {
    /// Serializes this header into its exact 64-byte wire format including `CRC32C`.
    pub fn to_bytes(&self) -> [u8; VAULT_HEADER_LEN] {
        let mut buf = [0u8; VAULT_HEADER_LEN];
        buf[0..8].copy_from_slice(&VAULT_MAGIC);
        buf[8..10].copy_from_slice(&self.format_major.to_le_bytes());
        buf[10..12].copy_from_slice(&self.format_minor.to_le_bytes());
        buf[12] = self.kdf_mode as u8;
        buf[13] = if self.zstd_compressed {
            FLAG_ZSTD_COMPRESSED
        } else {
            0
        };
        buf[16..20].copy_from_slice(&self.argon_mem_kib.to_le_bytes());
        buf[20..24].copy_from_slice(&self.argon_time.to_le_bytes());
        buf[24..28].copy_from_slice(&self.argon_lanes.to_le_bytes());
        buf[28..44].copy_from_slice(&self.kdf_salt);
        buf[44..56].copy_from_slice(&self.aes_gcm_nonce);

        let checksum = crc32c::crc32c(&buf[0..56]);
        buf[56..60].copy_from_slice(&checksum.to_le_bytes());
        // Bytes 60..64 remain 0x00000000 (RESERVED).
        buf
    }

    /// Parses and validates a 64-byte `vault.samv` header, checking magic, version, flags, and CRC32C.
    pub fn from_bytes(bytes: &[u8]) -> SamResult<Self> {
        if bytes.len() < VAULT_HEADER_LEN {
            return Err(SamError::vault_corrupted(format!(
                "Vault binary is truncated ({} bytes < 64-byte header)",
                bytes.len()
            )));
        }
        if bytes[0..8] != VAULT_MAGIC {
            return Err(SamError::vault_corrupted(
                "Vault header magic signature mismatch",
            ));
        }

        let stored_crc = read_u32_le(&bytes[56..60])?;
        let computed_crc = crc32c::crc32c(&bytes[0..56]);
        if stored_crc != computed_crc {
            return Err(SamError::vault_corrupted(
                "Vault header CRC32C checksum mismatch",
            ));
        }

        if bytes[60..64] != [0, 0, 0, 0] {
            return Err(SamError::vault_corrupted(
                "Vault header reserved bytes must be zero",
            ));
        }

        let format_major = read_u16_le(&bytes[8..10])?;
        let format_minor = read_u16_le(&bytes[10..12])?;
        if format_major != VAULT_FORMAT_MAJOR {
            return Err(SamError::vault_corrupted(format!(
                "Unsupported vault major version {format_major}"
            )));
        }

        let kdf_mode = VaultKdfMode::from_byte(bytes[12])?;
        if (bytes[13] & !FLAG_ZSTD_COMPRESSED) != 0 || bytes[14] != 0 || bytes[15] != 0 {
            return Err(SamError::vault_corrupted(
                "Vault header contains unknown flag bits",
            ));
        }

        let mut kdf_salt = [0u8; 16];
        kdf_salt.copy_from_slice(&bytes[28..44]);
        let mut aes_gcm_nonce = [0u8; 12];
        aes_gcm_nonce.copy_from_slice(&bytes[44..56]);

        Ok(Self {
            format_major,
            format_minor,
            kdf_mode,
            zstd_compressed: (bytes[13] & FLAG_ZSTD_COMPRESSED) != 0,
            argon_mem_kib: read_u32_le(&bytes[16..20])?,
            argon_time: read_u32_le(&bytes[20..24])?,
            argon_lanes: read_u32_le(&bytes[24..28])?,
            kdf_salt,
            aes_gcm_nonce,
        })
    }
}

fn read_u16_le(slice: &[u8]) -> SamResult<u16> {
    let arr: [u8; 2] = slice
        .try_into()
        .map_err(|_| SamError::vault_corrupted("Unexpected slice length while reading u16"))?;
    Ok(u16::from_le_bytes(arr))
}

fn read_u32_le(slice: &[u8]) -> SamResult<u32> {
    let arr: [u8; 4] = slice
        .try_into()
        .map_err(|_| SamError::vault_corrupted("Unexpected slice length while reading u32"))?;
    Ok(u32::from_le_bytes(arr))
}
