//! Concrete `PlatformClientRuntime` implementation for Windows.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-15): Support `ShareLinkFallback` and native `ShellExecuteW` protocol URI fallback when no local Roblox executable is detected.
//! - 1.0.0 (2026-12-13): Initial WindowsPlatformRuntime wiring multi-instance, 773-Fix, DPAPI, channels, inspector, and window grid.

use crate::{
    RobloxCookiesLockGuard, Win32MultiInstanceEngine, Win32ProcessInspector,
    WindowsClientChannelDetector, WindowsDpapiProtector, WindowsWindowGridManager,
    open_windows_protocol_uri,
};
use sam_core::error::{SamError, SamResult};
use sam_core::launcher::{
    ClientChannelInfo, LaunchRequest, LaunchTarget, LaunchedSessionHandle, MultiInstanceStatus,
    PlatformClientRuntime, RobloxLaunchUriBuilder, RunningSessionInfo, UniversalDeepLinkBuilder,
    WindowRect,
};
use std::path::PathBuf;
use std::process::Command;

/// Native Windows runtime coordinating multi-instance, launching, process inspection, and DPAPI.
pub struct WindowsPlatformRuntime {
    multi_instance: Win32MultiInstanceEngine,
    cookies_guard: RobloxCookiesLockGuard,
    window_grid: WindowsWindowGridManager,
    custom_executables: Vec<PathBuf>,
}

impl WindowsPlatformRuntime {
    /// Creates a new Windows runtime using default OS paths.
    pub fn new(custom_executables: Vec<PathBuf>) -> SamResult<Self> {
        let cookies_guard = RobloxCookiesLockGuard::default_location()
            .unwrap_or_else(|_| RobloxCookiesLockGuard::for_path(PathBuf::from("RobloxCookies.dat")));
        Ok(Self {
            multi_instance: Win32MultiInstanceEngine::default(),
            cookies_guard,
            window_grid: WindowsWindowGridManager::new(),
            custom_executables,
        })
    }

    /// Returns a reference to the underlying window grid manager.
    pub fn window_grid(&self) -> &WindowsWindowGridManager {
        &self.window_grid
    }
}

impl PlatformClientRuntime for WindowsPlatformRuntime {
    fn platform_id(&self) -> &'static str {
        "windows"
    }

    fn set_multi_instance(&self, enabled: bool) -> SamResult<MultiInstanceStatus> {
        let status = self.multi_instance.set_enabled(enabled)?;
        if enabled {
            let pids: Vec<u32> = Win32ProcessInspector::list_roblox_sessions()?
                .into_iter()
                .map(|s| s.pid)
                .collect();
            if !pids.is_empty() {
                let _ = self
                    .multi_instance
                    .release_singleton_handles_in_processes(&pids);
            }
        }
        Ok(status)
    }

    fn multi_instance_status(&self) -> MultiInstanceStatus {
        self.multi_instance.status()
    }

    fn set_cookies_773_lock(&self, enabled: bool) -> SamResult<bool> {
        self.cookies_guard.set_locked(enabled)
    }

    fn discover_client_channels(&self) -> Vec<ClientChannelInfo> {
        WindowsClientChannelDetector::discover(&self.custom_executables)
    }

    async fn launch_session(&self, request: &LaunchRequest) -> SamResult<LaunchedSessionHandle> {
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

        let built = RobloxLaunchUriBuilder::build_now(request)?;
        // Gracefully close any duplicate session holding the same BrowserTrackerID before spawning.
        let _ = Win32ProcessInspector::close_duplicate_tracker_sessions(
            &request.browser_tracker_id,
        );

        let exe_and_channel = if let Some(explicit) = &request.preferred_executable {
            Some((explicit.clone(), "custom".to_owned()))
        } else {
            self.discover_client_channels()
                .into_iter()
                .find(|c| c.available)
                .map(|first| (first.executable_path, first.id))
        };

        let Some((exe_path, channel_label)) = exe_and_channel else {
            open_windows_protocol_uri(built.uri.expose_secret())?;
            return Ok(LaunchedSessionHandle {
                pid: 0,
                account_id: request.account_id,
                browser_tracker_id: request.browser_tracker_id.clone(),
                channel_label: "windows_protocol_uri".to_owned(),
                redacted_uri_preview: built.redacted_preview,
            });
        };

        let child = Command::new(&exe_path)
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

    fn list_running_sessions(&self) -> SamResult<Vec<RunningSessionInfo>> {
        Win32ProcessInspector::list_roblox_sessions()
    }

    fn arrange_windows(&self, monitors: &[WindowRect]) -> SamResult<usize> {
        let pids: Vec<u32> = Win32ProcessInspector::list_roblox_sessions()?
            .into_iter()
            .map(|s| s.pid)
            .collect();
        self.window_grid.arrange_pids_on_monitors(&pids, monitors)
    }

    fn protect_secret(&self, plaintext: &[u8]) -> SamResult<Vec<u8>> {
        WindowsDpapiProtector::protect_current_user(plaintext, None)
    }

    fn unprotect_secret(&self, ciphertext: &[u8]) -> SamResult<Vec<u8>> {
        WindowsDpapiProtector::unprotect(ciphertext, None)
    }
}
