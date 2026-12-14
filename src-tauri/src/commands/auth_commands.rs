//! Typed Tauri commands for `VietnamLoginGuard` and unlocked cross-platform isolated Browser login.
//!
//! `Open Browser` is intentionally NEVER locked by missing/expired cookies or CAPTCHA states so
//! operators can sign in, solve CAPTCHAs, and automatically capture fresh `.ROBLOSECURITY` cookies
//! across Windows, macOS, Linux, Android, and iOS with automatic window closure and RAM cleanup.
//!
//! @version 1.0.7
//! Changelog:
//! - 1.0.7 (2026-12-15): Stamp last_checked_utc when pre-browser live health check demotes an expired account so Multi-Device Sync propagates Live -> Die transitions accurately.
//! - 1.0.6 (2026-12-14): Verify live cookie freshness before Open Browser so expired 401 accounts open directly in auto-capture /login mode, always pass login prefill credentials, and support bounded batch uses in auth_issue_vn_continue_once.
//! - 1.0.5 (2026-12-14): Gate desktop-only AuditLevel import behind #[cfg(desktop)] for zero unused-import warnings on mobile builds.
//! - 1.0.4 (2026-12-14): Unlock Open Browser for all account states, wire desktop cookie capture watcher + auto-close, and wire native iOS/Android mobile browser plugin.
//! - 1.0.3 (2026-12-14): Block opening an existing unauthenticated/error vault account in isolated WebView.
//! - 1.0.2 (2026-12-14): Move Quick Login commands to dedicated quick_login_commands.rs module.

use crate::browser::OpenWebviewOutcome;
#[cfg(desktop)]
use crate::browser::cookie_capture_watcher::spawn_desktop_cookie_watcher;
#[cfg(mobile)]
use crate::browser::cookie_capture_watcher::persist_captured_cookie;
use crate::state::{SamAppState, SamCommandResponse};
use sam_core::account::AccountHealthStatus;
#[cfg(desktop)]
use sam_core::diagnostics::AuditLevel;
#[cfg(mobile)]
use sam_core::error::SamError;
use sam_core::region::{
    ContinueAnywayOnceToken, LoginTouchpoint, ProbeTransport, RegionLoginGate, RegionVerdict,
};
use sam_core::roblox_api::auth::AccountHealthEvaluator;
use sam_core::storage::VaultRepository;
use tauri::{AppHandle, Emitter, State};
#[cfg(mobile)]
use tauri_plugin_sam_mobile_browser::{SamMobileBrowserExt, models::OpenMobileBrowserRequest};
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

/// Mints a bounded `ContinueAnywayOnceToken` bound strictly to `(touchpoint, transport)`.
#[tauri::command]
pub async fn auth_issue_vn_continue_once(
    state: State<'_, SamAppState>,
    touchpoint: LoginTouchpoint,
    proxy_id: Option<String>,
    uses: Option<usize>,
) -> Result<SamCommandResponse<ContinueAnywayOnceToken>, ()> {
    let transport = resolve_probe_transport(&state, proxy_id.as_deref()).await;
    let res = state
        .vietnam_guard
        .issue_continue_anyway_batch(touchpoint, &transport, uses.unwrap_or(1));
    Ok(SamCommandResponse::from_result(res))
}

