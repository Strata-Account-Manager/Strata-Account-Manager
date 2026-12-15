//! Typed Tauri command for `Open Multi-Browser (2+)` across Desktop and Mobile platforms.
//!
//! Enforces `MIN_MULTI_BROWSER_ACCOUNTS = 2` live accounts: opens staggered cascaded isolated
//! pre-authenticated windows on Windows/macOS/Linux, or guides sequential native sheets on
//! Android/iOS.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-15): Reuse shared prepare_account_hba_assets helper and compact branch formatting below 260 lines.
//! - 1.0.0 (2026-12-15): Initial auth_open_multi_browser command supporting staggered Desktop multi-window launch and sequential Mobile native sheet loop.

#[cfg(mobile)]
use crate::browser::cookie_capture_watcher::{CapturedBrowserSession, persist_captured_cookie};
#[cfg(desktop)]
use crate::browser::cookie_capture_watcher::spawn_desktop_cookie_watcher;
use crate::browser::hba_bridge_script::prepare_account_hba_assets;
use crate::browser::login_method_observer::build_login_method_observer_script;
#[cfg(desktop)]
use crate::browser::{OpenWebviewOutcome, WebviewLaunchOptions};
use crate::commands::auth_commands::resolve_probe_transport;
use crate::state::{SamAppState, SamCommandResponse};
use sam_core::account::AccountRecord;
use sam_core::diagnostics::AuditLevel;
use sam_core::error::SamError;
use sam_core::region::{
    ContinueAnywayOnceToken, LoginTouchpoint, RegionLoginGate, RegionVerdict, VietnamLoginAdvisory,
};
use sam_core::storage::VaultRepository;
use sam_core::tools::validate_multi_browser_targets;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};
#[cfg(mobile)]
use tauri_plugin_sam_mobile_browser::{SamMobileBrowserExt, models::OpenMobileBrowserRequest};
use uuid::Uuid;

/// Per-account outcome entry inside a Multi-Browser launch batch.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MultiBrowserAccountResultDto {
    /// Target account identifier.
    pub account_id: Uuid,
    /// Target account username.
    pub username: String,
    /// Outcome status (`opened`, `completed`, `skipped`, `failed`).
    pub status: String,
    /// Human-readable status summary.
    pub detail: String,
}

/// Aggregated response returned by [`auth_open_multi_browser`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MultiBrowserLaunchDto {
    /// Total accounts requested.
    pub requested: usize,
    /// Total live accounts opened cleanly.
    pub opened: usize,
    /// Total accounts skipped (expired/unauthenticated) or failed.
    pub skipped_or_failed: usize,
    /// Execution mode used (`desktop_windows` or `mobile_sequential`).
    pub mode: String,
    /// Optional Vietnam advisory halting the batch before opening any window.
    pub vietnam_advisory: Option<VietnamLoginAdvisory>,
    /// Per-account outcome details.
    pub items: Vec<MultiBrowserAccountResultDto>,
}

fn item_dto(rec: &AccountRecord, status: &str, detail: impl Into<String>) -> MultiBrowserAccountResultDto {
    MultiBrowserAccountResultDto { account_id: rec.account_id, username: rec.username.clone(), status: status.to_owned(), detail: detail.into() }
}

fn launch_mode_label() -> String {
    if cfg!(desktop) { "desktop_windows".to_owned() } else { "mobile_sequential".to_owned() }
}

