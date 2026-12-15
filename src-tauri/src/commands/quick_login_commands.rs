//! Typed Tauri commands for real two-way Roblox Quick Login (QR PNG, live status polling, cookie redemption, outbound approval).
//!
//! @version 1.0.6
//! Changelog:
//! - 1.0.6 (2026-12-15): Redeem Quick Login via redeem_inbound_session to persist HBA P-256 key, companion cookies, cookie_updated_utc, session_ip_country, and register pipeline session hooks.
//! - 1.0.5 (2026-12-14): Pass app.clone() to trigger_sync_signal matching its 3-argument signature.
//! - 1.0.4 (2026-12-14): Keep Quick Login session alive across transient redemption errors, deduplicate existing vault accounts by user_id/username, mark newly redeemed cookies Valid even if profile check hiccups, and emit sam://vault-updated.
//! - 1.0.3 (2026-12-14): Enforce require_authenticated_live on outbound Quick Login approval.
//! - 1.0.2 (2026-12-14): Align status_detail (String) and display_name (Option<String>) field types on AccountRecord.
//! - 1.0.1 (2026-12-14): Fix inbound Quick Login redemption after approval by avoiding double VietnamLoginGuard consumption, accepting Validated/CodeValid, checking direct Set-Cookie on /login/status, and verifying identity via AccountHealthEvaluator.
//! - 1.0.0 (2026-12-14): Split Quick Login into a dedicated command module with official Roblox QR PNG fetch, status polling + AuthToken redemption, cancel, and two-step outbound approval.

use crate::commands::sync_runtime::trigger_sync_signal;
use crate::commands::vault_dto::AccountViewDto;
use crate::state::{SamAppState, SamCommandResponse};
use chrono::Utc;
use sam_core::account::{AccountHealthStatus, AccountLoginSource, AccountRecord};
use sam_core::diagnostics::AuditLevel;
use sam_core::error::SamError;
use sam_core::region::{ContinueAnywayOnceToken, ProbeTransport};
use sam_core::roblox_api::auth::{AccountHealthEvaluator, QuickLoginService};
use sam_core::storage::VaultRepository;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};
use uuid::Uuid;

/// Secret-free Quick Login session projection returned to the frontend (never exposes `private_key`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuickLoginStartDto {
    /// 6-character code shown to the user.
    pub code: String,
    /// Optional ISO-8601 expiration timestamp.
    pub expiration_time: Option<String>,
    /// Initial session status string (`Created`).
    pub status: String,
    /// Official Roblox QR code PNG encoded as Base64 for direct `<img src="data:image/png;base64,...">` display.
    pub qr_png_base64: Option<String>,
}

/// Live poll result for an active inbound Quick Login session.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuickLoginPollDto {
    /// Current status (`Created`, `UserLinked`, `Validated`, `Redeemed`, `Expired`, `Cancelled`, `Idle`).
    pub status: String,
    /// Account username reported by Roblox once scanned/approved.
    pub account_name: Option<String>,
    /// Saved secret-free account projection once cookie redemption completes (`status == "Redeemed"`).
    pub account: Option<AccountViewDto>,
    /// Human-readable status summary.
    pub detail: String,
}

async fn quick_login_urls(state: &SamAppState) -> (String, String, String) {
    let cfg = state.config.read().await;
    (
        cfg.get_str("roblox.apis_base_url")
            .unwrap_or("https://apis.roblox.com")
            .to_owned(),
        cfg.get_str("roblox.auth_base_url")
            .unwrap_or("https://auth.roblox.com")
            .to_owned(),
        cfg.get_str("roblox.users_base_url")
            .unwrap_or("https://users.roblox.com")
            .to_owned(),
    )
}

