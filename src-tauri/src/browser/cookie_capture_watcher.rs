//! Shared `.ROBLOSECURITY` + HBA P-256 + companion cookie persistence and desktop WebView auto-capture watcher.
//!
//! Automatically detects newly authenticated `.ROBLOSECURITY` cookies inside isolated browser
//! windows, saves them atomically alongside the pre-seeded ECDSA P-256 HBA keypair, detected
//! Roblox login method, and companion session cookies into `vault.samv`, updates pipeline HBA
//! hooks, and closes the WebView.
//!
//! @version 1.0.4
//! Changelog:
//! - 1.0.4 (2026-12-15): Detect and persist accurate login_source via login_method_observer + shared dedup_and_merge_account, and strip internal SAM_LOGIN_METHOD marker cookie from companion cookies.
//! - 1.0.3 (2026-12-15): Persist pre-seeded HBA P-256 private key, companion session cookies, and session_ip_country alongside captured .ROBLOSECURITY, and immediately sync pipeline session hooks.
//! - 1.0.2 (2026-12-14): Pass app.clone() to trigger_sync_signal matching its 3-argument signature.
//! - 1.0.1 (2026-12-14): Gate tauri::Manager import behind #[cfg(desktop)] for zero unused-import warnings on mobile builds.
//! - 1.0.0 (2026-12-14): Initial cookie_capture_watcher supporting desktop polling auto-close and shared mobile/desktop vault persistence.

#[cfg(desktop)]
use crate::browser::login_method_observer::LOGIN_METHOD_COOKIE_NAME;
use crate::browser::login_method_observer::resolve_browser_login_source;
use crate::commands::account_upsert_dedup::dedup_and_merge_account;
use crate::commands::sync_runtime::trigger_sync_signal;
use crate::state::SamAppState;
use sam_core::account::{AccountHealthStatus, AccountLoginSource, AccountRecord};
use sam_core::diagnostics::AuditLevel;
use sam_core::error::SamResult;
use sam_core::roblox_api::auth::AccountHealthEvaluator;
use sam_core::security::SecretString;
use sam_core::storage::VaultRepository;
use serde_json::json;
#[cfg(desktop)]
use tauri::Manager;
use tauri::{AppHandle, Emitter};
use uuid::Uuid;

/// Payload describing a captured browser session awaiting validation and atomic vault storage.
pub struct CapturedBrowserSession {
    /// Target account ID associated with the isolated browser profile.
    pub account_id: Uuid,
    /// Captured raw `.ROBLOSECURITY` cookie token.
    pub raw_cookie: String,
    /// Optional pre-seeded ECDSA P-256 HBA private key matching the browser's `hbaDB`.
    pub hba_private_key: Option<SecretString>,
    /// Companion cookies captured from the same Roblox browser jar.
    pub companion_cookies: Vec<String>,
    /// ISO country code of the exit IP when the session was opened.
    pub session_ip_country: Option<String>,
    /// Explicit login method requested by the caller (e.g. dedicated Passkey launch).
    pub expected_login_source: Option<AccountLoginSource>,
    /// Login method slug reported by the browser observer script (`passkey`, `email_one_time_code`, etc.).
    pub detected_login_source: Option<String>,
    /// True when the browser was opened to sign in/verify; false when browsing an already-live session.
    pub is_fresh_login: bool,
}