/// Opens an isolated per-account browser session (Desktop WebView or Mobile native sheet) on ANY
/// account state, enforces `VietnamLoginGuard`, captures `.ROBLOSECURITY`, and frees RAM on close.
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
    let mut existing_rec = match store.get(account_id).await {
        Ok(opt) => opt,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };

    let mut is_live = existing_rec.as_ref().is_some_and(|r| r.is_authenticated_live());
    if is_live && let Some(ref mut rec) = existing_rec {
        let users_url = {
            let cfg = state.config.read().await;
            cfg.get_str("roblox.users_base_url").unwrap_or("https://users.roblox.com").to_owned()
        };
        if let Ok(rep) = AccountHealthEvaluator::new(users_url).evaluate(&state.pipeline, rec, None, None).await
            && rep.status != AccountHealthStatus::Valid
        {
            is_live = false;
            rec.status = rep.status;
            rec.status_detail = rep.detail;
            rec.last_checked_utc = Some(chrono::Utc::now());
            let _ = store.upsert_atomic(rec.clone()).await;
            let _ = app.emit("sam://vault-updated", ());
        }
    }

    let username = existing_rec
        .as_ref()
        .map(|r| r.username.clone())
        .filter(|u| !u.trim().is_empty())
        .unwrap_or_else(|| "account".to_owned());
    let capture_and_close = !is_live;
    let initial_cookie = existing_rec
        .as_ref()
        .and_then(|r| r.security_token.as_ref())
        .map(|s| s.expose_secret().to_owned());
    let prefill_username = existing_rec
        .as_ref()
        .map(|r| r.username.clone())
        .filter(|u| !u.trim().is_empty());
    let prefill_password = existing_rec
        .as_ref()
        .and_then(|r| r.password.as_ref())
        .map(|p| p.expose_secret().to_owned());

    let url = target_url.unwrap_or_else(|| {
        if is_live {
            "https://www.roblox.com/home".to_owned()
        } else {
            "https://www.roblox.com/login".to_owned()
        }
    });
    let token = override_token_id.map(|token_id| ContinueAnywayOnceToken { token_id });

    #[cfg(mobile)]
    {
        let transport = resolve_probe_transport(&state, proxy_id.as_deref()).await;
        match state
            .vietnam_guard
            .evaluate_before_login(
                LoginTouchpoint::BrowserInteractiveLogin,
                &transport,
                token.as_ref(),
            )
            .await
        {
            Ok(RegionVerdict::VietnamWarning(advisory)) => {
                return Ok(SamCommandResponse::success(OpenWebviewOutcome::VietnamWarning {
                    advisory,
                }));
            }
            Err(err) => return Ok(SamCommandResponse::failure(err)),
            Ok(RegionVerdict::Allowed { .. }) => {}
        }

        let payload = OpenMobileBrowserRequest {
            url,
            account_title: format!("SAM Browser — @{username}"),
            existing_cookie: if is_live { initial_cookie } else { None },
            prefill_username,
            prefill_password,
            capture_and_close,
        };
        let app_for_mobile = app.clone();
        let mobile_res = tokio::task::spawn_blocking(move || {
            app_for_mobile.sam_mobile_browser().open_browser(payload)
        })
        .await;

        let outcome = match mobile_res {
            Ok(Ok(res)) => res,
            Ok(Err(msg)) => return Ok(SamCommandResponse::failure(SamError::process_launch(msg))),
            Err(err) => {
                return Ok(SamCommandResponse::failure(SamError::internal(format!(
                    "Mobile browser task panicked: {err}"
                ))));
            }
        };

        if let Some(raw_cookie) = outcome.cookie.filter(|c| c.len() > 20) {
            match persist_captured_cookie(&app, &state, account_id, raw_cookie).await {
                Ok(saved_user) => {
                    return Ok(SamCommandResponse::success(OpenWebviewOutcome::MobileCaptured {
                        captured: true,
                        username: saved_user,
                    }));
                }
                Err(err) => return Ok(SamCommandResponse::failure(err)),
            }
        }
        return Ok(SamCommandResponse::success(OpenWebviewOutcome::MobileCaptured {
            captured: false,
            username,
        }));
    }

    #[cfg(desktop)]
    {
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
                prefill_username.as_deref(),
                prefill_password.as_deref(),
            )
            .await;

        if let Ok(OpenWebviewOutcome::Opened { ref window_label, .. }) = outcome {
            spawn_desktop_cookie_watcher(
                app.clone(),
                account_id,
                window_label.clone(),
                if is_live { initial_cookie } else { None },
                capture_and_close,
            );
            state
                .record_audit(
                    AuditLevel::Info,
                    "webview",
                    &format!("Opened isolated browser for @{username} (auto-capture: {capture_and_close})"),
                )
                .await;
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
    let closed = state.webviews.close_for_account(&app, account_id).await;
    Ok(SamCommandResponse::success(closed))
}
