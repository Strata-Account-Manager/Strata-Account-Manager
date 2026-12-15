//! Typed Tauri commands for `VietnamLoginGuard` and unlocked cross-platform isolated Browser login.
//!
//! `Open Browser` is intentionally NEVER locked by missing/expired cookies or CAPTCHA states so
//! operators can sign in, re-bind HBA sessions, solve CAPTCHAs, and automatically capture fresh
//! `.ROBLOSECURITY` + HBA P-256 + detected login method + companion cookies across all 5 OSes.
//!
//! @version 1.0.11
//! Changelog:
//! - 1.0.11 (2026-12-15): Use .and_then(AccountLoginSource::parse_loose) matching Option return type.
//! - 1.0.10 (2026-12-15): Reuse shared prepare_account_hba_assets helper and keep module compact below 270 lines.
//! - 1.0.9 (2026-12-15): Suppress login prefill when opening live authenticated accounts, attach login_method_observer script across Desktop and Mobile, and accept optional expected_login_source (e.g. Passkey launch).
//! - 1.0.8 (2026-12-15): Pre-seed ECDSA P-256 HBA keypair in Desktop & Mobile WebViews, support rebind_hba mode, inject live cookies on Desktop browse, avoid aggressive pre-open demotion on transient errors, and capture companion cookies + session_ip_country.
//! - 1.0.7 (2026-12-15): Stamp last_checked_utc when pre-browser live health check demotes an expired account so Multi-Device Sync propagates Live -> Die transitions accurately.
//! - 1.0.6 (2026-12-14): Verify live cookie freshness before Open Browser so expired 401 accounts open directly in auto-capture /login mode, always pass login prefill credentials, and support bounded batch uses in auth_issue_vn_continue_once.
//! - 1.0.5 (2026-12-14): Gate desktop-only AuditLevel import behind #[cfg(desktop)] for zero unused-import warnings on mobile builds.
//! - 1.0.4 (2026-12-14): Unlock Open Browser for all account states, wire desktop cookie capture watcher + auto-close, and wire native iOS/Android mobile browser plugin.
//! - 1.0.3 (2026-12-14): Block opening an existing unauthenticated/error vault account in isolated WebView.
//! - 1.0.2 (2026-12-14): Move Quick Login commands to dedicated quick_login_commands.rs module.

#[cfg(mobile)]
use crate::browser::cookie_capture_watcher::{CapturedBrowserSession, persist_captured_cookie};
#[cfg(desktop)]
use crate::browser::cookie_capture_watcher::spawn_desktop_cookie_watcher;
use crate::browser::hba_bridge_script::prepare_account_hba_assets;
use crate::browser::login_method_observer::build_login_method_observer_script;
use crate::browser::OpenWebviewOutcome;
#[cfg(desktop)]
use crate::browser::WebviewLaunchOptions;
use crate::state::{SamAppState, SamCommandResponse};
use sam_core::account::AccountLoginSource;
#[cfg(desktop)]
use sam_core::diagnostics::AuditLevel;
#[cfg(mobile)]
use sam_core::error::SamError;
use sam_core::region::{
    ContinueAnywayOnceToken, LoginTouchpoint, ProbeTransport, RegionLoginGate, RegionVerdict,
};
use sam_core::storage::VaultRepository;
use tauri::{AppHandle, State};
#[cfg(mobile)]
use tauri_plugin_sam_mobile_browser::{SamMobileBrowserExt, models::OpenMobileBrowserRequest};
use uuid::Uuid;

