//! Typed Tauri commands for `VietnamLoginGuard` and isolated WebView login.
//!
//! @version 1.0.3
//! Changelog:
//! - 1.0.3 (2026-12-14): Block opening an existing unauthenticated/error vault account in isolated WebView while still permitting fresh temporary sign-in profiles.
//! - 1.0.2 (2026-12-14): Move Quick Login commands to dedicated quick_login_commands.rs module.
//! - 1.0.1 (2026-12-13): Align QuickLoginService inbound/outbound signatures and RwLock ConfigRegistry access.
//! - 1.0.0 (2026-12-13): Initial auth_commands exposing Vietnam region checks, one-time overrides, isolated WebView sessions, and Quick Login.

use crate::browser::OpenWebviewOutcome;
use crate::state::{SamAppState, SamCommandResponse};
use sam_core::diagnostics::AuditLevel;
use sam_core::region::{
    ContinueAnywayOnceToken, LoginTouchpoint, ProbeTransport, RegionLoginGate, RegionVerdict,
};
use sam_core::storage::VaultRepository;
use tauri::{AppHandle, State};
use uuid::Uuid;

async fn resolve_probe_transport(state: &SamAppState, proxy_id: Option<&str>) -> ProbeTransport {
    if let Some(pid) = proxy_id {
        let proxies = state.proxies.read().await;
        if let Some(profile) = proxies.iter().find(|p| p.id == pid) {
            return ProbeTransport::Proxy {
                display_label: profile.name.clone(),
                proxy_url: profile.to_transport_url(),
            };
        }
    }
    ProbeTransport::Direct
}

/// Evaluates `VietnamLoginGuard` for `touchpoint` using direct connection or `proxy_id`.
#[tauri::command]
pub async fn auth_check_vietnam_guard(
    state: State<'_, SamAppState>,
    touchpoint: LoginTouchpoint,
    proxy_id: Option<String>,
) -> Result<SamCommandResponse<RegionVerdict>, ()> {
    let transport = resolve_probe_transport(&state, proxy_id.as_deref()).await;
    let res = state
        .vietnam_guard
        .evaluate_before_login(touchpoint, &transport, None)
        .await;
    Ok(SamCommandResponse::from_result(res))
}

/// Invalidates Geo-IP cache and immediately re-checks connection country (`Re-check Connection`).
#[tauri::command]
pub async fn auth_recheck_vietnam_guard(
    state: State<'_, SamAppState>,
    touchpoint: LoginTouchpoint,
    proxy_id: Option<String>,
) -> Result<SamCommandResponse<RegionVerdict>, ()> {
    let transport = resolve_probe_transport(&state, proxy_id.as_deref()).await;
    let res = state
        .vietnam_guard
        .recheck_connection(touchpoint, &transport)
        .await;
    Ok(SamCommandResponse::from_result(res))
}

/// Mints a single-use `ContinueAnywayOnceToken` bound strictly to `(touchpoint, transport)`.
#[tauri::command]
pub async fn auth_issue_vn_continue_once(
    state: State<'_, SamAppState>,
    touchpoint: LoginTouchpoint,
    proxy_id: Option<String>,
) -> Result<SamCommandResponse<ContinueAnywayOnceToken>, ()> {
    let transport = resolve_probe_transport(&state, proxy_id.as_deref()).await;
    let res = state
        .vietnam_guard
        .issue_continue_anyway_once(touchpoint, &transport);
    Ok(SamCommandResponse::from_result(res))
}

/// Opens an isolated per-account native WebView window, enforcing `VietnamLoginGuard` first.
#[tauri::command]
pub async fn auth_open_isolated_webview(
    app: AppHandle,
    state: State<'_, SamAppState>,
    account_id: Uuid,
    target_url: Option<String>,
    proxy_id: Option<String>,
    override_token_id: Option<Uuid>,
) -> Result<SamCommandResponse<OpenWebviewOutcome>, ()> {
    let store = match state.require_vault().await {
        Ok(s) => s,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let username = match store.get(account_id).await {
        Ok(Some(rec)) => {
            if let Err(err) = rec.require_authenticated_live("Open Browser") {
                return Ok(SamCommandResponse::failure(err));
            }
            rec.username
        }
        Ok(None) => "account".to_owned(),
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };

    let proxy = if let Some(ref pid) = proxy_id {
        state
            .proxies
            .read()
            .await
            .iter()
            .find(|p| &p.id == pid)
            .cloned()
    } else {
        None
    };

    let token = override_token_id.map(|token_id| ContinueAnywayOnceToken { token_id });
    let url = target_url.unwrap_or_else(|| "https://www.roblox.com/login".to_owned());

    let outcome = state
        .webviews
        .open_for_account(
            &app,
            &state.vietnam_guard,
            account_id,
            &username,
            &url,
            proxy.as_ref(),
            token.as_ref(),
        )
        .await;

    if outcome.is_ok() {
        state
            .record_audit(
                AuditLevel::Info,
                "webview",
                &format!("Requested isolated browser session for @{username}"),
            )
            .await;
    }

    Ok(SamCommandResponse::from_result(outcome))
}

/// Closes an isolated WebView window and stops its loopback proxy bridge.
#[tauri::command]
pub async fn auth_close_isolated_webview(
    app: AppHandle,
    state: State<'_, SamAppState>,
    account_id: Uuid,
) -> Result<SamCommandResponse<bool>, ()> {
    let closed = state.webviews.close_for_account(&app, account_id).await;
    Ok(SamCommandResponse::success(closed))
}