/// Validates and atomically persists a browser-captured `.ROBLOSECURITY` cookie, its pre-seeded
/// ECDSA P-256 HBA keypair, accurate login method, companion cookies, and session IP country.
pub async fn persist_captured_cookie(
    app: &AppHandle,
    state: &SamAppState,
    captured: CapturedBrowserSession,
) -> SamResult<String> {
    let store = state.require_vault().await?;
    let users_url = {
        let cfg = state.config.read().await;
        cfg.get_str("roblox.users_base_url")
            .unwrap_or("https://users.roblox.com")
            .to_owned()
    };

    let existing_opt = store.get(captured.account_id).await?;
    let existing_source = existing_opt.as_ref().map(|r| r.login_source);
    let fallback_source = if captured.is_fresh_login {
        Some(AccountLoginSource::BrowserInteractive)
    } else {
        existing_source
    };
    let resolved_source = resolve_browser_login_source(
        captured.expected_login_source,
        captured.detected_login_source.as_deref(),
        fallback_source,
    );

    let mut rec = match existing_opt {
        Some(mut existing) => {
            existing.login_source = resolved_source;
            existing
        }
        None => {
            let mut fresh = AccountRecord::new(String::new(), resolved_source);
            fresh.account_id = captured.account_id;
            fresh
        }
    };

    rec.apply_fresh_cookie(
        SecretString::new(captured.raw_cookie),
        captured.hba_private_key,
        &captured.companion_cookies,
        captured.session_ip_country,
    );
    state.pipeline.session_hooks().register_account(&rec);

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
            rec.status_detail = format!(
                "Captured live browser cookie (profile check deferred: {})",
                err.message()
            );
        }
    }

    rec = dedup_and_merge_account(&store, rec, false).await?;

    let saved_id = rec.account_id;
    let saved_username = rec.username.clone();
    let is_hba = rec.has_hba_key();
    let method_label = rec.login_source.display_label();
    state.pipeline.session_hooks().register_account(&rec);
    store.upsert_atomic(rec).await?;

    state
        .record_audit(
            AuditLevel::Info,
            "webview",
            &format!(
                "Captured live browser session for @{saved_username} via {method_label} (HBA bound: {is_hba})"
            ),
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

/// Spawns a lightweight desktop background task that reads `.ROBLOSECURITY` and `SAM_LOGIN_METHOD`
/// from the isolated WebView cookie store, saves them to the vault, and auto-closes on fresh sign-in.
#[cfg(desktop)]
#[allow(clippy::too_many_arguments)]
pub fn spawn_desktop_cookie_watcher(
    app: AppHandle,
    account_id: Uuid,
    window_label: String,
    initial_cookie: Option<String>,
    capture_and_close: bool,
    hba_private_key: Option<SecretString>,
    session_ip_country: Option<String>,
    expected_login_source: Option<AccountLoginSource>,
) {
    tauri::async_runtime::spawn(async move {
        let Ok(roblox_url) = url::Url::parse("https://www.roblox.com/") else {
            return;
        };
        let mut last_seen = initial_cookie;

        loop {
            tokio::time::sleep(std::time::Duration::from_millis(1000)).await;
            let Some(win) = app.get_webview_window(&window_label) else {
                if let Some(state) = app.try_state::<SamAppState>() {
                    let _ = state.webviews.close_for_account(&app, account_id).await;
                }
                break;
            };

            let Ok(cookies) = win.cookies_for_url(roblox_url.clone()) else {
                continue;
            };
            let mut found = None;
            let mut detected_method = None;
            let mut companions = Vec::new();
            for c in cookies {
                if c.name() == ".ROBLOSECURITY" && c.value().len() > 20 {
                    found = Some(c.value().to_owned());
                } else if c.name().eq_ignore_ascii_case(LOGIN_METHOD_COOKIE_NAME)
                    && !c.value().trim().is_empty()
                {
                    detected_method = Some(c.value().trim().to_owned());
                } else if !c.value().is_empty() {
                    companions.push(format!("{}={}", c.name(), c.value()));
                }
            }

            if let Some(token) = found {
                let is_fresh = last_seen.as_deref() != Some(token.as_str());
                if is_fresh {
                    last_seen = Some(token.clone());
                    if let Some(state) = app.try_state::<SamAppState>() {
                        let captured = CapturedBrowserSession {
                            account_id,
                            raw_cookie: token,
                            hba_private_key: hba_private_key.clone(),
                            companion_cookies: companions,
                            session_ip_country: session_ip_country.clone(),
                            expected_login_source,
                            detected_login_source: detected_method,
                            is_fresh_login: capture_and_close,
                        };
                        if persist_captured_cookie(&app, &state, captured)
                            .await
                            .is_ok()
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
