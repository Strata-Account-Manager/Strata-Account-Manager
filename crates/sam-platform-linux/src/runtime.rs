//! Linux platform runtime adapter integrating Sober Flatpak (`org.vinegarhq.Sober`) and XDG URI handlers.
//!
//! @version 1.0.3
//! Changelog:
//! - 1.0.3 (2026-12-15): Route Sober Flatpak & `ShareLinkFallback` launches through universal `roblox://` deep links with clean `xdg-open` fallback.
//! - 1.0.2 (2026-12-14): Populate window_rect: None on RunningSessionInfo items.
//! - 1.0.1 (2026-12-14): Wire Linux Secret Service sealing and pgrep Sober/Roblox session discovery.
//! - 1.0.0 (2026-12-13): Initial LinuxPlatformRuntime with Sober Flatpak command builder and channel discovery.

use crate::keyring_and_autostart::LinuxSecretServiceManager;

use sam_core::error::{SamError, SamResult};
use sam_core::launcher::{
    ClientChannelInfo, LaunchRequest, LaunchTarget, LaunchedSessionHandle, MultiInstanceStatus,
    PlatformClientRuntime, RobloxLaunchUriBuilder, RunningSessionInfo, UniversalDeepLinkBuilder,
    WindowRect,
};
use std::path::PathBuf;
use std::process::Command;

/// Official Sober Flatpak application ID on Linux.
pub const SOBER_FLATPAK_ID: &str = "org.vinegarhq.Sober";

/// Command invocation plan built for launching Roblox on Linux.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinuxLaunchCommand {
    /// Executable program (`flatpak` or `xdg-open`).
    pub program: String,
    /// Arguments passed to the launcher program.
    pub args: Vec<String>,
}

/// Platform runtime adapter targeting Linux desktops (Sober Flatpak & XDG handlers).
pub struct LinuxPlatformRuntime {
    prefer_sober_flatpak: bool,
    sober_config_root: PathBuf,
}

impl Default for LinuxPlatformRuntime {
    fn default() -> Self {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/tmp"));
        Self::new(
            true,
            home.join(".var")
                .join("app")
                .join(SOBER_FLATPAK_ID)
                .join("config")
                .join("sober"),
        )
    }
}

impl LinuxPlatformRuntime {
    /// Creates a Linux runtime with configurable Sober preference and config root.
    pub fn new(prefer_sober_flatpak: bool, sober_config_root: PathBuf) -> Self {
        Self {
            prefer_sober_flatpak,
            sober_config_root,
        }
    }

    /// Builds the command vector to launch `uri` via Sober Flatpak or fallback `xdg-open`.
    pub fn build_launch_command(&self, uri: &str) -> LinuxLaunchCommand {
        if self.prefer_sober_flatpak {
            LinuxLaunchCommand {
                program: "flatpak".to_owned(),
                args: vec![
                    "run".to_owned(),
                    SOBER_FLATPAK_ID.to_owned(),
                    uri.to_owned(),
                ],
            }
        } else {
            LinuxLaunchCommand {
                program: "xdg-open".to_owned(),
                args: vec![uri.to_owned()],
            }
        }
    }
}

