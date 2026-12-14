//! macOS platform runtime adapter supporting `open -n -a Roblox.app` multi-instance launches.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-14): Populate window_rect: None on RunningSessionInfo items.
//! - 1.0.1 (2026-12-14): Wire native macOS Keychain sealing and pgrep running session discovery.
//! - 1.0.0 (2026-12-13): Initial MacOsPlatformRuntime with multi-instance `open -n` command builder and Keychain contract.

use crate::keychain_and_autostart::MacOsKeychainManager;

use sam_core::error::{SamError, SamResult};
use sam_core::launcher::{
    ClientChannelInfo, LaunchRequest, LaunchedSessionHandle, MultiInstanceStatus,
    PlatformClientRuntime, RobloxLaunchUriBuilder, RunningSessionInfo, WindowRect,
};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

/// Command invocation plan produced for launching Roblox on macOS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacOsLaunchCommand {
    /// Executable program (`open`).
    pub program: String,
    /// Arguments passed to `open`.
    pub args: Vec<String>,
}

/// Platform runtime adapter targeting macOS desktops.
pub struct MacOsPlatformRuntime {
    app_bundle_path: PathBuf,
    multi_instance_enabled: AtomicBool,
}

impl Default for MacOsPlatformRuntime {
    fn default() -> Self {
        Self::new(PathBuf::from("/Applications/Roblox.app"))
    }
}

impl MacOsPlatformRuntime {
    /// Creates a new macOS runtime targeting `app_bundle_path`.
    pub fn new(app_bundle_path: PathBuf) -> Self {
        Self {
            app_bundle_path,
            multi_instance_enabled: AtomicBool::new(false),
        }
    }

    /// Builds the `open` command line for launching `uri` on macOS.
    /// Uses `-n` when multi-instance mode is enabled so macOS opens a separate app instance.
    pub fn build_open_command(&self, uri: &str) -> MacOsLaunchCommand {
        let mut args = Vec::new();
        if self.multi_instance_enabled.load(Ordering::SeqCst) {
            args.push("-n".to_owned());
        }
        args.push("-a".to_owned());
        args.push(self.app_bundle_path.to_string_lossy().into_owned());
        args.push("--args".to_owned());
        args.push(uri.to_owned());
        MacOsLaunchCommand {
            program: "open".to_owned(),
            args,
        }
    }
}

impl PlatformClientRuntime for MacOsPlatformRuntime {
    fn platform_id(&self) -> &'static str {
        "macos"
    }

    fn set_multi_instance(&self, enabled: bool) -> SamResult<MultiInstanceStatus> {
        self.multi_instance_enabled.store(enabled, Ordering::SeqCst);
        Ok(self.multi_instance_status())
    }

    fn multi_instance_status(&self) -> MultiInstanceStatus {
        let enabled = self.multi_instance_enabled.load(Ordering::SeqCst);
        MultiInstanceStatus {
            supported: true,
            enabled,
            singleton_guard_active: enabled,
            closed_remote_handles: 0,
        }
    }

    fn set_cookies_773_lock(&self, _enabled: bool) -> SamResult<bool> {
        Ok(false)
    }

    fn discover_client_channels(&self) -> Vec<ClientChannelInfo> {
        let available = self.app_bundle_path.exists();
        vec![ClientChannelInfo {
            id: "macos_roblox_app".to_owned(),
            display_name: "Roblox.app (macOS)".to_owned(),
            executable_path: self.app_bundle_path.clone(),
            client_settings_dir: Some(
                self.app_bundle_path
                    .join("Contents")
                    .join("MacOS")
                    .join("ClientSettings"),
            ),
            available,
        }]
    }

    async fn launch_session(&self, request: &LaunchRequest) -> SamResult<LaunchedSessionHandle> {
        let built = RobloxLaunchUriBuilder::build_now(request)?;
        if !cfg!(target_os = "macos") {
            return Err(SamError::platform_unsupported(
                "MacOsPlatformRuntime::launch_session can only spawn processes on macOS",
            ));
        }

        let cmd = self.build_open_command(built.uri.expose_secret());
        let child = Command::new(&cmd.program)
            .args(&cmd.args)
            .spawn()
            .map_err(|err| {
                SamError::process_launch(format!("Failed spawning macOS open command: {err}"))
            })?;

        Ok(LaunchedSessionHandle {
            pid: child.id(),
            account_id: request.account_id,
            browser_tracker_id: request.browser_tracker_id.clone(),
            channel_label: "macos_roblox_app".to_owned(),
            redacted_uri_preview: built.redacted_preview,
        })
    }

    fn list_running_sessions(&self) -> SamResult<Vec<RunningSessionInfo>> {
        if !cfg!(target_os = "macos") {
            return Ok(Vec::new());
        }
        let Ok(out) = Command::new("pgrep").args(["-f", "RobloxPlayer"]).output() else {
            return Ok(Vec::new());
        };
        if !out.status.success() {
            return Ok(Vec::new());
        }
        let sessions = String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|line| line.trim().parse::<u32>().ok())
            .map(|pid| RunningSessionInfo {
                pid,
                browser_tracker_id: None,
                log_file_path: None,
                window_rect: None,
                memory_mb: None,
            })
            .collect();
        Ok(sessions)
    }

    fn arrange_windows(&self, _monitors: &[WindowRect]) -> SamResult<usize> {
        Ok(0)
    }

    fn protect_secret(&self, plaintext: &[u8]) -> SamResult<Vec<u8>> {
        MacOsKeychainManager::store_secret(plaintext)?;
        Ok(b"SAM-MACOS-KEYCHAIN-V1".to_vec())
    }

    fn unprotect_secret(&self, _ciphertext: &[u8]) -> SamResult<Vec<u8>> {
        MacOsKeychainManager::load_secret()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_open_command_with_multi_instance_flag_when_enabled()
    -> Result<(), Box<dyn std::error::Error>> {
        let rt = MacOsPlatformRuntime::default();
        let single = rt.build_open_command("roblox-player:1+launchmode:play");
        assert_eq!(single.program, "open");
        assert!(!single.args.contains(&"-n".to_owned()));

        rt.set_multi_instance(true)?;
        let multi = rt.build_open_command("roblox-player:1+launchmode:play");
        assert_eq!(multi.args[0], "-n");
        assert_eq!(multi.args[1], "-a");
        assert_eq!(multi.args[2], "/Applications/Roblox.app");
        assert_eq!(multi.args[3], "--args");
        Ok(())
    }
}
