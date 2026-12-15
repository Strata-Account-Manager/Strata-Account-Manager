//! Per-account isolated native Tauri WebView manager with HBA keypair seeding, live cookie
//! injection, `VietnamLoginGuard`, and loopback proxy binding.
//!
//! @version 1.0.6
//! Changelog:
//! - 1.0.6 (2026-12-15): Inject document_start HBA P-256 seed script and seed existing .ROBLOSECURITY + companion cookies via WebviewWindow::set_cookie when browsing live sessions on Desktop.
//! - 1.0.5 (2026-12-14): Upgrade login prefill script to React-safe native HTMLInputElement value setter + _valueTracker reset + 300ms SPA retry so clicking Log In submits prefilled credentials cleanly.
//! - 1.0.4 (2026-12-14): Support optional login prefill script, auto-capture outcome variant, and clean window/proxy RAM teardown.
//! - 1.0.3 (2026-12-14): Gate desktop-only WebviewWindowBuilder methods behind #[cfg(desktop)] for clean Android/iOS mobile compilation.
//! - 1.0.2 (2026-12-13): Use LocalAuthRelayHandle returned by LocalLoopbackProxyBridge::start.
//! - 1.0.1 (2026-12-13): Align ProbeTransport::Proxy and VietnamLoginAdvisory payload fields with sam-core.

use sam_core::error::{SamError, SamResult};
use sam_core::proxy::{LocalAuthRelayHandle, LocalLoopbackProxyBridge, ProxyProfile};
use sam_core::region::{
    ContinueAnywayOnceToken, LoginTouchpoint, ProbeTransport, RegionLoginGate, RegionVerdict,
    VietnamLoginAdvisory,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::AppHandle;
#[cfg(desktop)]
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};
use tokio::sync::Mutex;
use url::Url;
use uuid::Uuid;

/// Outcome of requesting an isolated account WebView window.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum OpenWebviewOutcome {
    /// Window opened and bound to an isolated profile directory.
    Opened {
        /// Unique Tauri WebView window label.
        window_label: String,
        /// Isolated profile storage directory on disk.
        data_directory: String,
        /// Optional loopback proxy URL bound to this WebView.
        proxy_url: Option<String>,
    },
    /// Mobile native browser captured a fresh cookie and released WebView RAM.
    MobileCaptured {
        /// Whether a live `.ROBLOSECURITY` cookie was captured and saved.
        captured: bool,
        /// Username associated with the captured session.
        username: String,
    },
    /// Blocked before navigation because the exit IP belongs to Vietnam (`VN`).
    VietnamWarning {
        /// Standardized English Vietnam advisory payload.
        advisory: VietnamLoginAdvisory,
    },
}

struct ActiveWebviewSession {
    window_label: String,
    proxy_bridge: Option<LocalAuthRelayHandle>,
}

/// Manages isolated per-account native OS WebView sessions and their lifecycle resources.
pub struct IsolatedWebviewManager {
    profiles_root: PathBuf,
    sessions: Mutex<HashMap<Uuid, ActiveWebviewSession>>,
}

impl IsolatedWebviewManager {
    /// Creates a new manager storing per-account WebView data folders inside `profiles_root`.
    pub fn new(profiles_root: impl Into<PathBuf>) -> Self {
        Self {
            profiles_root: profiles_root.into(),
            sessions: Mutex::new(HashMap::new()),
        }
    }

    /// Computes the isolated data directory path for `account_id`.
    pub fn profile_dir_for(&self, account_id: Uuid) -> PathBuf {
        self.profiles_root
            .join(format!("webview_{}", account_id.simple()))
    }