pub(crate) async fn resolve_probe_transport(state: &SamAppState, proxy_id: Option<&str>) -> ProbeTransport {
    if let Some(pid) = proxy_id {
        let proxies = state.proxies.read().await;
        if let Some(p) = proxies.iter().find(|p| p.id == pid) {
            return ProbeTransport::Proxy { display_label: p.name.clone(), proxy_url: p.to_transport_url() };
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
    Ok(SamCommandResponse::from_result(
        state.vietnam_guard.evaluate_before_login(touchpoint, &transport, None).await,
    ))
}

/// Invalidates Geo-IP cache and immediately re-checks connection country (`Re-check Connection`).
#[tauri::command]
pub async fn auth_recheck_vietnam_guard(
    state: State<'_, SamAppState>,
    touchpoint: LoginTouchpoint,
    proxy_id: Option<String>,
) -> Result<SamCommandResponse<RegionVerdict>, ()> {
    let transport = resolve_probe_transport(&state, proxy_id.as_deref()).await;
    Ok(SamCommandResponse::from_result(
        state.vietnam_guard.recheck_connection(touchpoint, &transport).await,
    ))
}

/// Mints a bounded `ContinueAnywayOnceToken` bound strictly to `(touchpoint, transport)`.
#[tauri::command]
pub async fn auth_issue_vn_continue_once(
    state: State<'_, SamAppState>,
    touchpoint: LoginTouchpoint,
    proxy_id: Option<String>,
    uses: Option<usize>,
) -> Result<SamCommandResponse<ContinueAnywayOnceToken>, ()> {
    let transport = resolve_probe_transport(&state, proxy_id.as_deref()).await;
    Ok(SamCommandResponse::from_result(
        state.vietnam_guard.issue_continue_anyway_batch(touchpoint, &transport, uses.unwrap_or(1)),
    ))
}

/// Opens an isolated per-account browser session (Desktop WebView or Mobile native sheet) on ANY
/// account state, enforces `VietnamLoginGuard`, captures `.ROBLOSECURITY`, and frees RAM on close.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn auth_open_isolated_webview(
    app: AppHandle,
    state: State<'_, SamAppState>,
    account_id: Uuid,
    target_url: Option<String>,
    proxy_id: Option<String>,
    override_token_id: Option<Uuid>,
    rebind_hba: Option<bool>,
    expected_login_source: Option<String>,
) -> Result<SamCommandResponse<OpenWebviewOutcome>, ()> {
    let store = match state.require_vault().await { Ok(s) => s, Err(err) => return Ok(SamCommandResponse::failure(err)) };
    let existing_rec = match store.get(account_id).await { Ok(opt) => opt, Err(err) => return Ok(SamCommandResponse::failure(err)) };

    let force_rebind = rebind_hba.unwrap_or(false);
    let is_live = !force_rebind && existing_rec.as_ref().is_some_and(|r| r.is_authenticated_live());
    let username = existing_rec.as_ref().map(|r| r.username.clone()).filter(|u| !u.trim().is_empty()).unwrap_or_else(|| "account".to_owned());
    let capture_and_close = !is_live;
    let initial_cookie = existing_rec.as_ref().and_then(|r| r.security_token.as_ref()).map(|s| s.expose_secret().to_owned());
    let companion_cookies = existing_rec.as_ref().map(|r| r.companion_cookies.clone()).unwrap_or_default();
    let prefill_username = if is_live { None } else { existing_rec.as_ref().map(|r| r.username.clone()).filter(|u| !u.trim().is_empty()) };
    let prefill_password = if is_live { None } else { existing_rec.as_ref().and_then(|r| r.password.as_ref()).map(|p| p.expose_secret().to_owned()) };
    let expected_source = expected_login_source.as_deref().map(str::trim).filter(|s| !s.is_empty()).and_then(AccountLoginSource::parse_loose);
    let observer_script = build_login_method_observer_script();
    let (hba_key_b64, hba_seed_script) = prepare_account_hba_assets(existing_rec.as_ref(), is_live);

    let url = target_url.unwrap_or_else(|| {
        if is_live { "https://www.roblox.com/home".to_owned() } else { "https://www.roblox.com/login".to_owned() }
    });
    let token = override_token_id.map(|token_id| ContinueAnywayOnceToken { token_id });

    #[cfg(mobile)]
    {
        let transport = resolve_probe_transport(&state, proxy_id.as_deref()).await;
        let ip_country = match state.vietnam_guard.evaluate_before_login(LoginTouchpoint::BrowserInteractiveLogin, &transport, token.as_ref()).await {
            Ok(RegionVerdict::VietnamWarning(advisory)) => return Ok(SamCommandResponse::success(OpenWebviewOutcome::VietnamWarning { advisory })),
            Err(err) => return Ok(SamCommandResponse::failure(err)),
            Ok(RegionVerdict::Allowed { observation, .. }) => Some(observation.country_code),
        };
        let payload = OpenMobileBrowserRequest {
            url,
            account_title: format!("SAM Browser — @{username}"),
            existing_cookie: if is_live { initial_cookie } else { None },
            companion_cookies: if is_live { companion_cookies } else { Vec::new() },
            hba_seed_script,
            observer_script: Some(observer_script),
            prefill_username,
            prefill_password,
            capture_and_close,
        };
        let app_for_mobile = app.clone();
        let outcome = match tokio::task::spawn_blocking(move || app_for_mobile.sam_mobile_browser().open_browser(payload)).await {
            Ok(Ok(res)) => res,
            Ok(Err(msg)) => return Ok(SamCommandResponse::failure(SamError::process_launch(msg))),
            Err(err) => return Ok(SamCommandResponse::failure(SamError::internal(format!("Mobile browser task panicked: {err}")))),
        };
        if let Some(raw_cookie) = outcome.cookie.filter(|c| c.len() > 20) {
            let captured = CapturedBrowserSession {
                account_id,
                raw_cookie,
                hba_private_key: hba_key_b64,
                companion_cookies: outcome.companion_cookies,
                session_ip_country: ip_country,
                expected_login_source: expected_source,
                detected_login_source: outcome.detected_login_source,
                is_fresh_login: capture_and_close,
            };
            return match persist_captured_cookie(&app, &state, captured).await {
                Ok(saved_user) => Ok(SamCommandResponse::success(OpenWebviewOutcome::MobileCaptured { captured: true, username: saved_user })),
                Err(err) => Ok(SamCommandResponse::failure(err)),
            };
        }
        return Ok(SamCommandResponse::success(OpenWebviewOutcome::MobileCaptured { captured: false, username }));
    }

    #[cfg(desktop)]
    {
        let proxy = match proxy_id.as_deref() {
            Some(pid) => state.proxies.read().await.iter().find(|p| p.id == pid).cloned(),
            None => None,
        };
        let ip_country = {
            let transport = resolve_probe_transport(&state, proxy_id.as_deref()).await;
            state.vietnam_guard.current_country_code(&transport).await
        };
        let opts = WebviewLaunchOptions {
            account_id,
            username: &username,
            target_url: &url,
            proxy: proxy.as_ref(),
            one_time_override: token.as_ref(),
            prefill_username: prefill_username.as_deref(),
            prefill_password: prefill_password.as_deref(),
            hba_seed_script: hba_seed_script.as_deref(),
            observer_script: Some(&observer_script),
            existing_cookie: if is_live { initial_cookie.as_deref() } else { None },
            companion_cookies: if is_live { &companion_cookies } else { &[] },
            cascade_index: None,
        };
        let outcome = state.webviews.open_for_account(&app, &state.vietnam_guard, opts).await;
        if let Ok(OpenWebviewOutcome::Opened { ref window_label, .. }) = outcome {
            spawn_desktop_cookie_watcher(
                app.clone(), account_id, window_label.clone(),
                if is_live { initial_cookie } else { None },
                capture_and_close, hba_key_b64, ip_country, expected_source,
            );
            state.record_audit(AuditLevel::Info, "webview", &format!("Opened isolated browser for @{username} (live: {is_live}, rebind_hba: {force_rebind})")).await;
        }
        Ok(SamCommandResponse::from_result(outcome))
    }
}

/// Closes an isolated WebView window and stops its loopback proxy bridge.
#[tauri::command]
pub async fn auth_close_isolated_webview(
    app: AppHandle,
    state: State<'_, SamAppState>,
    account_id: Uuid,
) -> Result<SamCommandResponse<bool>, ()> {
    Ok(SamCommandResponse::success(state.webviews.close_for_account(&app, account_id).await))
}
