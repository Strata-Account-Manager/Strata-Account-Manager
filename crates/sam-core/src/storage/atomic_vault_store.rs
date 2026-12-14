//! Thread-safe atomic `vault.samv` store with backup rotation and empty-overwrite guard.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-13): Remove internal task, contract, and bug-tracking tags from module docs.
//! - 1.0.0 (2026-12-13): Initial AtomicVaultStore and VaultRepository contract.

use crate::account::AccountRecord;
use crate::error::{SamError, SamResult};
use crate::security::{Argon2AesGcmCipher, Argon2KdfParams, VaultUnlockKey};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::future::Future;
use std::io::Write;
use std::path::{Path, PathBuf};
use tokio::sync::RwLock;
use uuid::Uuid;

/// Current JSON schema version embedded inside encrypted `vault.samv` payloads.
pub const VAULT_PAYLOAD_SCHEMA_VERSION: u32 = 1;

/// Plaintext JSON envelope encrypted inside `vault.samv`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultPayloadV1 {
    /// Schema revision identifier (`1`).
    pub schema_version: u32,
    /// UTC timestamp when the vault was last persisted.
    pub saved_at_utc: DateTime<Utc>,
    /// Complete ordered list of stored accounts.
    pub accounts: Vec<AccountRecord>,
}

/// Abstract vault repository contract consumed by pipelines, tools, and UI commands.
pub trait VaultRepository: Send + Sync {
    /// Returns a snapshot of all accounts in the unlocked vault.
    fn list(&self) -> impl Future<Output = SamResult<Vec<AccountRecord>>> + Send;

    /// Fetches a single account by its persistent `account_id`.
    fn get(&self, account_id: Uuid) -> impl Future<Output = SamResult<Option<AccountRecord>>> + Send;

    /// Atomically inserts or updates an account and persists `vault.samv` to disk.
    fn upsert_atomic(&self, account: AccountRecord) -> impl Future<Output = SamResult<()>> + Send;

    /// Removes an account by `account_id` and persists the updated vault.
    fn delete_atomic(&self, account_id: Uuid) -> impl Future<Output = SamResult<bool>> + Send;

    /// Produces a freshly encrypted `.samv` binary export using `export_key`.
    fn export_encrypted(
        &self,
        export_key: &VaultUnlockKey,
        compress_zstd: bool,
    ) -> impl Future<Output = SamResult<Vec<u8>>> + Send;
}

struct VaultInner {
    accounts: Vec<AccountRecord>,
    last_backup_utc: Option<DateTime<Utc>>,
}

/// File-backed encrypted vault store protected by an async `RwLock` and crash-safe atomic writes.
pub struct AtomicVaultStore {
    vault_path: PathBuf,
    unlock_key: VaultUnlockKey,
    compress_zstd: bool,
    backup_interval_hours: i64,
    kdf_params: Argon2KdfParams,
    state: RwLock<VaultInner>,
}

impl AtomicVaultStore {
    /// Opens an existing `vault.samv` (recovering `.prev` if an interrupted rename occurred)
    /// or initializes an empty store if no vault exists on disk yet.
    pub fn open_or_create(
        vault_path: impl Into<PathBuf>,
        unlock_key: VaultUnlockKey,
        compress_zstd: bool,
        backup_interval_hours: i64,
    ) -> SamResult<Self> {
        Self::open_or_create_with_params(
            vault_path,
            unlock_key,
            compress_zstd,
            backup_interval_hours,
            Argon2KdfParams::default(),
        )
    }

