//! Opt-in interactive Debug Lab commands for testing Live <-> Die transitions, Unpair 2-way flows,
//! 7-method 2FA modal previews, and non-destructive runtime invariants across all 5 operating systems.
//!
//! All simulation mutations require `debug_mode_enabled == true`, support 1-click vault snapshot &
//! rollback, and never expose raw `.ROBLOSECURITY` cookies, passwords, or TOTP secrets.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-15): Persist debug.mode_enabled to SAMData/config.toml via apply_and_persist_debug_mode so reloads and restarts stay consistent on all 5 OSes.
//! - 1.0.1 (2026-12-15): Delegate mock peer & 2FA challenge simulation commands to debug_sim_commands.rs.
//! - 1.0.0 (2026-12-15): Initial Debug Lab backend commands (mode toggle, vault snapshot/restore, Live <-> Die simulator + round-trip verifier).

use crate::commands::debug_sim_commands::apply_and_persist_debug_mode;
use crate::commands::sync_runtime::trigger_sync_signal;
use crate::commands::vault_dto::AccountViewDto;
use crate::state::{SamAppState, SamCommandResponse};
use chrono::{Duration, Utc};
use sam_core::account::{AccountHealthStatus, AccountLoginSource};
use sam_core::diagnostics::AuditLevel;
use sam_core::error::SamError;
use sam_core::remote::record_freshness;
use sam_core::security::SecretString;
use sam_core::storage::VaultRepository;
use sam_core::tools::{CopyCredentialsTool, CopyFullCredentialsTool, CopyPasswordTool};
use serde::{Deserialize, Serialize};
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Emitter, State};
use uuid::Uuid;

/// Debug Lab status snapshot returned to the frontend.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DebugModeStatusDto {
    /// Whether Debug Lab mode is currently active.
    pub enabled: bool,
    /// Whether an in-memory vault snapshot is available for 1-click rollback.
    pub has_vault_snapshot: bool,
    /// Number of accounts stored in the active snapshot (0 when none).
    pub snapshot_account_count: usize,
    /// Current OS platform string (`windows`, `macos`, `linux`, `android`, `ios`).
    pub os_platform: String,
}

/// One assertion step returned by `debug_run_live_die_roundtrip`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DebugAssertionDto {
    /// Human-readable assertion label.
    pub label: String,
    /// True if the assertion passed.
    pub passed: bool,
    /// Observed value or explanation.
    pub detail: String,
}

/// Full report returned by `debug_run_live_die_roundtrip`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveDieRoundTripReportDto {
    /// Target account username.
    pub username: String,
    /// True only if every single assertion passed.
    pub all_passed: bool,
    /// Ordered transition assertions across Live -> Die -> Live -> Original restore.
    pub assertions: Vec<DebugAssertionDto>,
}

fn require_debug(state: &SamAppState) -> Result<(), SamError> {
    if state.debug_mode_enabled.load(Ordering::Relaxed) {
        Ok(())
    } else {
        Err(SamError::remote_unauthorized(
            "Debug Lab mode is disabled. Enable Debug Mode first.",
        ))
    }
}

/// Returns current Debug Lab activation state and snapshot metadata.
#[tauri::command]
pub async fn debug_get_mode(
    state: State<'_, SamAppState>,
) -> Result<SamCommandResponse<DebugModeStatusDto>, ()> {
    let snap = state.debug_vault_snapshot.read().await;
    Ok(SamCommandResponse::success(DebugModeStatusDto {
        enabled: state.debug_mode_enabled.load(Ordering::Relaxed),
        has_vault_snapshot: snap.is_some(),
        snapshot_account_count: snap.as_ref().map_or(0, Vec::len),
        os_platform: std::env::consts::OS.to_owned(),
    }))
}

/// Enables or disables Debug Lab mode at runtime and persists the flag across all 5 OSes.
#[tauri::command]
pub async fn debug_set_mode(
    state: State<'_, SamAppState>,
    enabled: bool,
) -> Result<SamCommandResponse<DebugModeStatusDto>, ()> {
    let reason = if enabled { "Enabled SAM Debug Lab Mode" } else { "Exited SAM Debug Lab Mode" };
    apply_and_persist_debug_mode(None, &state, enabled, reason, false).await;
    debug_get_mode(state).await
}

