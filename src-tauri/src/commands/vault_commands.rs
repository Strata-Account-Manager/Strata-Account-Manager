//! Typed Tauri commands for encrypted `vault.samv` lifecycle, account CRUD, and legacy imports.
//!
//! @version 1.0.10
//! Changelog:
//! - 1.0.10 (2026-12-16): Deduplicate 12-digit browser_tracker_id on vault unlock via TrackerIdGuard and persist per-account preferred_android_package in vault_update_account_meta.
//! - 1.0.9 (2026-12-15): Silently evict orphaned cached account avatars in MediaCacheStore after vault_delete_accounts.
//! - 1.0.8 (2026-12-15): Sync pipeline HBA session hooks on unlock/bulk-import/delete and deduplicate existing accounts when bulk-importing fresh cookies.
//! - 1.0.7 (2026-12-15): Allow updating stored password and TOTP secret in vault_update_account_meta (zeroized, never logged).
//! - 1.0.6 (2026-12-15): Intercept !debugmode activemode/deactivemode lines in bulk account import so debug triggers reload cleanly and are never stored in vault.samv.
//! - 1.0.5 (2026-12-14): Trigger instant multi-device sync signals after account bulk-add, metadata edit, delete, and legacy/external imports.
//! - 1.0.4 (2026-12-14): Record deleted account tombstones in `DeviceSyncEngine` so two-way multi-device sync propagates deletions cleanly.
//! - 1.0.3 (2026-12-13): Replace deterministic path-hash DEK fallback with random 32-byte CSPRNG DEK sealed via Windows DPAPI (vault.key.dpapi).
//! - 1.0.2 (2026-12-13): Align AccountInputParser::parse_lines, LegacyRamJsonAndIniImporter::import_account_data, and ExternalJsonBundleImporter::import calls.
//! - 1.0.0 (2026-12-13): Initial vault_commands exposing secret-free AccountViewDto, bulk parser, and legacy importers.

use crate::commands::debug_sim_commands::{apply_and_persist_debug_mode, detect_debug_bulk_command};
use crate::commands::sync_runtime::trigger_sync_signal;
use crate::commands::vault_dto::{
    AccountViewDto, UpdateAccountMetaInput, VaultStatusDto, load_or_create_os_sealed_dek,
};
use crate::state::{SamAppState, SamCommandResponse};
use chrono::Utc;
use sam_core::account::{AccountInputParser, AccountLoginSource};
use sam_core::diagnostics::AuditLevel;
use sam_core::error::SamError;
use sam_core::importers::{ExternalJsonBundleImporter, LegacyRamJsonAndIniImporter};
use sam_core::launcher::TrackerIdGuard;
use sam_core::security::{SecretString, VaultUnlockKey};
use sam_core::storage::{
    AtomicVaultStore, DEFAULT_MEDIA_CACHE_MAX_BYTES, MediaCacheStore, VaultRepository,
};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, State};
use uuid::Uuid;

/// Returns whether the vault exists on disk and whether it is unlocked.
#[tauri::command]
pub async fn vault_status(state: State<'_, SamAppState>) -> Result<SamCommandResponse<VaultStatusDto>, ()> {
    let exists = state.vault_file_path().is_file();
    let unlocked_store = state.vault.read().await.clone();
    let (unlocked, account_count) = match unlocked_store {
        Some(store) => (true, store.list().await.map(|v| v.len()).unwrap_or(0)),
        None => (false, 0),
    };
    Ok(SamCommandResponse::success(VaultStatusDto {
        vault_exists: exists,
        unlocked,
        account_count,
    }))
}