    /// Evaluates `VietnamLoginGuard` and opens a dedicated WebView window for `account_id`.
    #[allow(clippy::too_many_arguments)]
    pub async fn open_for_account<R: RegionLoginGate>(
        &self,
        app: &AppHandle,
        region_guard: &Arc<R>,
        account_id: Uuid,
        username: &str,
        target_url: &str,
        proxy: Option<&ProxyProfile>,
        one_time_override: Option<&ContinueAnywayOnceToken>,
        prefill_username: Option<&str>,
        prefill_password: Option<&str>,
        hba_seed_script: Option<&str>,
        existing_cookie: Option<&str>,
        companion_cookies: &[String],
    ) -> SamResult<OpenWebviewOutcome> {
        let probe_transport = match proxy {
            Some(p) => ProbeTransport::Proxy {
                display_label: p.name.clone(),
                proxy_url: p.to_transport_url(),
            },
            None => ProbeTransport::Direct,
        };

        let verdict = region_guard
            .evaluate_before_login(
                LoginTouchpoint::BrowserInteractiveLogin,
                &probe_transport,
                one_time_override,
            )
            .await?;

        if let RegionVerdict::VietnamWarning(advisory) = verdict {
            return Ok(OpenWebviewOutcome::VietnamWarning { advisory });
        }

        let parsed_url = Url::parse(target_url)
            .map_err(|err| SamError::invalid_input(format!("Invalid target WebView URL: {err}")))?;
        let data_dir = self.profile_dir_for(account_id);
        std::fs::create_dir_all(&data_dir)?;

        #[cfg(not(desktop))]
        {
            let _ = (app, username, parsed_url, prefill_username, prefill_password, hba_seed_script, existing_cookie, companion_cookies);
            return Err(SamError::platform_unsupported(
                "Use native mobile browser sheet on Android/iOS",
            ));
        }

        #[cfg(desktop)]
        {
            let label = format!("sam_acc_{}", &account_id.simple().to_string()[..12]);
            if let Some(existing) = app.get_webview_window(&label) {
                let _ = existing.set_focus();
                return Ok(OpenWebviewOutcome::Opened {
                    window_label: label,
                    data_directory: data_dir.display().to_string(),
                    proxy_url: None,
                });
            }

            let mut bridge_opt = None;
            let mut proxy_url_opt = None;
            if let Some(profile) = proxy {
                let bridge = LocalLoopbackProxyBridge::start(profile.clone()).await?;
                let url_str = format!("http://{}", bridge.listen_addr());
                proxy_url_opt = Some(url_str);
                bridge_opt = Some(bridge);
            }

            let initial_url = if existing_cookie.is_some() {
                Url::parse("about:blank").unwrap_or_else(|_| parsed_url.clone())
            } else {
                parsed_url.clone()
            };
            let mut builder =
                WebviewWindowBuilder::new(app, &label, WebviewUrl::External(initial_url))
                    .title(format!("SAM Browser — @{username}"))
                    .inner_size(1040.0, 720.0)
                    .data_directory(data_dir.clone());

            if let Some(seed_js) = hba_seed_script.filter(|s| !s.trim().is_empty()) {
                builder = builder.initialization_script(seed_js);
            }
            if let Some(script) = build_login_prefill_script(prefill_username, prefill_password) {
                builder = builder.initialization_script(&script);
            }
            if let Some(ref p_url) = proxy_url_opt {
                let parsed_proxy = Url::parse(p_url).map_err(|err| {
                    SamError::internal(format!("Invalid loopback relay proxy URL: {err}"))
                })?;
                builder = builder.proxy_url(parsed_proxy);
            }

            let win = builder.build().map_err(|err| {
                SamError::process_launch(format!("Failed opening isolated WebView window: {err}"))
            })?;

            if let Some(raw_cookie) = existing_cookie.filter(|c| !c.trim().is_empty()) {
                let rbx = tauri::webview::Cookie::build((".ROBLOSECURITY", raw_cookie.trim().to_owned()))
                    .domain(".roblox.com").path("/").secure(true).http_only(true).build();
                let _ = win.set_cookie(rbx);
                for pair in companion_cookies {
                    if let Some((n, v)) = pair.split_once('=')
                        && !n.trim().eq_ignore_ascii_case(".ROBLOSECURITY")
                    {
                        let c = tauri::webview::Cookie::build((n.trim().to_owned(), v.trim().to_owned()))
                            .domain(".roblox.com").path("/").secure(true).build();
                        let _ = win.set_cookie(c);
                    }
                }
                let _ = win.navigate(parsed_url);
            }

            let mut sessions = self.sessions.lock().await;
            if let Some(prev) = sessions.insert(
                account_id,
                ActiveWebviewSession {
                    window_label: label.clone(),
                    proxy_bridge: bridge_opt,
                },
            ) && let Some(bridge) = prev.proxy_bridge
            {
                bridge.shutdown();
            }

            Ok(OpenWebviewOutcome::Opened {
                window_label: label,
                data_directory: data_dir.display().to_string(),
                proxy_url: proxy_url_opt,
            })
        }
    }