/// Starts a real inbound Roblox Quick Login session, downloads Roblox's official QR PNG,
/// and stores the zeroized `private_key` in Rust memory for subsequent polling and redemption.
#[tauri::command]
pub async fn auth_start_quick_login(
    state: State<'_, SamAppState>,
    override_token_id: Option<Uuid>,
) -> Result<SamCommandResponse<QuickLoginStartDto>, ()> {
    let (apis_url, auth_url, _) = quick_login_urls(&state).await;
    let svc = QuickLoginService::new(apis_url, auth_url);
    let token = override_token_id.map(|token_id| ContinueAnywayOnceToken { token_id });

    let session = match svc.create_inbound_session(&state.pipeline, token).await {
        Ok(s) => s,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let qr_png_base64 = svc.fetch_qr_code_base64(&state.pipeline, &session).await.ok();
    let dto = QuickLoginStartDto {
        code: session.code.clone(),
        expiration_time: session.expiration_time.clone(),
        status: session.status.clone(),
        qr_png_base64,
    };

    *state.inbound_quick_login.write().await = Some(session);
    state
        .record_audit(
            AuditLevel::Info,
            "quick_login",
            &format!("Created official Roblox Quick Login QR session (code {})", dto.code),
        )
        .await;
    Ok(SamCommandResponse::success(dto))
}

/// Polls the active inbound Quick Login session; once Roblox reports `Validated`, automatically
/// redeems the `.ROBLOSECURITY` cookie via `auth/v2/login` (`ctype=AuthToken`) and saves the account.
#[tauri::command]
pub async fn auth_poll_quick_login(
    app: AppHandle,
    state: State<'_, SamAppState>,
    group: Option<String>,
    override_token_id: Option<Uuid>,
) -> Result<SamCommandResponse<QuickLoginPollDto>, ()> {
    let Some(session) = state.inbound_quick_login.read().await.clone() else {
        return Ok(SamCommandResponse::success(QuickLoginPollDto {
            status: "Idle".to_owned(),
            account_name: None,
            account: None,
            detail: "No active Quick Login session".to_owned(),
        }));
    };

    let (apis_url, auth_url, users_url) = quick_login_urls(&state).await;
    let svc = QuickLoginService::new(apis_url, auth_url.clone());
    let polled = match svc.poll_inbound_status(&state.pipeline, &session).await {
        Ok(p) => p,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };

    if polled.status.eq_ignore_ascii_case("Expired") || polled.status.eq_ignore_ascii_case("Cancelled") {
        *state.inbound_quick_login.write().await = None;
        return Ok(SamCommandResponse::success(QuickLoginPollDto {
            status: polled.status.clone(),
            account_name: polled.account_name,
            account: None,
            detail: format!("Quick Login code is {}", polled.status),
        }));
    }

    let approved = polled.status.eq_ignore_ascii_case("Validated")
        || polled.status.eq_ignore_ascii_case("CodeValid")
        || polled.status.eq_ignore_ascii_case("Redeemed");
    if !approved {
        return Ok(SamCommandResponse::success(QuickLoginPollDto {
            status: polled.status.clone(),
            account_name: polled.account_name.clone(),
            account: None,
            detail: match &polled.account_name {
                Some(name) => format!("Linked on device (@{name}) — tap Confirm on your device"),
                None => format!("Waiting for approval on another device ({})", polled.status),
            },
        }));
    }

    let store = match state.require_vault().await {
        Ok(s) => s,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let _ = override_token_id;
    let (cookie, hba_key, companion_cookies) = match polled.rotated_security_token {
        Some(direct) => (direct, None, session.session_cookies.clone()),
        None => match svc.redeem_inbound_session(&state.pipeline, &session, None).await {
            Ok(res) => (res.cookie, res.hba_private_key, res.companion_cookies),
            Err(err) => {
                if !err.code().is_retryable() {
                    *state.inbound_quick_login.write().await = None;
                }
                state
                    .record_audit(
                        AuditLevel::Warn,
                        "quick_login",
                        &format!("Quick Login redemption failed: {}", err.message()),
                    )
                    .await;
                return Ok(SamCommandResponse::failure(err));
            }
        },
    };

    *state.inbound_quick_login.write().await = None;

    let ip_country = state.vietnam_guard.current_country_code(&ProbeTransport::Direct).await;
    let mut rec = AccountRecord::new(
        polled.account_name.clone().unwrap_or_default(),
        AccountLoginSource::QuickLogin,
    );
    rec.apply_fresh_cookie(cookie, hba_key, &companion_cookies, ip_country);
    rec.status = AccountHealthStatus::Valid;
    state.pipeline.session_hooks().register_account(&rec);
    if let Some(grp) = group.filter(|g| !g.trim().is_empty()) {
        rec.group = grp.trim().to_owned();
    }

    let evaluator = AccountHealthEvaluator::new(users_url);
    let detail = match evaluator.evaluate(&state.pipeline, &rec, None, None).await {
        Ok(rep) => {
            rec.status = rep.status;
            rec.status_detail = rep.detail.clone();
            rec.last_checked_utc = Some(Utc::now());
            if let Some(profile) = rep.profile {
                rec.user_id = Some(profile.user_id);
                rec.username = profile.username;
                if !profile.display_name.is_empty() {
                    rec.display_name = Some(profile.display_name);
                }
            }
            rep.detail
        }
        Err(err) => {
            rec.status = AccountHealthStatus::Valid;
            rec.status_detail = format!("Redeemed Quick Login cookie (profile sync deferred: {})", err.message());
            rec.status_detail.clone()
        }
    };

    if let Ok(all) = store.list().await
        && let Some(mut existing) = all.into_iter().find(|a| {
            (rec.user_id.is_some() && a.user_id == rec.user_id)
                || (!rec.username.is_empty() && a.username.eq_ignore_ascii_case(&rec.username))
        })
    {
        existing.security_token = rec.security_token.clone();
        if rec.hba_private_key_pkcs8.is_some() {
            existing.hba_private_key_pkcs8 = rec.hba_private_key_pkcs8.clone();
        }
        existing.merge_companion_cookies(&rec.companion_cookies);
        if rec.session_ip_country.is_some() {
            existing.session_ip_country = rec.session_ip_country.clone();
        }
        existing.cookie_updated_utc = rec.cookie_updated_utc;
        existing.status = rec.status;
        existing.status_detail = rec.status_detail.clone();
        existing.user_id = rec.user_id.or(existing.user_id);
        if !rec.username.is_empty() { existing.username = rec.username.clone(); }
        if rec.display_name.is_some() { existing.display_name = rec.display_name.clone(); }
        existing.last_used_utc = rec.last_used_utc;
        existing.last_checked_utc = rec.last_checked_utc;
        rec = existing;
    }
    state.pipeline.session_hooks().register_account(&rec);

    let dto = AccountViewDto::from(&rec);
    if let Err(err) = store.upsert_atomic(rec).await { return Ok(SamCommandResponse::failure(err)); }

    let _ = app.emit("sam://vault-updated", ());
    trigger_sync_signal(app.clone(), &state, "quick_login_redeemed");
    state.record_audit(AuditLevel::Info, "quick_login", &format!("Quick Login redeemed and saved @{}", dto.username)).await;
    Ok(SamCommandResponse::success(QuickLoginPollDto {
        status: "Redeemed".to_owned(),
        account_name: Some(dto.username.clone()),
        account: Some(dto),
        detail,
    }))
}

/// Cancels any active inbound Quick Login session and wipes its `private_key` from memory.
#[tauri::command]
pub async fn auth_cancel_quick_login(
    state: State<'_, SamAppState>,
) -> Result<SamCommandResponse<bool>, ()> {
    if let Some(session) = state.inbound_quick_login.write().await.take() {
        let (apis_url, auth_url, _) = quick_login_urls(&state).await;
        let svc = QuickLoginService::new(apis_url, auth_url);
        let _ = svc.cancel_inbound_session(&state.pipeline, &session).await;
        return Ok(SamCommandResponse::success(true));
    }
    Ok(SamCommandResponse::success(false))
}

/// Approves an outbound Quick Login code in proper 2-step Roblox order (`enterCode` -> `validateCode`).
#[tauri::command]
pub async fn auth_approve_quick_login(
    state: State<'_, SamAppState>,
    account_id: Uuid,
    code: String,
    override_token_id: Option<Uuid>,
) -> Result<SamCommandResponse<String>, ()> {
    let store = match state.require_vault().await { Ok(s) => s, Err(err) => return Ok(SamCommandResponse::failure(err)) };
    let rec = match store.get(account_id).await {
        Ok(Some(r)) => r,
        Ok(None) => return Ok(SamCommandResponse::failure(SamError::invalid_input("Account not found"))),
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    if let Err(err) = rec.require_authenticated_live("Outbound Quick Login") { return Ok(SamCommandResponse::failure(err)); }

    let (apis_url, auth_url, _) = quick_login_urls(&state).await;
    let svc = QuickLoginService::new(apis_url, auth_url);
    let token = override_token_id.map(|token_id| ContinueAnywayOnceToken { token_id });

    let prompt = match svc.enter_outbound_code(&state.pipeline, &rec, &code, token.clone()).await {
        Ok(p) => p,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    if let Err(err) = svc.validate_outbound_code(&state.pipeline, &rec, &code, None).await {
        return Ok(SamCommandResponse::failure(err));
    }

    let summary = format!("Approved Quick Login code {} for {} ({})", prompt.code, prompt.device_info, prompt.location);
    state.record_audit(AuditLevel::Info, "quick_login", &summary).await;
    Ok(SamCommandResponse::success(summary))
}