/// Unlocks an existing `vault.samv` or creates a fresh one using Master Password (Argon2id)
/// or a random 32-byte CSPRNG DEK sealed via Windows DPAPI (`CurrentUser` scope).
#[tauri::command]
pub async fn vault_unlock_or_create(
    state: State<'_, SamAppState>,
    master_password: Option<String>,
) -> Result<SamCommandResponse<VaultStatusDto>, ()> {
    let key = match master_password.filter(|p| !p.trim().is_empty()) {
        Some(pw) => VaultUnlockKey::MasterPassword(SecretString::new(pw)),
        None => match load_or_create_os_sealed_dek(&state.data_dir) {
            Ok(dek) => VaultUnlockKey::OsKeyringDek(dek),
            Err(err) => return Ok(SamCommandResponse::failure(err)),
        },
    };

    let res = AtomicVaultStore::open_or_create(state.vault_file_path(), key, true, 6);
    match res {
        Ok(store) => {
            let mut records = store.list().await.unwrap_or_default();
            for rid in TrackerIdGuard::ensure_unique_tracker_ids(&mut records) {
                if let Some(fixed) = records.iter().find(|r| r.account_id == rid) {
                    let _ = store.upsert_atomic(fixed.clone()).await;
                }
            }
            let count = records.len();
            state.pipeline.session_hooks().sync_from_accounts(&records);
            *state.vault.write().await = Some(Arc::new(store));
            state.record_audit(AuditLevel::Info, "vault", &format!("Vault unlocked with {count} account(s)")).await;
            Ok(SamCommandResponse::success(VaultStatusDto { vault_exists: true, unlocked: true, account_count: count }))
        }
        Err(err) => Ok(SamCommandResponse::failure(err)),
    }
}