    /// Opens or creates a vault with explicit Argon2id KDF parameters.
    pub fn open_or_create_with_params(
        vault_path: impl Into<PathBuf>,
        unlock_key: VaultUnlockKey,
        compress_zstd: bool,
        backup_interval_hours: i64,
        kdf_params: Argon2KdfParams,
    ) -> SamResult<Self> {
        let path = vault_path.into();
        let prev_path = sibling_path(&path, "prev");
        if !path.exists() && prev_path.exists() {
            fs::rename(&prev_path, &path)?;
        }

        let accounts = if path.exists() {
            let blob = fs::read(&path)?;
            let plain = Argon2AesGcmCipher::open(&blob, &unlock_key)?;
            let payload: VaultPayloadV1 = serde_json::from_slice(plain.as_slice())
                .map_err(|err| SamError::vault_corrupted(format!("Invalid vault JSON payload: {err}")))?;
            payload.accounts
        } else {
            Vec::new()
        };

        Ok(Self {
            vault_path: path,
            unlock_key,
            compress_zstd,
            backup_interval_hours: backup_interval_hours.max(1),
            kdf_params,
            state: RwLock::new(VaultInner {
                accounts,
                last_backup_utc: None,
            }),
        })
    }

    /// Replaces the entire account collection atomically, blocking accidental empty overwrites
    /// unless `allow_empty_clear` is explicitly set to `true`.
    pub async fn replace_all_atomic(
        &self,
        accounts: Vec<AccountRecord>,
        allow_empty_clear: bool,
    ) -> SamResult<()> {
        let mut guard = self.state.write().await;
        if accounts.is_empty() && !guard.accounts.is_empty() && !allow_empty_clear {
            return Err(SamError::vault_guard(
                "Refused to overwrite a populated vault with an empty account list without explicit confirmation",
            ));
        }

        self.persist_locked(&accounts, &mut guard.last_backup_utc)?;
        guard.accounts = accounts;
        Ok(())
    }

    /// Returns the filesystem path of the primary `vault.samv` file.
    pub fn vault_path(&self) -> &Path {
        &self.vault_path
    }

    /// Returns the filesystem path of the rotating `.samv.bak` snapshot file.
    pub fn backup_path(&self) -> PathBuf {
        sibling_path(&self.vault_path, "bak")
    }

    fn persist_locked(
        &self,
        accounts: &[AccountRecord],
        last_backup_utc: &mut Option<DateTime<Utc>>,
    ) -> SamResult<()> {
        if let Some(parent) = self.vault_path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }

        let payload = VaultPayloadV1 {
            schema_version: VAULT_PAYLOAD_SCHEMA_VERSION,
            saved_at_utc: Utc::now(),
            accounts: accounts.to_vec(),
        };
        let encoded = serde_json::to_vec(&payload)
            .map_err(|err| SamError::internal(format!("Failed to serialize vault payload: {err}")))?;

        let blob = Argon2AesGcmCipher::seal_with_params(
            &encoded,
            &self.unlock_key,
            self.compress_zstd,
            self.kdf_params,
        )?;

        let tmp_path = sibling_path(&self.vault_path, "tmp");
        let prev_path = sibling_path(&self.vault_path, "prev");
        write_and_sync(&tmp_path, &blob)?;

        // Crash-safe atomic swap that works reliably on both Windows and POSIX.
        if self.vault_path.exists() {
            if prev_path.exists() {
                fs::remove_file(&prev_path)?;
            }
            fs::rename(&self.vault_path, &prev_path)?;
            if let Err(rename_err) = fs::rename(&tmp_path, &self.vault_path) {
                let _ = fs::rename(&prev_path, &self.vault_path);
                let _ = fs::remove_file(&tmp_path);
                return Err(SamError::from(rename_err));
            }
            let _ = fs::remove_file(&prev_path);
        } else {
            fs::rename(&tmp_path, &self.vault_path)?;
        }

        // Rotate `.samv.bak` every `backup_interval_hours` whenever vault has accounts.
        let now = Utc::now();
        let should_backup = !accounts.is_empty()
            && last_backup_utc
                .is_none_or(|prev| now - prev >= Duration::hours(self.backup_interval_hours));
        if should_backup {
            let bak_tmp = sibling_path(&self.vault_path, "bak.tmp");
            let bak_path = self.backup_path();
            write_and_sync(&bak_tmp, &blob)?;
            if bak_path.exists() {
                let _ = fs::remove_file(&bak_path);
            }
            fs::rename(&bak_tmp, &bak_path)?;
            *last_backup_utc = Some(now);
        }

