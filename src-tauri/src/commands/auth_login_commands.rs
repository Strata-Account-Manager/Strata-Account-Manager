//! Typed Tauri commands for direct credential login, cookie sign-in, and external Chromium + CRX sync.
//!
//! @version 1.0.7
//! Changelog:
//! - 1.0.7 (2026-12-15): Use shared sanitize_roblosecurity_cookie, deduplicate existing vault accounts on cookie/password login, stamp cookie_updated_utc + last_used_utc + session_ip_country, pass apis_url for HBA SAI login, and register accounts in pipeline session hooks.
//! - 1.0.6 (2026-12-15): Compact config URL lookup and login challenge queue handoff to stay cleanly under 300 lines.
//! - 1.0.5 (2026-12-15): Queue real 2SV challenges from direct credential login with their pinned live session and clear non-2SV signals cleanly so UI offers 1-click Open Browser recovery.
//! - 1.0.4 (2026-12-15): Intercept !debugmode activemode/deactivemode credential trigger before vault or Roblox API access and emit sam://debug-mode-reload across all 5 OSes.
//! - 1.0.3 (2026-12-14): Trigger instant multi-device sync signal after successful credential or cookie sign-in.
//! - 1.0.2 (2026-12-14): Block launching external Chromium on existing unauthenticated/error vault accounts.
//! - 1.0.1 (2026-12-13): Align SessionAuthenticator cookie verification call with verify_or_relogin.
//! - 1.0.0 (2026-12-13): Initial auth_login_commands wiring SessionAuthenticator, ExternalChromiumLauncher, and CrxExtensionUnpacker.

use crate::browser::{CrxExtensionUnpacker, ExternalBrowserLaunchOptions, ExternalChromiumLauncher};
use crate::commands::challenge_commands::capture_pending_challenge_if_any;
use crate::commands::debug_sim_commands::{apply_and_persist_debug_mode, detect_debug_credential_command};
use crate::commands::sync_runtime::trigger_sync_signal;
use crate::commands::tool_executor::ToolEndpoints;
use crate::commands::vault_dto::AccountViewDto;
use crate::state::{SamAppState, SamCommandResponse};
use sam_core::account::{AccountHealthStatus, AccountLoginSource, AccountRecord, sanitize_roblosecurity_cookie};
use sam_core::diagnostics::AuditLevel;
use sam_core::error::SamError;
use sam_core::region::{ContinueAnywayOnceToken, ProbeTransport};
use sam_core::roblox_api::auth::SessionAuthenticator;
use sam_core::roblox_api::pipeline::ChallengeKind;
use sam_core::security::SecretString;
use sam_core::storage::VaultRepository;
use sam_core::tools::ToolOutcome;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::PathBuf;
use tauri::{AppHandle, Emitter, State};
use uuid::Uuid;

/// Outcome of a direct Username+Password or Cookie sign-in flow.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DirectSignInResultDto {
    /// Saved secret-free account projection.
    pub account: AccountViewDto,
    /// Verified health status label.
    pub detail: String,
}

