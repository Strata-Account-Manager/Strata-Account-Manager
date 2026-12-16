//! Concrete `PlatformClientRuntime` implementation for Windows.
//!
//! Coordinates `ROBLOX_singletonMutex`, periodic & pre-launch `ROBLOX_singletonEvent` sweeping,
//! Registry protocol handler detection (Bloxstrap / Fishstrap / Official Roblox), default
//! `ShellExecuteW` protocol launching, `RobloxCookies.dat` 773-Fix, DPAPI, and Window Grid.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-16): Default to ShellExecuteW protocol launch (100% Bloxstrap/Fishstrap/Official compatible), wire WindowsSingletonEventSweeper + pre-launch sweep + build_direct_player_args fallback, and report Registry handler & 773-lock state.
//! - 1.0.1 (2026-12-15): Support `ShareLinkFallback` and native `ShellExecuteW` protocol URI fallback when no local Roblox executable is detected.
//! - 1.0.0 (2026-12-13): Initial WindowsPlatformRuntime wiring multi-instance, 773-Fix, DPAPI, channels, inspector, and window grid.

use crate::{
    RobloxCookiesLockGuard, Win32MultiInstanceEngine, Win32ProcessInspector,
    WindowsClientChannelDetector, WindowsDpapiProtector, WindowsProtocolHandlerInfo,
    WindowsSingletonEventSweeper, WindowsWindowGridManager, detect_windows_protocol_handler,
    open_windows_protocol_uri,
};
use sam_core::error::{SamError, SamResult};
use sam_core::launcher::{
    ClientChannelInfo, LaunchRequest, LaunchTarget, LaunchedSessionHandle, MultiInstanceStatus,
    PlatformClientRuntime, RobloxLaunchUriBuilder, RunningSessionInfo, TrackerIdGuard,
    UniversalDeepLinkBuilder, WindowRect,
};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Native Windows runtime coordinating multi-instance, launching, process inspection, and DPAPI.
pub struct WindowsPlatformRuntime {
    multi_instance: Arc<Win32MultiInstanceEngine>,
    sweeper: WindowsSingletonEventSweeper,
    cookies_guard: RobloxCookiesLockGuard,
    window_grid: WindowsWindowGridManager,
    custom_executables: Vec<PathBuf>,
    direct_exe_mode: AtomicBool,
}

impl WindowsPlatformRuntime {
    /// Creates a new Windows runtime using default OS paths.
    pub fn new(custom_executables: Vec<PathBuf>) -> SamResult<Self> {
        let cookies_guard = RobloxCookiesLockGuard::default_location()
            .unwrap_or_else(|_| RobloxCookiesLockGuard::for_path(PathBuf::from("RobloxCookies.dat")));
        Ok(Self {
            multi_instance: Arc::new(Win32MultiInstanceEngine::default()),
            sweeper: WindowsSingletonEventSweeper::new(),
            cookies_guard,
            window_grid: WindowsWindowGridManager::new(),
            custom_executables,
            direct_exe_mode: AtomicBool::new(false),
        })
    }

    /// Configures whether Windows launches bypass `ShellExecuteW` (`false` = default protocol mode).
    pub fn set_direct_exe_mode(&self, direct: bool) {
        self.direct_exe_mode.store(direct, Ordering::SeqCst);
    }

    /// Reads the currently registered `roblox-player:` Windows Registry protocol handler.
    pub fn protocol_handler_info(&self) -> WindowsProtocolHandlerInfo {
        detect_windows_protocol_handler()
    }

    /// Returns a reference to the underlying window grid manager.
    pub fn window_grid(&self) -> &WindowsWindowGridManager {
        &self.window_grid
    }

    fn enrich_status(&self, mut status: MultiInstanceStatus) -> MultiInstanceStatus {
        status.cookies_773_locked = self.cookies_guard.is_locked();
        let handler = detect_windows_protocol_handler();
        status.active_handler = Some(handler.display_name);
        status
    }

    fn spawn_explicit_executable(
        &self,
        exe_path: &Path,
        channel_label: String,
        request: &LaunchRequest,
    ) -> SamResult<LaunchedSessionHandle> {
        let is_player_beta = exe_path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case("RobloxPlayerBeta.exe"));

        if is_player_beta {
            let direct = RobloxLaunchUriBuilder::build_direct_player_args_now(request)?;
            let mut cmd = Command::new(exe_path);
            for arg in &direct.args {
                cmd.arg(arg.expose_secret());
            }
            let child = cmd.spawn().map_err(|err| {
                SamError::process_launch(format!(
                    "Failed spawning direct player '{}': {err}",
                    exe_path.display()
                ))
            })?;
            return Ok(LaunchedSessionHandle {
                pid: child.id(),
                account_id: request.account_id,
                browser_tracker_id: request.browser_tracker_id.clone(),
                channel_label,
                redacted_uri_preview: direct.redacted_preview,
            });
        }

        let built = RobloxLaunchUriBuilder::build_now(request)?;
        let child = Command::new(exe_path)
            .arg(built.uri.expose_secret())
            .spawn()
            .map_err(|err| {
                SamError::process_launch(format!(
                    "Failed spawning client '{}': {err}",
                    exe_path.display()
                ))
            })?;

