//! Linux platform runtime adapter integrating Sober Flatpak (`org.vinegarhq.Sober`) Multi-Instance
//! isolated `$HOME` profiles and XDG URI handlers.
//!
//! @version 1.0.4
//! Changelog:
//! - 1.0.4 (2026-12-16): Enable real Linux Sober Multi-Instance (`supported: true` when Sober Flatpak is detected) via `SoberProfileManager`, per-account isolated `$HOME` + `--filesystem`, read-only APK asset sharing, and `with_data_dir`.
//! - 1.0.3 (2026-12-15): Route Sober Flatpak & `ShareLinkFallback` launches through universal `roblox://` deep links with clean `xdg-open` fallback.
//! - 1.0.2 (2026-12-14): Populate window_rect: None on RunningSessionInfo items.
//! - 1.0.1 (2026-12-14): Wire Linux Secret Service sealing and pgrep Sober/Roblox session discovery.
//! - 1.0.0 (2026-12-13): Initial LinuxPlatformRuntime with Sober Flatpak command builder and channel discovery.

use crate::keyring_and_autostart::LinuxSecretServiceManager;
use crate::sober_profiles::{
    SOBER_FLATPAK_ID, SoberLaunchPlan, SoberProfileManager, SoberProfileSummary,
    detect_sober_flatpak,
};

use sam_core::error::{SamError, SamResult};
use sam_core::launcher::{
    ClientChannelInfo, LaunchRequest, LaunchTarget, LaunchedSessionHandle, MultiInstanceStatus,
    PlatformClientRuntime, RobloxLaunchUriBuilder, RunningSessionInfo, UniversalDeepLinkBuilder,
    WindowRect,
};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

/// Command invocation plan built for launching Roblox on Linux.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinuxLaunchCommand {
    /// Executable program (`flatpak` or `xdg-open`).
    pub program: String,
    /// Arguments passed to the launcher program.
    pub args: Vec<String>,
    /// Optional environment variable overrides (for example isolated `HOME`).
    pub env_overrides: Vec<(String, String)>,
}

/// Platform runtime adapter targeting Linux desktops (Sober Flatpak & XDG handlers).
pub struct LinuxPlatformRuntime {
    prefer_sober_flatpak: bool,
    sober_config_root: PathBuf,
    profile_manager: SoberProfileManager,
    multi_instance_enabled: AtomicBool,
}

impl Default for LinuxPlatformRuntime {
    fn default() -> Self {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/tmp"));
        let cfg = home.join(".var/app").join(SOBER_FLATPAK_ID).join("config/sober");
        Self::new_with_profiles(true, cfg, std::env::temp_dir().join("sam-linux-sober-profiles"), home)
    }
}

impl LinuxPlatformRuntime {
    /// Creates a Linux runtime storing isolated Sober profiles under `<data_dir>/linux_sober_profiles/`.
    pub fn with_data_dir(data_dir: PathBuf) -> Self {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/tmp"));
        let cfg = home.join(".var/app").join(SOBER_FLATPAK_ID).join("config/sober");
        Self::new_with_profiles(true, cfg, data_dir.join("linux_sober_profiles"), home)
    }

    /// Creates a Linux runtime with configurable Sober preference and config root.
    pub fn new(prefer_sober_flatpak: bool, sober_config_root: PathBuf) -> Self {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/tmp"));
        Self::new_with_profiles(prefer_sober_flatpak, sober_config_root, std::env::temp_dir().join("sam-linux-sober-profiles"), home)
    }

    /// Creates a Linux runtime with explicit Sober profile storage and host home roots.
    pub fn new_with_profiles(
        prefer_sober_flatpak: bool,
        sober_config_root: PathBuf,
        profiles_root: PathBuf,
        host_home: PathBuf,
    ) -> Self {
        Self {
            prefer_sober_flatpak,
            sober_config_root,
            profile_manager: SoberProfileManager::new(profiles_root, host_home),
            multi_instance_enabled: AtomicBool::new(false),
        }
    }

    /// Returns `true` when Sober Flatpak is installed (`flatpak info`) or configured locally.
    pub fn is_sober_available(&self) -> bool {
        detect_sober_flatpak().is_some() || self.sober_config_root.exists()
    }