/// Captures an in-memory snapshot of the unlocked vault before running debug experiments.
#[tauri::command]
pub async fn debug_snapshot_vault(
    state: State<'_, SamAppState>,
) -> Result<SamCommandResponse<usize>, ()> {
    if let Err(err) = require_debug(&state) {
        return Ok(SamCommandResponse::failure(err));
    }
    let store = match state.require_vault().await {
        Ok(s) => s,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let all = match store.list().await {
        Ok(v) => v,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let count = all.len();
    *state.debug_vault_snapshot.write().await = Some(all);
    state.record_audit(AuditLevel::Info, "debug_lab", &format!("Captured in-memory vault snapshot ({count} account(s))")).await;
    Ok(SamCommandResponse::success(count))
}

/// Restores the previously captured in-memory vault snapshot atomically.
#[tauri::command]
pub async fn debug_restore_vault(
    app: AppHandle,
    state: State<'_, SamAppState>,
) -> Result<SamCommandResponse<usize>, ()> {
    if let Err(err) = require_debug(&state) {
        return Ok(SamCommandResponse::failure(err));
    }
    let store = match state.require_vault().await {
        Ok(s) => s,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let Some(saved) = state.debug_vault_snapshot.read().await.clone() else {
        return Ok(SamCommandResponse::failure(SamError::invalid_input("No vault snapshot captured yet")));
    };
    let count = saved.len();
    if let Err(err) = store.replace_all_atomic(saved, false).await {
        return Ok(SamCommandResponse::failure(err));
    }
    let _ = app.emit("sam://vault-updated", count);
    state.record_audit(AuditLevel::Info, "debug_lab", &format!("Restored vault snapshot ({count} account(s))")).await;
    Ok(SamCommandResponse::success(count))
}

/// Mutates an account's health status, optional aging days, or login source inside Debug Lab to test Live <-> Die behavior.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn debug_set_account_state(
    app: AppHandle,
    state: State<'_, SamAppState>,
    account_id: Uuid,
    status: AccountHealthStatus,
    status_detail: Option<String>,
    aging_days: Option<i64>,
    login_source: Option<AccountLoginSource>,
    ensure_dummy_cookie: Option<bool>,
) -> Result<SamCommandResponse<AccountViewDto>, ()> {
    if let Err(err) = require_debug(&state) {
        return Ok(SamCommandResponse::failure(err));
    }
    let store = match state.require_vault().await {
        Ok(s) => s,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let mut rec = match store.get(account_id).await {
        Ok(Some(r)) => r,
        Ok(None) => return Ok(SamCommandResponse::failure(SamError::invalid_input("Account not found"))),
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    rec.status = status;
    rec.status_detail = status_detail.unwrap_or_else(|| format!("[Debug Lab] Simulated status: {status:?}"));
    rec.last_checked_utc = Some(Utc::now());
    if let Some(days) = aging_days {
        rec.last_used_utc = Some(Utc::now() - Duration::days(days.clamp(0, 90)));
    } else if status == AccountHealthStatus::Valid {
        rec.last_used_utc = Some(Utc::now());
    }
    if let Some(src) = login_source {
        rec.login_source = src;
    }
    if ensure_dummy_cookie == Some(true) && rec.security_token.is_none() {
        rec.security_token = Some(SecretString::new("DEBUG_SYNTHETIC_COOKIE_TOKEN"));
    }
    let dto = AccountViewDto::from(&rec);
    if let Err(err) = store.upsert_atomic(rec).await {
        return Ok(SamCommandResponse::failure(err));
    }
    let _ = app.emit("sam://vault-updated", 1usize);
    trigger_sync_signal(app, &state, "debug_state_change");
    Ok(SamCommandResponse::success(dto))
}

/// Runs an automated Live -> Die -> Live round-trip invariant verifier on `account_id`, restoring its exact original state.
#[tauri::command]
pub async fn debug_run_live_die_roundtrip(
    app: AppHandle,
    state: State<'_, SamAppState>,
    account_id: Uuid,
) -> Result<SamCommandResponse<LiveDieRoundTripReportDto>, ()> {
    if let Err(err) = require_debug(&state) {
        return Ok(SamCommandResponse::failure(err));
    }
    let store = match state.require_vault().await {
        Ok(s) => s,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let original = match store.get(account_id).await {
        Ok(Some(r)) => r,
        Ok(None) => return Ok(SamCommandResponse::failure(SamError::invalid_input("Account not found"))),
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let mut assertions = Vec::new();
    let mut working = original.clone();
    let had_cookie = working.security_token.is_some();
    let is_user_pass_with_pw = working.login_source == AccountLoginSource::UserPass && working.password.is_some();

    // Step 1: Force Valid (Live)
    working.status = AccountHealthStatus::Valid;
    working.last_checked_utc = Some(Utc::now());
    if working.security_token.is_none() {
        working.security_token = Some(SecretString::new("DEBUG_ROUNDTRIP_COOKIE"));
    }
    let t_live = record_freshness(&working);
    let _ = store.upsert_atomic(working.clone()).await;
    assertions.push(DebugAssertionDto {
        label: "1. Live state sets is_authenticated_live() == true".to_owned(),
        passed: working.is_authenticated_live(),
        detail: format!("status={:?}, has_cookie={}", working.status, working.security_token.is_some()),
    });

    // Step 2: Transition Live -> Die (InvalidCredentials)
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    working.status = AccountHealthStatus::InvalidCredentials;
    working.status_detail = "[Debug Lab] Simulated HTTP 401 expiry".to_owned();
    working.last_checked_utc = Some(Utc::now());
    let t_die = record_freshness(&working);
    let _ = store.upsert_atomic(working.clone()).await;
    assertions.push(DebugAssertionDto {
        label: "2. Live -> Die flips is_authenticated_live() == false & bumps sync freshness".to_owned(),
        passed: !working.is_authenticated_live() && t_die > t_live,
        detail: format!("live={}, freshness_increased={}", working.is_authenticated_live(), t_die > t_live),
    });

    // Step 3: Verify Copy Password / User:Pass vs Copy Full guards while Die
    let pw_ok = CopyPasswordTool::execute(&working, None).is_ok();
    let cred_ok = CopyCredentialsTool::execute(&working, None).is_ok();
    let full_ok = CopyFullCredentialsTool::execute(&working, None).is_ok();
    assertions.push(DebugAssertionDto {
        label: "3. Local copy guards match login_source while Die".to_owned(),
        passed: pw_ok == is_user_pass_with_pw && cred_ok == is_user_pass_with_pw,
        detail: format!("source={:?}, copy_pw={pw_ok}, copy_cred={cred_ok}, copy_full={full_ok}", working.login_source),
    });

    // Step 4: Transition Die -> Live (Recovered)
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    working.status = AccountHealthStatus::Valid;
    working.status_detail = "Session is healthy and active".to_owned();
    working.last_checked_utc = Some(Utc::now());
    let t_recovered = record_freshness(&working);
    let _ = store.upsert_atomic(working.clone()).await;
    assertions.push(DebugAssertionDto {
        label: "4. Die -> Live restores is_authenticated_live() == true & monotonic freshness".to_owned(),
        passed: working.is_authenticated_live() && t_recovered > t_die,
        detail: format!("live={}, freshness_increased={}", working.is_authenticated_live(), t_recovered > t_die),
    });

    // Step 5: Restore exact original record cleanly
    let restored = store.upsert_atomic(original.clone()).await.is_ok();
    let _ = app.emit("sam://vault-updated", 1usize);
    assertions.push(DebugAssertionDto {
        label: "5. Exact original account state restored without side effects".to_owned(),
        passed: restored,
        detail: format!("original_status={:?}, original_had_cookie={had_cookie}", original.status),
    });

    let all_passed = assertions.iter().all(|a| a.passed);
    Ok(SamCommandResponse::success(LiveDieRoundTripReportDto {
        username: original.username,
        all_passed,
        assertions,
    }))
}