        Ok(())
    }
}

impl VaultRepository for AtomicVaultStore {
    async fn list(&self) -> SamResult<Vec<AccountRecord>> {
        let guard = self.state.read().await;
        Ok(guard.accounts.clone())
    }

    async fn get(&self, account_id: Uuid) -> SamResult<Option<AccountRecord>> {
        let guard = self.state.read().await;
        Ok(guard
            .accounts
            .iter()
            .find(|item| item.account_id == account_id)
            .cloned())
    }

    async fn upsert_atomic(&self, account: AccountRecord) -> SamResult<()> {
        let mut guard = self.state.write().await;
        let mut next = guard.accounts.clone();
        if let Some(existing) = next.iter_mut().find(|item| item.account_id == account.account_id) {
            *existing = account;
        } else {
            next.push(account);
        }

        self.persist_locked(&next, &mut guard.last_backup_utc)?;
        guard.accounts = next;
        Ok(())
    }

    async fn delete_atomic(&self, account_id: Uuid) -> SamResult<bool> {
        let mut guard = self.state.write().await;
        let mut next = guard.accounts.clone();
        let before = next.len();
        next.retain(|item| item.account_id != account_id);
        if next.len() == before {
            return Ok(false);
        }

        self.persist_locked(&next, &mut guard.last_backup_utc)?;
        guard.accounts = next;
        Ok(true)
    }

    async fn export_encrypted(
        &self,
        export_key: &VaultUnlockKey,
        compress_zstd: bool,
    ) -> SamResult<Vec<u8>> {
        let snapshot = self.list().await?;
        let payload = VaultPayloadV1 {
            schema_version: VAULT_PAYLOAD_SCHEMA_VERSION,
            saved_at_utc: Utc::now(),
            accounts: snapshot,
        };
        let encoded = serde_json::to_vec(&payload)
            .map_err(|err| SamError::internal(format!("Failed to serialize vault export: {err}")))?;
        Argon2AesGcmCipher::seal_with_params(&encoded, export_key, compress_zstd, self.kdf_params)
    }
}

fn sibling_path(base: &Path, suffix: &str) -> PathBuf {
    let mut os = base.as_os_str().to_os_string();
    os.push(".");
    os.push(suffix);
    PathBuf::from(os)
}

fn write_and_sync(path: &Path, bytes: &[u8]) -> SamResult<()> {
    let mut file = File::create(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::AccountLoginSource;
    use crate::security::SecretString;
    use std::sync::Arc;
    use tempfile::tempdir;
    use zeroize::Zeroizing;

    #[tokio::test]
    async fn handles_16_concurrent_tasks_backup_rotation_and_empty_guard()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let vault_path = dir.path().join("vault.samv");
        let dek = VaultUnlockKey::OsKeyringDek(Zeroizing::new([0x7Au8; 32]));
        let store = Arc::new(AtomicVaultStore::open_or_create(
            &vault_path,
            dek.clone(),
            true,
            6,
        )?);

        let mut handles = Vec::new();
        for idx in 0..16 {
            let cloned = Arc::clone(&store);
            handles.push(tokio::spawn(async move {
                let mut acc = AccountRecord::new(format!("worker_{idx}"), AccountLoginSource::Cookie);
                acc.security_token = Some(SecretString::new(format!("cookie_token_{idx}")));
                cloned.upsert_atomic(acc).await
            }));
        }
        for handle in handles {
            handle.await??;
        }

        let listed = store.list().await?;
        assert_eq!(listed.len(), 16);
        assert!(store.backup_path().exists(), "Expected rotating .samv.bak");

        // Accidental empty overwrite must be blocked.
        let blocked = store.replace_all_atomic(Vec::new(), false).await;
        assert!(blocked.is_err());
        assert_eq!(store.list().await?.len(), 16);

        // Re-opening from disk must reload all 16 records cleanly.
        let reopened = AtomicVaultStore::open_or_create(&vault_path, dek, true, 6)?;
        assert_eq!(reopened.list().await?.len(), 16);
        Ok(())
    }
}