impl PlatformClientRuntime for LinuxPlatformRuntime {
    fn platform_id(&self) -> &'static str {
        "linux"
    }

    fn set_multi_instance(&self, _enabled: bool) -> SamResult<MultiInstanceStatus> {
        Ok(self.multi_instance_status())
    }

    fn multi_instance_status(&self) -> MultiInstanceStatus {
        MultiInstanceStatus {
            supported: false,
            enabled: false,
            singleton_guard_active: false,
            closed_remote_handles: 0,
        }
    }

    fn set_cookies_773_lock(&self, _enabled: bool) -> SamResult<bool> {
        Ok(false)
    }

    fn discover_client_channels(&self) -> Vec<ClientChannelInfo> {
        let sober_present = self.sober_config_root.exists();
        vec![
            ClientChannelInfo {
                id: "linux_sober_flatpak".to_owned(),
                display_name: "Sober (Flatpak)".to_owned(),
                executable_path: PathBuf::from(SOBER_FLATPAK_ID),
                client_settings_dir: Some(self.sober_config_root.clone()),
                available: sober_present,
            },
            ClientChannelInfo {
                id: "linux_xdg_uri".to_owned(),
                display_name: "System URI Handler (xdg-open)".to_owned(),
                executable_path: PathBuf::from("xdg-open"),
                client_settings_dir: None,
                available: cfg!(target_os = "linux"),
            },
        ]
    }

    async fn launch_session(&self, request: &LaunchRequest) -> SamResult<LaunchedSessionHandle> {
        let (launch_uri, preview) = if self.prefer_sober_flatpak
            || matches!(request.target, LaunchTarget::ShareLinkFallback { .. })
        {
            let bundle = UniversalDeepLinkBuilder::build(&request.target)?;
            (
                bundle.universal_scheme_uri.clone(),
                bundle.universal_scheme_uri,
            )
        } else {
            let built = RobloxLaunchUriBuilder::build_now(request)?;
            (
                built.uri.expose_secret().to_owned(),
                built.redacted_preview,
            )
        };

        if !cfg!(target_os = "linux") {
            return Err(SamError::platform_unsupported(
                "LinuxPlatformRuntime::launch_session can only spawn processes on Linux",
            ));
        }

        let cmd = self.build_launch_command(&launch_uri);
        let (child, channel_label) = match Command::new(&cmd.program).args(&cmd.args).spawn() {
            Ok(c) => (
                c,
                if self.prefer_sober_flatpak {
                    "linux_sober_flatpak".to_owned()
                } else {
                    "linux_xdg_uri".to_owned()
                },
            ),
            Err(primary_err) if self.prefer_sober_flatpak => {
                let fallback = Command::new("xdg-open").arg(&launch_uri).spawn().map_err(|fb_err| {
                    SamError::process_launch(format!(
                        "Failed spawning Sober Flatpak ({primary_err}) and xdg-open fallback ({fb_err})"
                    ))
                })?;
                (fallback, "linux_xdg_uri".to_owned())
            }
            Err(err) => {
                return Err(SamError::process_launch(format!(
                    "Failed spawning '{}': {err}",
                    cmd.program
                )));
            }
        };

        Ok(LaunchedSessionHandle {
            pid: child.id(),
            account_id: request.account_id,
            browser_tracker_id: request.browser_tracker_id.clone(),
            channel_label,
            redacted_uri_preview: preview,
        })
    }

    fn list_running_sessions(&self) -> SamResult<Vec<RunningSessionInfo>> {
        if !cfg!(target_os = "linux") {
            return Ok(Vec::new());
        }
        let Ok(out) = Command::new("pgrep").args(["-f", "sober|Roblox"]).output() else {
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
        LinuxSecretServiceManager::store_secret(plaintext)?;
        Ok(b"SAM-LINUX-KEYRING-V1".to_vec())
    }

    fn unprotect_secret(&self, _ciphertext: &[u8]) -> SamResult<Vec<u8>> {
        LinuxSecretServiceManager::load_secret()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_sober_flatpak_and_xdg_launch_commands() {
        let sober = LinuxPlatformRuntime::new(true, PathBuf::from("/tmp/sober"));
        let cmd = sober.build_launch_command("roblox-player:1+launchmode:play");
        assert_eq!(cmd.program, "flatpak");
        assert_eq!(
            cmd.args,
            vec!["run", SOBER_FLATPAK_ID, "roblox-player:1+launchmode:play"]
        );

        let xdg = LinuxPlatformRuntime::new(false, PathBuf::from("/tmp/sober"));
        let cmd2 = xdg.build_launch_command("roblox-player:1+launchmode:play");
        assert_eq!(cmd2.program, "xdg-open");
        assert_eq!(cmd2.args, vec!["roblox-player:1+launchmode:play"]);
    }
}
