//! Security, zeroization, redaction, HBA keypairs, and `vault.samv` cryptography exports.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-15): Export HbaKeyPair and HbaJwkExport for ECDSA P-256 Hardware-Backed Authentication.
//! - 1.0.0 (2026-12-13): Re-export SecretString, SensitiveDataRedactor, VaultHeaderV1, and Argon2AesGcmCipher.

mod argon2_aes_gcm;
mod hba_keypair;
mod secret_string;
mod sensitive_redactor;
mod vault_header;

pub use argon2_aes_gcm::{
    Argon2AesGcmCipher, Argon2KdfParams, DEFAULT_ARGON_LANES, DEFAULT_ARGON_MEM_KIB,
    DEFAULT_ARGON_TIME, VaultUnlockKey,
};
pub use hba_keypair::{HbaJwkExport, HbaKeyPair};
pub(crate) use secret_string::vault_secret_serde;
pub use secret_string::{REDACTED_PLACEHOLDER, SecretString};
pub use sensitive_redactor::SensitiveDataRedactor;
pub use vault_header::{
    FLAG_ZSTD_COMPRESSED, VAULT_FORMAT_MAJOR, VAULT_FORMAT_MINOR, VAULT_HEADER_LEN, VAULT_MAGIC,
    VaultHeaderV1, VaultKdfMode,
};