    /// Closes an account's isolated WebView window and stops its loopback proxy relay.
    pub async fn close_for_account(&self, app: &AppHandle, account_id: Uuid) -> bool {
        let removed = self.sessions.lock().await.remove(&account_id);
        if let Some(session) = removed {
            #[cfg(desktop)]
            if let Some(win) = app.get_webview_window(&session.window_label) {
                let _ = win.close();
            }
            #[cfg(not(desktop))]
            let _ = (app, &session.window_label);
            if let Some(bridge) = session.proxy_bridge {
                bridge.shutdown();
            }
            return true;
        }
        false
    }

    /// Closes all active account WebViews and shuts down every loopback proxy relay on app exit.
    pub async fn close_all(&self, app: &AppHandle) {
        let drained: Vec<ActiveWebviewSession> = {
            let mut map = self.sessions.lock().await;
            map.drain().map(|(_, s)| s).collect()
        };
        for session in drained {
            #[cfg(desktop)]
            if let Some(win) = app.get_webview_window(&session.window_label) {
                let _ = win.close();
            }
            #[cfg(not(desktop))]
            let _ = (app, &session.window_label);
            if let Some(bridge) = session.proxy_bridge {
                bridge.shutdown();
            }
        }
    }
}

#[cfg(desktop)]
fn build_login_prefill_script(
    username: Option<&str>,
    password: Option<&str>,
) -> Option<String> {
    let u = username.unwrap_or("").trim();
    let p = password.unwrap_or("");
    if u.is_empty() && p.is_empty() {
        return None;
    }
    let u_lit = serde_json::to_string(u).ok()?;
    let p_lit = serde_json::to_string(p).ok()?;
    Some(format!(
        r#"(function(){{
  var u={u_lit}, p={p_lit}, filled=false;
  function setReactVal(el, val){{
    var desc=Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype,'value');
    var tracker=el._valueTracker;
    if (tracker) tracker.setValue('');
    if (desc && desc.set) desc.set.call(el, val); else el.value=val;
    el.dispatchEvent(new Event('input',{{bubbles:true}}));
    el.dispatchEvent(new Event('change',{{bubbles:true}}));
  }}
  function fill(){{
    if (filled || !location.pathname.toLowerCase().includes('login')) return;
    var ue=document.getElementById('login-username') || document.querySelector('input[name="username"]');
    var pe=document.getElementById('login-password') || document.querySelector('input[name="password"]');
    if (!ue && !pe) return;
    if (ue && u && !ue.value) setReactVal(ue, u);
    if (pe && p && !pe.value) setReactVal(pe, p);
    if ((!u || (ue && ue.value===u)) && (!p || (pe && pe.value===p))) filled=true;
  }}
  var iv=setInterval(function(){{ fill(); if (filled) clearInterval(iv); }}, 300);
  setTimeout(function(){{ clearInterval(iv); }}, 15000);
  window.addEventListener('DOMContentLoaded', fill);
}})();"#
    ))
}