        Ok(LaunchedSessionHandle {
            pid: child.id(),
            account_id: request.account_id,
            browser_tracker_id: request.browser_tracker_id.clone(),
            channel_label,
            redacted_uri_preview: built.redacted_preview,
        })
    }
}

impl PlatformClientRuntime for WindowsPlatformRuntime {
    fn platform_id(&self) -> &'static str {
        "windows"
    }

    fn set_multi_instance(&self, enabled: bool) -> SamResult<MultiInstanceStatus> {
        if enabled {
            if let Ok(pids) = Win32ProcessInspector::list_roblox_pids()
                && !pids.is_empty()
            {
                let _ = self
                    .multi_instance
                    .release_singleton_handles_in_processes(&pids);
            }
            let status = self.multi_instance.set_enabled(true)?;
            self.sweeper.start(Arc::clone(&self.multi_instance));
            Ok(self.enrich_status(status))
        } else {
            self.sweeper.stop();
            let status = self.multi_instance.set_enabled(false)?;
            Ok(self.enrich_status(status))
        }
    }

    fn multi_instance_status(&self) -> MultiInstanceStatus {
        self.enrich_status(self.multi_instance.status())
    }

    fn set_cookies_773_lock(&self, enabled: bool) -> SamResult<bool> {
        self.cookies_guard.set_locked(enabled)
    }

    fn is_cookies_773_locked(&self) -> bool {
        self.cookies_guard.is_locked()
    }

    fn prepare_before_launch(&self) -> SamResult<usize> {
        if !self.multi_instance.status().enabled {
            return Ok(0);
        }
        let pids = Win32ProcessInspector::list_roblox_pids()?;
        if pids.is_empty() {
            return Ok(0);
        }
        self.multi_instance
            .release_singleton_event_handles_in_processes(&pids)
    }

    fn preferred_launcher_mode(&self) -> &'static str {
        if self.direct_exe_mode.load(Ordering::SeqCst) {
            "direct_exe"
        } else {
            "protocol"
        }
    }

    fn discover_client_channels(&self) -> Vec<ClientChannelInfo> {
        WindowsClientChannelDetector::discover(&self.custom_executables)
    }

    async fn launch_session(&self, request: &LaunchRequest) -> SamResult<LaunchedSessionHandle> {
        let _ = self.prepare_before_launch();

        if matches!(request.target, LaunchTarget::ShareLinkFallback { .. }) {
            let bundle = UniversalDeepLinkBuilder::build(&request.target)?;
            open_windows_protocol_uri(&bundle.universal_scheme_uri)?;
            return Ok(LaunchedSessionHandle {
                pid: 0,
                account_id: request.account_id,
                browser_tracker_id: request.browser_tracker_id.clone(),
                channel_label: "windows_protocol_uri".to_owned(),
                redacted_uri_preview: bundle.universal_scheme_uri,
            });
        }

        // Only close a running client matching this exact BrowserTrackerID when the ID is valid (>= 8 digits).
        if TrackerIdGuard::is_safe_for_process_matching(&request.browser_tracker_id) {
            let _ = Win32ProcessInspector::close_duplicate_tracker_sessions(
                &request.browser_tracker_id,
            );
        }

        if let Some(explicit) = &request.preferred_executable {
            return self.spawn_explicit_executable(explicit, "custom".to_owned(), request);
        }

        if self.direct_exe_mode.load(Ordering::SeqCst)
            && let Some(first) = self
                .discover_client_channels()
                .into_iter()
                .find(|c| c.available)
        {
            return self.spawn_explicit_executable(&first.executable_path, first.id, request);
        }

        // Default mode: ShellExecuteW("open", "roblox-player:1+...") — 100% compatible with Bloxstrap, Fishstrap & Official Roblox.
        let built = RobloxLaunchUriBuilder::build_now(request)?;
        let handler = detect_windows_protocol_handler();
        match open_windows_protocol_uri(built.uri.expose_secret()) {
            Ok(()) => Ok(LaunchedSessionHandle {
                pid: 0,
                account_id: request.account_id,
                browser_tracker_id: request.browser_tracker_id.clone(),
                channel_label: handler.channel_slug,
                redacted_uri_preview: built.redacted_preview,
            }),
            Err(proto_err) => {
                if let Some(first) = self
                    .discover_client_channels()
                    .into_iter()
                    .find(|c| c.available)
                {
                    return self.spawn_explicit_executable(&first.executable_path, first.id, request);
                }
                Err(proto_err)
            }
        }
    }

    fn list_running_sessions(&self) -> SamResult<Vec<RunningSessionInfo>> {
        Win32ProcessInspector::list_roblox_sessions()
    }

    fn arrange_windows(&self, monitors: &[WindowRect]) -> SamResult<usize> {
        let pids = Win32ProcessInspector::list_roblox_pids()?;
        self.window_grid.arrange_pids_on_monitors(&pids, monitors)
    }

    fn protect_secret(&self, plaintext: &[u8]) -> SamResult<Vec<u8>> {
        WindowsDpapiProtector::protect_current_user(plaintext, None)
    }

    fn unprotect_secret(&self, ciphertext: &[u8]) -> SamResult<Vec<u8>> {
        WindowsDpapiProtector::unprotect(ciphertext, None)
    }
}
