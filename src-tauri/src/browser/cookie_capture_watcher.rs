//! Shared `.ROBLOSECURITY` browser cookie persistence and desktop WebView auto-capture watcher.
//!
//! Automatically detects newly authenticated `.ROBLOSECURITY` cookies inside isolated browser
//! windows, validates and persists them atomically into `vault.samv`, notifies the frontend,
//! and closes the browser window to release WebView RAM and loopback proxy resources.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-14): Pass app.clone() to trigger_sync_signal matching its 3-argument signature.
//! - 1.0.1 (2026-12-14): Gate tauri::Manager import behind #[cfg(desktop)] for zero unused-import warnings on mobile builds.
//! - 1.0.0 (2026-12-14): Initial cookie_capture_watcher supporting desktop polling auto-close and shared mobile/desktop vault persistence.

use crate::commands::sync_runtime::trigger_sync_signal;
use crate::state::SamAppState;
use chrono::Utc;
use sam_core::account::{AccountHealthStatus, AccountLoginSource, AccountRecord};
use sam_core::diagnostics::AuditLevel;
use sam_core::error::SamResult;
use sam_core::roblox_api::auth::AccountHealthEvaluator;
use sam_core::security::SecretString;
use sam_core::storage::VaultRepository;
use serde_json::json;
use tauri::{AppHandle, Emitter};
#[cfg(desktop)]
use tauri::Manager;
use uuid::Uuid;

/// Validates and atomically persists a browser-captured `.ROBLOSECURITY` cookie into the vault.
pub async fn persist_captured_cookie(
    app: &AppHandle,
    state: &SamAppState,
    account_id: Uuid,
    raw_cookie: String,
) -> SamResult<String> {
    let store = state.require_vault().await?;
    let users_url = {
        let cfg = state.config.read().await;
        cfg.get_str("roblox.users_base_url")
            .unwrap_or("https://users.roblox.com")
            .to_owned()
    };

    let mut rec = match store.get(account_id).await? {
        Some(existing) => existing,
        None => AccountRecord::new(String::new(), AccountLoginSource::BrowserInteractive),
    };
    rec.security_token = Some(SecretString::new(raw_cookie));
    rec.last_used_utc = Some(Utc::now());
    rec.last_checked_utc = Some(Utc::now());

    let evaluator = AccountHealthEvaluator::new(users_url);
    match evaluator.evaluate(&state.pipeline, &rec, None, None).await {
        Ok(rep) => {
            rec.status = rep.status;
            rec.status_detail = rep.detail;
            if let Some(profile) = rep.profile {
                rec.user_id = Some(profile.user_id);
                rec.username = profile.username;
                if !profile.display_name.is_empty() {
                    rec.display_name = Some(profile.display_name);
                }
            }
        }
        Err(err) => {
            rec.status = AccountHealthStatus::Valid;
            rec.status_detail = format!("Captured live browser cookie (profile check deferred: {})", err.message());
        }
    }

    // Deduplicate against an existing vault record if this was a fresh temporary profile.
    if store.get(rec.account_id).await?.is_none()
        && let Ok(all) = store.list().await
        && let Some(mut matched) = all.into_iter().find(|a| {
            (rec.user_id.is_some() && a.user_id == rec.user_id)
                || (!rec.username.is_empty() && a.username.eq_ignore_ascii_case(&rec.username))
        })
    {
        matched.security_token = rec.security_token.clone();
        matched.status = rec.status;
        matched.status_detail = rec.status_detail.clone();
        matched.user_id = rec.user_id.or(matched.user_id);
        if !rec.username.is_empty() {
            matched.username = rec.username.clone();
        }
        if rec.display_name.is_some() {
            matched.display_name = rec.display_name.clone();
        }
        matched.last_used_utc = rec.last_used_utc;
        matched.last_checked_utc = rec.last_checked_utc;
        rec = matched;
    }

    let saved_id = rec.account_id;
    let saved_username = rec.username.clone();
    store.upsert_atomic(rec).await?;

    state
        .record_audit(
            AuditLevel::Info,
            "webview",
            &format!("Captured live browser cookie for @{saved_username} and saved to vault"),
        )
        .await;
    let _ = app.emit("sam://vault-updated", ());
    let _ = app.emit(
        "sam://browser-cookie-captured",
        json!({ "account_id": saved_id, "username": saved_username }),
    );
    trigger_sync_signal(app.clone(), state, "browser_cookie_captured");
    Ok(saved_username)
}

/// Spawns a lightweight desktop background task that reads `.ROBLOSECURITY` from the isolated
/// WebView cookie store, saves it to the vault, and auto-closes the window to free RAM.
#[cfg(desktop)]
pub fn spawn_desktop_cookie_watcher(
    app: AppHandle,
    account_id: Uuid,
    window_label: String,
    initial_cookie: Option<String>,
    capture_and_close: bool,
) {
    tauri::async_runtime::spawn(async move {
        let Ok(roblox_url) = url::Url::parse("https://www.roblox.com/") else {
            return;
        };
        let mut last_seen = initial_cookie;

        loop {
            tokio::time::sleep(std::time::Duration::from_millis(1000)).await;
            let Some(win) = app.get_webview_window(&window_label) else {
                // User manually closed the window — ensure loopback proxy bridge is shut down.
                if let Some(state) = app.try_state::<SamAppState>() {
                    let _ = state.webviews.close_for_account(&app, account_id).await;
                }
                break;
            };

            let Ok(cookies) = win.cookies_for_url(roblox_url.clone()) else {
                continue;
            };
            let found = cookies
                .into_iter()
                .find(|c| c.name() == ".ROBLOSECURITY" && c.value().len() > 20)
                .map(|c| c.value().to_owned());

            if let Some(token) = found {
                let is_fresh = last_seen.as_deref() != Some(token.as_str());
                if is_fresh {
                    last_seen = Some(token.clone());
                    if let Some(state) = app.try_state::<SamAppState>() {
                        if persist_captured_cookie(&app, &state, account_id, token).await.is_ok()
                            && capture_and_close
                        {
                            let _ = state.webviews.close_for_account(&app, account_id).await;
                            break;
                        }
                    }
                }
            }
        }
    });
}