/// Lists all accounts as secret-free `AccountViewDto` projections.
#[tauri::command]
pub async fn vault_list_accounts(
    state: State<'_, SamAppState>,
) -> Result<SamCommandResponse<Vec<AccountViewDto>>, ()> {
    let store = match state.require_vault().await {
        Ok(s) => s,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    match store.list().await {
        Ok(records) => {
            let views = records.iter().map(AccountViewDto::from).collect();
            Ok(SamCommandResponse::success(views))
        }
        Err(err) => Ok(SamCommandResponse::failure(err)),
    }
}

/// Parses multi-line account text (`user:pass`, `user:pass:totp`, cookie, `user:cookie`) and saves to vault.
#[tauri::command]
pub async fn vault_add_accounts_bulk(
    app: AppHandle,
    state: State<'_, SamAppState>,
    raw_lines: String,
    default_group: Option<String>,
) -> Result<SamCommandResponse<usize>, ()> {
    if let Some(enable_debug) = detect_debug_bulk_command(&raw_lines) {
        let msg = if enable_debug {
            "Activated SAM Debug Lab Mode via bulk account trigger"
        } else {
            "Deactivated SAM Debug Lab Mode via bulk account trigger"
        };
        apply_and_persist_debug_mode(Some(&app), &state, enable_debug, msg, true).await;
        return Ok(SamCommandResponse::success(0));
    }
    let store = match state.require_vault().await { Ok(s) => s, Err(err) => return Ok(SamCommandResponse::failure(err)) };
    let parsed = AccountInputParser::parse_lines(&raw_lines);
    let existing = store.list().await.unwrap_or_default();
    let mut added = 0usize;
    for mut rec in parsed.records {
        if let Some(ref grp) = default_group && !grp.trim().is_empty() { rec.group = grp.trim().to_owned(); }
        if !rec.username.is_empty()
            && let Some(mut matched) = existing.iter().find(|a| a.username.eq_ignore_ascii_case(&rec.username)).cloned()
        {
            if let Some(ck) = rec.security_token { matched.apply_fresh_cookie(ck, None, &[], None); matched.hba_private_key_pkcs8 = None; }
            if rec.password.is_some() { matched.password = rec.password; matched.login_source = AccountLoginSource::UserPass; }
            if rec.totp_secret.is_some() { matched.totp_secret = rec.totp_secret; }
            state.pipeline.session_hooks().register_account(&matched);
            if let Err(err) = store.upsert_atomic(matched).await { return Ok(SamCommandResponse::failure(err)); }
        } else {
            if rec.security_token.is_some() {
                rec.cookie_updated_utc = Some(Utc::now());
                rec.last_used_utc = Some(Utc::now());
            }
            if let Err(err) = store.upsert_atomic(rec).await { return Ok(SamCommandResponse::failure(err)); }
        }
        added += 1;
    }
    state.record_audit(AuditLevel::Info, "vault", &format!("Imported {added} account(s) via multi-format parser")).await;
    if added > 0 { trigger_sync_signal(app, &state, "accounts_added"); }
    Ok(SamCommandResponse::success(added))
}

/// Updates non-secret account metadata (alias, note, group, saved place/job, refresh opt-out).
#[tauri::command]
pub async fn vault_update_account_meta(
    app: AppHandle,
    state: State<'_, SamAppState>,
    input: UpdateAccountMetaInput,
) -> Result<SamCommandResponse<AccountViewDto>, ()> {
    let store = match state.require_vault().await { Ok(s) => s, Err(err) => return Ok(SamCommandResponse::failure(err)) };
    let mut rec = match store.get(input.account_id).await {
        Ok(Some(r)) => r,
        Ok(None) => return Ok(SamCommandResponse::failure(SamError::invalid_input("Account not found"))),
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    if let Some(alias) = input.alias { rec.alias = alias.chars().take(50).collect(); }
    if let Some(desc) = input.description { rec.description = desc.chars().take(5_000).collect(); }
    if let Some(group) = input.group { rec.group = group; }
    if let Some(no_refresh) = input.no_cookie_refresh { rec.no_cookie_refresh = no_refresh; }
    if let Some(place_id) = input.saved_place_id { rec.saved_place_id = if place_id == 0 { None } else { Some(place_id) }; }
    if let Some(job_id) = input.saved_job_id {
        let trimmed = job_id.trim();
        rec.saved_job_id = if trimmed.is_empty() { None } else { Some(trimmed.to_owned()) };
    }
    if let Some(pkg) = input.preferred_android_package {
        let trimmed = pkg.trim();
        rec.preferred_android_package = if trimmed.is_empty() { None } else { Some(trimmed.chars().take(128).collect()) };
    }
    if let Some(new_pw) = input.password
        && !new_pw.is_empty()
    {
        rec.password = Some(SecretString::new(new_pw));
        rec.login_source = AccountLoginSource::UserPass;
    }
    if let Some(new_totp) = input.totp_secret {
        let trimmed = new_totp.trim();
        rec.totp_secret = if trimmed.is_empty() {
            None
        } else {
            Some(SecretString::new(trimmed))
        };
    }
    rec.last_checked_utc = Some(Utc::now());
    let dto = AccountViewDto::from(&rec);
    match store.upsert_atomic(rec).await {
        Ok(()) => { trigger_sync_signal(app, &state, "account_updated"); Ok(SamCommandResponse::success(dto)) }
        Err(err) => Ok(SamCommandResponse::failure(err)),
    }
}

/// Deletes accounts by UUID from the encrypted vault.
#[tauri::command]
pub async fn vault_delete_accounts(
    app: AppHandle,
    state: State<'_, SamAppState>,
    account_ids: Vec<Uuid>,
) -> Result<SamCommandResponse<usize>, ()> {
    let store = match state.require_vault().await { Ok(s) => s, Err(err) => return Ok(SamCommandResponse::failure(err)) };
    let mut deleted_ids = Vec::new();
    for id in account_ids {
        match store.delete_atomic(id).await {
            Ok(true) => {
                state.pipeline.session_hooks().remove_account(id);
                deleted_ids.push(id);
            }
            Ok(false) => {}
            Err(err) => return Ok(SamCommandResponse::failure(err)),
        }
    }
    let _ = state.device_sync.record_tombstones(&deleted_ids);
    if !deleted_ids.is_empty() {
        if let Ok(remaining) = store.list().await {
            let active_keys: HashSet<String> = remaining
                .into_iter()
                .filter_map(|a| a.user_id)
                .filter(|uid| *uid > 0)
                .map(|uid| format!("u_{uid}"))
                .collect();
            let avatar_cache = MediaCacheStore::new(state.data_dir.join("cache").join("avatars"));
            let _ = avatar_cache.evict_stale_and_unreferenced(
                Some(&active_keys),
                86_400,
                DEFAULT_MEDIA_CACHE_MAX_BYTES,
            );
        }
        trigger_sync_signal(app, &state, "accounts_deleted");
    }
    Ok(SamCommandResponse::success(deleted_ids.len()))
}

/// Imports a legacy `AccountData.json` (Password, DPAPI on Windows, or Plain) into `SAM` vault.
#[tauri::command]
pub async fn vault_import_legacy_ram(
    app: AppHandle,
    state: State<'_, SamAppState>,
    account_data_path: String,
    password: Option<String>,
) -> Result<SamCommandResponse<usize>, ()> {
    let store = match state.require_vault().await { Ok(s) => s, Err(err) => return Ok(SamCommandResponse::failure(err)) };
    let raw_bytes = match std::fs::read(PathBuf::from(account_data_path)) { Ok(b) => b, Err(err) => return Ok(SamCommandResponse::failure(SamError::from(err))) };
    let pw_secret = password.filter(|p| !p.is_empty()).map(SecretString::new);
    #[cfg(target_os = "windows")]
    let dpapi_cb = |blob: &[u8], entropy: &[u8]| sam_platform_windows::WindowsDpapiProtector::unprotect(blob, Some(entropy));
    #[cfg(target_os = "windows")]
    let dpapi_fn: Option<sam_core::importers::DpapiUnprotectFn<'_>> = Some(&dpapi_cb);
    #[cfg(not(target_os = "windows"))]
    let dpapi_fn: Option<sam_core::importers::DpapiUnprotectFn<'_>> = None;

    let imported = match LegacyRamJsonAndIniImporter::import_account_data(&raw_bytes, pw_secret.as_ref(), dpapi_fn) {
        Ok(bundle) => bundle,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let count = imported.accounts.len();
    for rec in imported.accounts {
        if let Err(err) = store.upsert_atomic(rec).await { return Ok(SamCommandResponse::failure(err)); }
    }
    state.record_audit(AuditLevel::Info, "importer", &format!("Imported {count} legacy account(s)")).await;
    if count > 0 { trigger_sync_signal(app, &state, "legacy_import"); }
    Ok(SamCommandResponse::success(count))
}

/// Imports an external JSON bundle (`accounts.json` + optional `proxies.json`).
#[tauri::command]
pub async fn vault_import_external_bundle(
    app: AppHandle,
    state: State<'_, SamAppState>,
    accounts_json_path: String,
    proxies_json_path: Option<String>,
) -> Result<SamCommandResponse<(usize, usize)>, ()> {
    let store = match state.require_vault().await { Ok(s) => s, Err(err) => return Ok(SamCommandResponse::failure(err)) };
    let acc_raw = match std::fs::read_to_string(&accounts_json_path) { Ok(s) => s, Err(err) => return Ok(SamCommandResponse::failure(SamError::from(err))) };
    let prox_raw = match proxies_json_path.filter(|p| !p.trim().is_empty()) {
        Some(p) => match std::fs::read_to_string(&p) { Ok(s) => Some(s), Err(err) => return Ok(SamCommandResponse::failure(SamError::from(err))) },
        None => None,
    };
    let result = match ExternalJsonBundleImporter::import(Some(&acc_raw), prox_raw.as_deref()) { Ok(r) => r, Err(err) => return Ok(SamCommandResponse::failure(err)) };
    let acc_count = result.accounts.len();
    for rec in result.accounts {
        if let Err(err) = store.upsert_atomic(rec).await { return Ok(SamCommandResponse::failure(err)); }
    }
    let prox_count = result.proxies.len();
    if prox_count > 0 {
        let mut proxies = state.proxies.write().await;
        for entry in result.proxies { proxies.push(sam_core::proxy::ProxyProfile::from(entry)); }
    }
    if acc_count > 0 { trigger_sync_signal(app, &state, "bundle_import"); }
    Ok(SamCommandResponse::success((acc_count, prox_count)))
}