/// Launches isolated pre-authenticated browsers for 2 or more live accounts simultaneously.
#[tauri::command]
pub async fn auth_open_multi_browser(
    app: AppHandle,
    state: State<'_, SamAppState>,
    account_ids: Vec<Uuid>,
    target_url: Option<String>,
    override_token_id: Option<Uuid>,
) -> Result<SamCommandResponse<MultiBrowserLaunchDto>, ()> {
    let store = match state.require_vault().await { Ok(s) => s, Err(err) => return Ok(SamCommandResponse::failure(err)) };
    let mut records = Vec::new();
    for id in &account_ids {
        if let Ok(Some(rec)) = store.get(*id).await { records.push(rec); }
    }
    if let Err(msg) = validate_multi_browser_targets(&records) {
        return Ok(SamCommandResponse::failure(SamError::invalid_input(msg)));
    }

    let url = target_url.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).unwrap_or_else(|| "https://www.roblox.com/home".to_owned());
    let token = override_token_id.map(|token_id| ContinueAnywayOnceToken { token_id });
    let observer_script = build_login_method_observer_script();
    let live_accounts: Vec<AccountRecord> = records.iter().filter(|r| r.is_authenticated_live()).cloned().collect();
    let mut items: Vec<MultiBrowserAccountResultDto> = records
        .iter()
        .filter(|r| !r.is_authenticated_live())
        .map(|r| item_dto(r, "skipped", "Skipped — account requires verification before browsing"))
        .collect();

    let direct_transport = resolve_probe_transport(&state, None).await;
    let ip_country = match state.vietnam_guard.evaluate_before_login(LoginTouchpoint::BrowserInteractiveLogin, &direct_transport, token.as_ref()).await {
        Ok(RegionVerdict::VietnamWarning(advisory)) => {
            return Ok(SamCommandResponse::success(MultiBrowserLaunchDto {
                requested: account_ids.len(),
                opened: 0,
                skipped_or_failed: items.len(),
                mode: launch_mode_label(),
                vietnam_advisory: Some(advisory),
                items,
            }));
        }
        Err(err) => return Ok(SamCommandResponse::failure(err)),
        Ok(RegionVerdict::Allowed { observation, .. }) => Some(observation.country_code),
    };

    let mut opened = 0usize;
    let total_live = live_accounts.len();

    #[cfg(desktop)]
    {
        let batch_grant = state.vietnam_guard.issue_continue_anyway_batch(LoginTouchpoint::BrowserInteractiveLogin, &direct_transport, total_live).ok();
        for (idx, rec) in live_accounts.iter().enumerate() {
            if idx > 0 { tokio::time::sleep(std::time::Duration::from_millis(350)).await; }
            let cookie = rec.security_token.as_ref().map(|c| c.expose_secret().to_owned());
            let (hba_key, hba_script) = prepare_account_hba_assets(Some(rec), true);
            let opts = WebviewLaunchOptions {
                account_id: rec.account_id,
                username: &rec.username,
                target_url: &url,
                proxy: None,
                one_time_override: batch_grant.as_ref(),
                prefill_username: None,
                prefill_password: None,
                hba_seed_script: hba_script.as_deref(),
                observer_script: Some(&observer_script),
                existing_cookie: cookie.as_deref(),
                companion_cookies: &rec.companion_cookies,
                cascade_index: Some(idx),
            };
            match state.webviews.open_for_account(&app, &state.vietnam_guard, opts).await {
                Ok(OpenWebviewOutcome::Opened { window_label, .. }) => {
                    opened += 1;
                    spawn_desktop_cookie_watcher(app.clone(), rec.account_id, window_label, cookie, false, hba_key, ip_country.clone(), None);
                    items.push(item_dto(rec, "opened", "Opened live authenticated browser window"));
                }
                Ok(OpenWebviewOutcome::VietnamWarning { advisory }) => items.push(item_dto(rec, "skipped", advisory.title)),
                Ok(OpenWebviewOutcome::MobileCaptured { .. }) => {}
                Err(err) => items.push(item_dto(rec, "failed", err.message())),
            }
        }
    }

    #[cfg(mobile)]
    {
        for (idx, rec) in live_accounts.iter().enumerate() {
            let cookie = rec.security_token.as_ref().map(|c| c.expose_secret().to_owned());
            let (hba_key, hba_script) = prepare_account_hba_assets(Some(rec), true);
            let payload = OpenMobileBrowserRequest {
                url: url.clone(),
                account_title: format!("SAM Browser ({}/{}) — @{}", idx + 1, total_live, rec.username),
                existing_cookie: cookie,
                companion_cookies: rec.companion_cookies.clone(),
                hba_seed_script: hba_script,
                observer_script: Some(observer_script.clone()),
                prefill_username: None,
                prefill_password: None,
                capture_and_close: false,
            };
            let app_clone = app.clone();
            match tokio::task::spawn_blocking(move || app_clone.sam_mobile_browser().open_browser(payload)).await {
                Ok(Ok(outcome)) => {
                    opened += 1;
                    if let Some(raw_cookie) = outcome.cookie.filter(|c| c.len() > 20) {
                        let _ = persist_captured_cookie(&app, &state, CapturedBrowserSession {
                            account_id: rec.account_id, raw_cookie, hba_private_key: hba_key,
                            companion_cookies: outcome.companion_cookies, session_ip_country: ip_country.clone(),
                            expected_login_source: None, detected_login_source: outcome.detected_login_source, is_fresh_login: false,
                        }).await;
                    }
                    items.push(item_dto(rec, "completed", format!("Session {}/{} completed", idx + 1, total_live)));
                }
                Ok(Err(msg)) => items.push(item_dto(rec, "failed", msg)),
                Err(err) => items.push(item_dto(rec, "failed", format!("Mobile browser task panicked: {err}"))),
            }
        }
    }

    let skipped_or_failed = items.iter().filter(|i| i.status != "opened" && i.status != "completed").count();
    state.record_audit(AuditLevel::Info, "webview", &format!("Open Multi-Browser finished: {opened}/{total_live} live session(s) opened")).await;
    Ok(SamCommandResponse::success(MultiBrowserLaunchDto {
        requested: account_ids.len(),
        opened,
        skipped_or_failed,
        mode: launch_mode_label(),
        vietnam_advisory: None,
        items,
    }))
}