    /// Lists isolated Sober profiles stored under `SAMData/linux_sober_profiles/`.
    pub fn list_sober_profiles(&self) -> Vec<SoberProfileSummary> { self.profile_manager.list_profiles() }

    /// Deletes a single isolated Sober profile directory by validated `profile_id`.
    pub fn delete_sober_profile(&self, profile_id: &str) -> SamResult<bool> { self.profile_manager.delete_profile(profile_id) }

    /// Builds the command vector to launch `uri` via Sober Flatpak or fallback `xdg-open`.
    pub fn build_launch_command(&self, uri: &str) -> LinuxLaunchCommand {
        if self.prefer_sober_flatpak {
            LinuxLaunchCommand {
                program: "flatpak".to_owned(),
                args: vec!["run".to_owned(), SOBER_FLATPAK_ID.to_owned(), uri.to_owned()],
                env_overrides: Vec::new(),
            }
        } else {
            LinuxLaunchCommand {
                program: "xdg-open".to_owned(),
                args: vec![uri.to_owned()],
                env_overrides: Vec::new(),
            }
        }
    }

    /// Prepares an isolated `$HOME` profile for `account_id_str` and builds its Flatpak launch plan.
    pub fn build_isolated_sober_command(&self, account_id_str: &str, uri: &str) -> SamResult<LinuxLaunchCommand> {
        let id = SoberProfileManager::profile_id_for_account_str(account_id_str);
        let prepared = self.profile_manager.prepare_profile(&id)?;
        let SoberLaunchPlan { program, args, env_overrides } = SoberProfileManager::build_isolated_launch_plan(&prepared, uri);
        Ok(LinuxLaunchCommand { program, args, env_overrides })
    }
}

impl PlatformClientRuntime for LinuxPlatformRuntime {
    fn platform_id(&self) -> &'static str { "linux" }

    fn set_multi_instance(&self, enabled: bool) -> SamResult<MultiInstanceStatus> {
        if enabled && !self.is_sober_available() {
            return Err(SamError::platform_unsupported(
                "Sober Flatpak (org.vinegarhq.Sober) was not detected. Install it via `flatpak install flathub org.vinegarhq.Sober` to enable Linux Multi-Instance.",
            ));
        }
        self.multi_instance_enabled.store(enabled, Ordering::SeqCst);
        Ok(self.multi_instance_status())
    }

    fn multi_instance_status(&self) -> MultiInstanceStatus {
        let supported = self.is_sober_available();
        let enabled = supported && self.multi_instance_enabled.load(Ordering::SeqCst);
        let handler = match (supported, enabled) {
            (true, true) => "Sober Flatpak (Isolated $HOME Profiles)",
            (true, false) => "Sober (Flatpak)",
            (false, _) => "System URI Handler (xdg-open)",
        };
        MultiInstanceStatus {
            supported,
            enabled,
            singleton_guard_active: enabled,
            closed_remote_handles: 0,
            cookies_773_locked: false,
            active_handler: Some(handler.to_owned()),
            warning: None,
        }
    }

    fn set_cookies_773_lock(&self, _enabled: bool) -> SamResult<bool> { Ok(false) }

