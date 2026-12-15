//! Per-account isolated native Tauri WebView manager with HBA keypair seeding, live cookie
//! injection, `VietnamLoginGuard`, and loopback proxy binding.
//!
//! @version 1.0.7
//! Changelog:
//! - 1.0.7 (2026-12-15): Extract desktop cookie seeding with commit verification & cascade positioning into webview_cookie_seeder, skip login prefill on live sessions, attach login method observer script, and support navigating already-open account windows.
//! - 1.0.6 (2026-12-15): Inject document_start HBA P-256 seed script and seed existing .ROBLOSECURITY + companion cookies via WebviewWindow::set_cookie when browsing live sessions on Desktop.
//! - 1.0.5 (2026-12-14): Upgrade login prefill script to React-safe native HTMLInputElement value setter + _valueTracker reset + 300ms SPA retry so clicking Log In submits prefilled credentials cleanly.
//! - 1.0.4 (2026-12-14): Support optional login prefill script, auto-capture outcome variant, and clean window/proxy RAM teardown.
//! - 1.0.3 (2026-12-14): Gate desktop-only WebviewWindowBuilder methods behind #[cfg(desktop)] for clean Android/iOS mobile compilation.
//! - 1.0.2 (2026-12-13): Use LocalAuthRelayHandle returned by LocalLoopbackProxyBridge::start.
//! - 1.0.1 (2026-12-13): Align ProbeTransport::Proxy and VietnamLoginAdvisory payload fields with sam-core.

#[cfg(desktop)]
use crate::browser::webview_cookie_seeder::{
    build_login_prefill_script, cascade_window_position, seed_cookies_and_navigate,
};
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

/// Parameters controlling an isolated WebView launch for a single account.
pub struct WebviewLaunchOptions<'a> {
    /// Vault account identifier owning the isolated profile directory.
    pub account_id: Uuid,
    /// Display username used in the window title bar.
    pub username: &'a str,
    /// Destination Roblox URL (e.g. `https://www.roblox.com/home` or `/login`).
    pub target_url: &'a str,
    /// Optional per-account proxy profile bound via a local loopback auth relay.
    pub proxy: Option<&'a ProxyProfile>,
    /// Optional single-use Vietnam override grant.
    pub one_time_override: Option<&'a ContinueAnywayOnceToken>,
    /// Optional username prefilled only on unauthenticated sign-in flows.
    pub prefill_username: Option<&'a str>,
    /// Optional password prefilled only on unauthenticated sign-in flows.
    pub prefill_password: Option<&'a str>,
    /// Optional `document_start` HBA P-256 bootstrap script.
    pub hba_seed_script: Option<&'a str>,
    /// Optional `document_start` non-secret login method observer script.
    pub observer_script: Option<&'a str>,
    /// Existing live `.ROBLOSECURITY` cookie to inject before navigation (`None` for fresh login).
    pub existing_cookie: Option<&'a str>,
    /// Companion cookies captured alongside the live session.
    pub companion_cookies: &'a [String],
    /// Optional window index used to cascade multi-browser windows on screen.
    pub cascade_index: Option<usize>,
}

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

    /// Evaluates `VietnamLoginGuard` and opens a dedicated WebView window for `opts.account_id`.
    pub async fn open_for_account<R: RegionLoginGate>(
        &self,
        app: &AppHandle,
        region_guard: &Arc<R>,
        opts: WebviewLaunchOptions<'_>,
    ) -> SamResult<OpenWebviewOutcome> {
        let probe_transport = match opts.proxy {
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
                opts.one_time_override,
            )
            .await?;

        if let RegionVerdict::VietnamWarning(advisory) = verdict {
            return Ok(OpenWebviewOutcome::VietnamWarning { advisory });
        }

        let parsed_url = Url::parse(opts.target_url)
            .map_err(|err| SamError::invalid_input(format!("Invalid target WebView URL: {err}")))?;
        let data_dir = self.profile_dir_for(opts.account_id);
        std::fs::create_dir_all(&data_dir)?;

        #[cfg(not(desktop))]
        {
            let _ = (app, parsed_url, opts);
            return Err(SamError::platform_unsupported(
                "Use native mobile browser sheet on Android/iOS",
            ));
        }

        #[cfg(desktop)]
        {
            let label = format!("sam_acc_{}", &opts.account_id.simple().to_string()[..12]);
            if let Some(existing) = app.get_webview_window(&label) {
                let _ = existing.set_focus();
                if let Some(raw_cookie) = opts.existing_cookie.filter(|c| !c.trim().is_empty()) {
                    seed_cookies_and_navigate(&existing, raw_cookie, opts.companion_cookies, parsed_url).await;
                } else {
                    let _ = existing.navigate(parsed_url);
                }
                return Ok(OpenWebviewOutcome::Opened {
                    window_label: label,
                    data_directory: data_dir.display().to_string(),
                    proxy_url: None,
                });
            }

            let mut bridge_opt = None;
            let mut proxy_url_opt = None;
            if let Some(profile) = opts.proxy {
                let bridge = LocalLoopbackProxyBridge::start(profile.clone()).await?;
                let url_str = format!("http://{}", bridge.listen_addr());
                proxy_url_opt = Some(url_str);
                bridge_opt = Some(bridge);
            }

            let has_live_cookie = opts.existing_cookie.is_some_and(|c| !c.trim().is_empty());
            let initial_url = if has_live_cookie {
                Url::parse("about:blank").unwrap_or_else(|_| parsed_url.clone())
            } else {
                parsed_url.clone()
            };
            let mut builder =
                WebviewWindowBuilder::new(app, &label, WebviewUrl::External(initial_url))
                    .title(format!("SAM Browser — @{}", opts.username))
                    .inner_size(1040.0, 720.0)
                    .data_directory(data_dir.clone());

            if let Some(idx) = opts.cascade_index {
                let (x, y) = cascade_window_position(idx);
                builder = builder.position(x, y);
            }
            if let Some(seed_js) = opts.hba_seed_script.filter(|s| !s.trim().is_empty()) {
                builder = builder.initialization_script(seed_js);
            }
            if let Some(obs_js) = opts.observer_script.filter(|s| !s.trim().is_empty()) {
                builder = builder.initialization_script(obs_js);
            }
            if !has_live_cookie
                && let Some(script) =
                    build_login_prefill_script(opts.prefill_username, opts.prefill_password)
            {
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

            if let Some(raw_cookie) = opts.existing_cookie.filter(|c| !c.trim().is_empty()) {
                seed_cookies_and_navigate(&win, raw_cookie, opts.companion_cookies, parsed_url).await;
            }

            let mut sessions = self.sessions.lock().await;
            if let Some(prev) = sessions.insert(
                opts.account_id,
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
