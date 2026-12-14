//! Atomic vault storage module exports.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-13): Remove internal contract tag from module docs.
//! - 1.0.0 (2026-12-13): Re-export AtomicVaultStore, VaultPayloadV1, and VaultRepository.

mod atomic_vault_store;

pub use atomic_vault_store::{
    AtomicVaultStore, VAULT_PAYLOAD_SCHEMA_VERSION, VaultPayloadV1, VaultRepository,
};