    fn preferred_launcher_mode(&self) -> &'static str {
        if self.multi_instance_enabled.load(Ordering::SeqCst) && self.is_sober_available() {
            "linux_sober_isolated"
        } else if self.prefer_sober_flatpak && self.is_sober_available() {
            "linux_sober_flatpak"
        } else {
            "linux_xdg_uri"
        }
    }

    fn discover_client_channels(&self) -> Vec<ClientChannelInfo> {
        vec![
            ClientChannelInfo {
                id: "linux_sober_flatpak".to_owned(),
                display_name: "Sober (Flatpak)".to_owned(),
                executable_path: PathBuf::from(SOBER_FLATPAK_ID),
                client_settings_dir: Some(self.sober_config_root.clone()),
                available: self.is_sober_available(),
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
            let b = UniversalDeepLinkBuilder::build(&request.target)?;
            (b.universal_scheme_uri.clone(), b.universal_scheme_uri)
        } else {
            let b = RobloxLaunchUriBuilder::build_now(request)?;
            (b.uri.expose_secret().to_owned(), b.redacted_preview)
        };
        if !cfg!(target_os = "linux") {
            return Err(SamError::platform_unsupported(
                "LinuxPlatformRuntime::launch_session can only spawn processes on Linux",
            ));
        }
        let isolated = self.multi_instance_enabled.load(Ordering::SeqCst)
            && self.prefer_sober_flatpak
            && self.is_sober_available();
        let cmd = if isolated {
            self.build_isolated_sober_command(&request.account_id.to_string(), &launch_uri)?
        } else {
            self.build_launch_command(&launch_uri)
        };
        let mut proc_cmd = Command::new(&cmd.program);
        proc_cmd.args(&cmd.args);
        for (k, v) in &cmd.env_overrides {
            proc_cmd.env(k, v);
        }
        let (child, channel_label) = match proc_cmd.spawn() {
            Ok(c) => (
                c,
                if isolated { "linux_sober_isolated" } else if self.prefer_sober_flatpak { "linux_sober_flatpak" } else { "linux_xdg_uri" }.to_owned(),
            ),
            Err(primary_err) if self.prefer_sober_flatpak => {
                let fb = Command::new("xdg-open").arg(&launch_uri).spawn().map_err(|fb_err| {
                    SamError::process_launch(format!("Failed spawning Sober Flatpak ({primary_err}) and xdg-open fallback ({fb_err})"))
                })?;
                (fb, "linux_xdg_uri".to_owned())
            }
            Err(err) => return Err(SamError::process_launch(format!("Failed spawning '{}': {err}", cmd.program))),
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
        if !cfg!(target_os = "linux") { return Ok(Vec::new()); }
        let Ok(out) = Command::new("pgrep").args(["-f", "sober|Roblox"]).output() else { return Ok(Vec::new()); };
        if !out.status.success() { return Ok(Vec::new()); }
        Ok(String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|line| line.trim().parse::<u32>().ok())
            .map(|pid| RunningSessionInfo { pid, browser_tracker_id: None, log_file_path: None, window_rect: None, memory_mb: None })
            .collect())
    }

    fn arrange_windows(&self, _monitors: &[WindowRect]) -> SamResult<usize> { Ok(0) }
    fn protect_secret(&self, plaintext: &[u8]) -> SamResult<Vec<u8>> {
        LinuxSecretServiceManager::store_secret(plaintext)?;
        Ok(b"SAM-LINUX-KEYRING-V1".to_vec())
    }
    fn unprotect_secret(&self, _ciphertext: &[u8]) -> SamResult<Vec<u8>> { LinuxSecretServiceManager::load_secret() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_sober_flatpak_isolated_and_xdg_launch_commands()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = std::env::temp_dir().join(format!("sam-linux-rt-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let cfg_root = root.join("sober_cfg");
        std::fs::create_dir_all(&cfg_root)?;

        let sober = LinuxPlatformRuntime::new_with_profiles(
            true,
            cfg_root,
            root.join("profiles"),
            root.join("home"),
        );
        let st = sober.set_multi_instance(true)?;
        assert!(st.supported);
        assert!(st.enabled);

        let isolated = sober.build_isolated_sober_command(
            "11223344-5566-7788-99aa-bbccddeeff00",
            "roblox://experiences/start?placeId=1818",
        )?;
        assert_eq!(isolated.program, "flatpak");
        assert!(isolated.args.iter().any(|a| a.starts_with("--filesystem=")));
        assert!(isolated.args.iter().any(|a| a.starts_with("--env=HOME=")));
        assert_eq!(isolated.env_overrides.len(), 1);

        let xdg = LinuxPlatformRuntime::new(false, PathBuf::from("/tmp/sober"));
        let cmd2 = xdg.build_launch_command("roblox://experiences/start?placeId=1818");
        assert_eq!(cmd2.program, "xdg-open");
        assert_eq!(cmd2.args, vec!["roblox://experiences/start?placeId=1818"]);

        let _ = std::fs::remove_dir_all(&root);
        Ok(())
    }
}