/// Signs in directly using `username`, `password`, and optional 2FA `totp_secret` (`AccountLoginSource::UserPass`).
/// Enforces `VietnamLoginGuard` and `ProxyRouter` via `RobloxHttpPipeline`.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn auth_login_credentials(
    app: AppHandle,
    state: State<'_, SamAppState>,
    username: String,
    password: String,
    totp_secret: Option<String>,
    group: Option<String>,
    save_password: Option<bool>,
    override_token_id: Option<Uuid>,
) -> Result<SamCommandResponse<DirectSignInResultDto>, ()> {
    if let Some(enable_debug) = detect_debug_credential_command(&username, &password) {
        let msg = if enable_debug {
            "Activated SAM Debug Lab Mode via credential trigger"
        } else {
            "Deactivated SAM Debug Lab Mode via credential trigger"
        };
        apply_and_persist_debug_mode(Some(&app), &state, enable_debug, msg, true).await;
        return Ok(SamCommandResponse::failure(SamError::invalid_input(msg)));
    }
    let store = match state.require_vault().await {
        Ok(s) => s,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    if username.trim().is_empty() || password.is_empty() {
        return Ok(SamCommandResponse::failure(SamError::invalid_input(
            "Username and password are required",
        )));
    }

    let (auth_url, users_url, apis_url) = {
        let cfg = state.config.read().await;
        (
            cfg.get_str("roblox.auth_base_url").unwrap_or("https://auth.roblox.com").to_owned(),
            cfg.get_str("roblox.users_base_url").unwrap_or("https://users.roblox.com").to_owned(),
            cfg.get_str("roblox.apis_base_url").unwrap_or("https://apis.roblox.com").to_owned(),
        )
    };
    let mut rec = AccountRecord::new(username.trim(), AccountLoginSource::UserPass);
    rec.password = Some(SecretString::new(password));
    if let Some(totp) = totp_secret.filter(|t| !t.trim().is_empty()) { rec.totp_secret = Some(SecretString::new(totp.trim())); }
    if let Some(grp) = group.filter(|g| !g.trim().is_empty()) { rec.group = grp.trim().to_owned(); }

    let authenticator = SessionAuthenticator::new(auth_url, users_url).with_apis_base_url(apis_url);
    let token = override_token_id.map(|token_id| ContinueAnywayOnceToken { token_id });
    let report = match authenticator.login_with_password(&state.pipeline, &mut rec, token).await {
        Ok(r) => r,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    if !save_password.unwrap_or(true) { rec.password = None; }
    if rec.status == AccountHealthStatus::Valid {
        rec.session_ip_country = state.vietnam_guard.current_country_code(&ProbeTransport::Direct).await;
    }
    state.pipeline.session_hooks().register_account(&rec);

    let dto = AccountViewDto::from(&rec);
    if let Err(err) = store.upsert_atomic(rec.clone()).await { return Ok(SamCommandResponse::failure(err)); }

    if report.status == AccountHealthStatus::CaptchaRequired {
        let ep = { let cfg = state.config.read().await; ToolEndpoints::from_config(&cfg) };
        let queued = capture_pending_challenge_if_any(
            "check_live",
            &state.pipeline,
            &ep,
            &rec,
            &json!({}),
            &state.pending_challenges,
            ToolOutcome::InteractiveChallengeRequired {
                reason: report.detail.clone(),
                fallback_url: Some("https://www.roblox.com/login".to_owned()),
            },
        )
        .await;
        let is_real_2sv = state.pending_challenges.read().await.last()
            .is_some_and(|e| e.account_id == rec.account_id && e.signal.kind == ChallengeKind::TwoStepVerification);
        if is_real_2sv && matches!(queued, ToolOutcome::InteractiveChallengeRequired { .. }) {
            let _ = app.emit("sam://challenge-queue-updated", ());
        } else {
            state.pending_challenges.write().await.retain(|e| e.account_id != rec.account_id);
        }
    }

    state.record_audit(AuditLevel::Info, "auth", &format!("Credential sign-in completed for @{} ({})", dto.username, report.detail)).await;
    trigger_sync_signal(app, &state, "credential_login");
    Ok(SamCommandResponse::success(DirectSignInResultDto { account: dto, detail: report.detail }))
}

/// Validates a raw `.ROBLOSECURITY` cookie, resolves the Roblox profile & ban status, and saves to vault.
#[tauri::command]
pub async fn auth_login_cookie(
    app: AppHandle,
    state: State<'_, SamAppState>,
    cookie: String,
    group: Option<String>,
    alias: Option<String>,
    override_token_id: Option<Uuid>,
) -> Result<SamCommandResponse<DirectSignInResultDto>, ()> {
    let store = match state.require_vault().await {
        Ok(s) => s,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let Some(trimmed) = sanitize_roblosecurity_cookie(&cookie) else {
        return Ok(SamCommandResponse::failure(SamError::invalid_input(
            "Provide a valid .ROBLOSECURITY cookie value",
        )));
    };

    let (auth_url, users_url) = {
        let cfg = state.config.read().await;
        (
            cfg.get_str("roblox.auth_base_url").unwrap_or("https://auth.roblox.com").to_owned(),
            cfg.get_str("roblox.users_base_url").unwrap_or("https://users.roblox.com").to_owned(),
        )
    };

    let ip_country = state.vietnam_guard.current_country_code(&ProbeTransport::Direct).await;
    let mut rec = AccountRecord::new(String::new(), AccountLoginSource::Cookie);
    rec.apply_fresh_cookie(SecretString::new(trimmed), None, &[], ip_country);
    if let Some(grp) = group.filter(|g| !g.trim().is_empty()) { rec.group = grp.trim().to_owned(); }
    if let Some(al) = alias.filter(|a| !a.trim().is_empty()) { rec.alias = al.chars().take(50).collect(); }

    let authenticator = SessionAuthenticator::new(auth_url, users_url);
    let token = override_token_id.map(|token_id| ContinueAnywayOnceToken { token_id });
    let report = match authenticator.verify_or_relogin(&state.pipeline, &mut rec, false, token).await {
        Ok(r) => r,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    if let Ok(all) = store.list().await
        && let Some(mut matched) = all.into_iter().find(|a| {
            (rec.user_id.is_some() && a.user_id == rec.user_id)
                || (!rec.username.is_empty() && a.username.eq_ignore_ascii_case(&rec.username))
        })
    {
        matched.security_token = rec.security_token.clone();
        matched.hba_private_key_pkcs8 = None; // Freshly pasted external cookie is unbound until re-bound.
        matched.session_ip_country = rec.session_ip_country.clone().or(matched.session_ip_country);
        matched.cookie_updated_utc = rec.cookie_updated_utc;
        matched.last_used_utc = rec.last_used_utc;
        matched.last_checked_utc = rec.last_checked_utc;
        matched.status = rec.status;
        matched.status_detail = rec.status_detail.clone();
        matched.user_id = rec.user_id.or(matched.user_id);
        if !rec.username.is_empty() { matched.username = rec.username.clone(); }
        if rec.display_name.is_some() { matched.display_name = rec.display_name.clone(); }
        rec = matched;
    }
    state.pipeline.session_hooks().register_account(&rec);

    let dto = AccountViewDto::from(&rec);
    if let Err(err) = store.upsert_atomic(rec).await {
        return Ok(SamCommandResponse::failure(err));
    }

    state.record_audit(AuditLevel::Info, "auth", &format!("Cookie sign-in verified for @{} ({})", dto.username, report.detail)).await;
    trigger_sync_signal(app, &state, "cookie_login");
    Ok(SamCommandResponse::success(DirectSignInResultDto {
        account: dto,
        detail: report.detail,
    }))
}

/// Launches an external Chromium browser (Chrome/Edge/Brave) with isolated `--user-data-dir`
/// and synchronized CRX2/CRX3/ZIP extensions from `SAMData/Extensions/`.
#[tauri::command]
pub async fn auth_launch_external_chromium(
    state: State<'_, SamAppState>,
    account_id: Uuid,
    browser_exe: Option<String>,
    start_url: Option<String>,
) -> Result<SamCommandResponse<u32>, ()> {
    if let Ok(store) = state.require_vault().await
        && let Ok(Some(rec)) = store.get(account_id).await
        && let Err(err) = rec.require_authenticated_live("External Browser")
    {
        return Ok(SamCommandResponse::failure(err));
    }
    let exe_path = match browser_exe
        .filter(|p| !p.trim().is_empty())
        .map(PathBuf::from)
        .or_else(|| ExternalChromiumLauncher::discover_browsers().into_iter().next())
    {
        Some(p) => p,
        None => {
            return Ok(SamCommandResponse::failure(SamError::process_launch(
                "No Chrome, Edge, or Brave executable was detected on this machine",
            )));
        }
    };

    let ext_src = state.data_dir.join("Extensions");
    let ext_unpacked = state.data_dir.join("ExtensionsUnpacked");
    let opts = ExternalBrowserLaunchOptions {
        account_id,
        start_url: start_url.unwrap_or_else(|| "https://www.roblox.com/login".to_owned()),
        proxy_server: None,
        profiles_root: state.data_dir.join("profiles"),
        extensions_source_dir: Some(ext_src),
        extensions_unpacked_root: Some(ext_unpacked),
    };

    let spec = match ExternalChromiumLauncher::build_command(exe_path, &opts) {
        Ok(s) => s,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let child = match ExternalChromiumLauncher::spawn(&spec) {
        Ok(c) => c,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let pid = child.id();
    let profile_dir = spec.profile_dir.clone();
    let snapshot_dir = state.data_dir.join("ExtensionStorageSnapshot");

    // Wait in a background thread so storage only syncs after Chromium completely exits.
    std::thread::spawn(move || {
        let _ = ExternalChromiumLauncher::wait_and_sync_storage_after_exit(
            child,
            &profile_dir,
            &snapshot_dir,
        );
    });

    state
        .record_audit(
            AuditLevel::Info,
            "browser",
            &format!("Launched isolated external Chromium browser (PID {pid})"),
        )
        .await;
    Ok(SamCommandResponse::success(pid))
}

/// Synchronizes `SAMData/Extensions/` (CRX2/CRX3/ZIP) 1-to-1 into `SAMData/ExtensionsUnpacked/`.
#[tauri::command]
pub async fn auth_sync_extensions_folder(
    state: State<'_, SamAppState>,
) -> Result<SamCommandResponse<crate::browser::ExtensionSyncReport>, ()> {
    let src = state.data_dir.join("Extensions");
    let unpacked = state.data_dir.join("ExtensionsUnpacked");
    let res = CrxExtensionUnpacker::sync_extensions_directory(&src, &unpacked);
    Ok(SamCommandResponse::from_result(res))
}
