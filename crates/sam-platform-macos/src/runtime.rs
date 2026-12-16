//! macOS platform runtime adapter supporting APFS CoW slot cloning and POSIX semaphore cleanup.
//!
//! @version 1.0.4
//! Changelog:
//! - 1.0.4 (2026-12-16): Wire `MacOsSlotCloner` (APFS CoW + Xcode CLT pre-check), `unlink_roblox_singleton_semaphore`, `~/Applications/Roblox.app` discovery, `with_data_dir`, and `prepare_before_launch`.
//! - 1.0.3 (2026-12-15): Deliver launch URIs directly via Launch Services (`open [-n] [-a Roblox.app] <uri>`) without `--args`, and support `ShareLinkFallback` universal URIs.
//! - 1.0.2 (2026-12-14): Populate window_rect: None on RunningSessionInfo items.
//! - 1.0.1 (2026-12-14): Wire native macOS Keychain sealing and pgrep running session discovery.
//! - 1.0.0 (2026-12-13): Initial MacOsPlatformRuntime with multi-instance `open -n` command builder and Keychain contract.

use crate::deep_link_launcher::build_macos_launch_args;
use crate::keychain_and_autostart::MacOsKeychainManager;
use crate::semaphore_guard::unlink_roblox_singleton_semaphore;
use crate::slot_cloner::{MacOsSlotCloner, discover_roblox_app_bundle};

use sam_core::error::{SamError, SamResult};
use sam_core::launcher::{
    ClientChannelInfo, LaunchRequest, LaunchTarget, LaunchedSessionHandle, MultiInstanceStatus,
    PlatformClientRuntime, RobloxLaunchUriBuilder, RunningSessionInfo, UniversalDeepLinkBuilder,
    WindowRect,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// Command invocation plan produced for launching Roblox on macOS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacOsLaunchCommand {
    /// Executable program (`open`).
    pub program: String,
    /// Arguments passed to `open`.
    pub args: Vec<String>,
}

/// Platform runtime adapter targeting macOS desktops (Apple Silicon arm64 & Intel x64).
pub struct MacOsPlatformRuntime {
    app_bundle_path: PathBuf,
    slot_cloner: MacOsSlotCloner,
    multi_instance_enabled: AtomicBool,
    account_slots: Mutex<HashMap<String, usize>>,
    last_warning: Mutex<Option<String>>,
}

impl Default for MacOsPlatformRuntime {
    fn default() -> Self {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let app = discover_roblox_app_bundle(home.as_deref())
            .unwrap_or_else(|| PathBuf::from("/Applications/Roblox.app"));
        let default_instances = std::env::temp_dir().join("sam-macos-instances");
        Self::new_with_instances_root(app, default_instances)
    }
}

impl MacOsPlatformRuntime {
    /// Creates a new macOS runtime storing APFS slot clones under `<data_dir>/macos_instances/`.
    pub fn with_data_dir(data_dir: PathBuf) -> Self {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let app = discover_roblox_app_bundle(home.as_deref())
            .unwrap_or_else(|| PathBuf::from("/Applications/Roblox.app"));
        Self::new_with_instances_root(app, data_dir.join("macos_instances"))
    }

    /// Creates a new macOS runtime targeting an explicit `app_bundle_path`.
    pub fn new(app_bundle_path: PathBuf) -> Self {
        Self::new_with_instances_root(
            app_bundle_path,
            std::env::temp_dir().join("sam-macos-instances"),
        )
    }

    /// Creates a new macOS runtime with explicit bundle and APFS clone storage directories.
    pub fn new_with_instances_root(app_bundle_path: PathBuf, instances_root: PathBuf) -> Self {
        Self {
            app_bundle_path,
            slot_cloner: MacOsSlotCloner::new(instances_root),
            multi_instance_enabled: AtomicBool::new(false),
            account_slots: Mutex::new(HashMap::new()),
            last_warning: Mutex::new(None),
        }
    }

    /// Returns the discovered source `Roblox.app` path.
    pub fn app_bundle_path(&self) -> &Path { &self.app_bundle_path }

    /// Removes all cloned APFS `slot_*` bundles and returns the number of removed directories.
    pub fn cleanup_cloned_slots(&self) -> SamResult<usize> {
        if let Ok(mut map) = self.account_slots.lock() { map.clear(); }
        self.slot_cloner.cleanup_all_slots()
    }

    /// Returns the current number of cached APFS slot clones on disk.
    pub fn cloned_slot_count(&self) -> usize { self.slot_cloner.slot_count() }

    /// Builds the Launch Services `open` command line for `bundle_path` and `uri`.
    pub fn build_open_command_for_bundle(&self, bundle_path: &Path, uri: &str) -> MacOsLaunchCommand {
        let multi = self.multi_instance_enabled.load(Ordering::SeqCst);
        MacOsLaunchCommand { program: "open".to_owned(), args: build_macos_launch_args(bundle_path, uri, multi) }
    }

    /// Builds the Launch Services `open` command line targeting the primary `Roblox.app`.
    pub fn build_open_command(&self, uri: &str) -> MacOsLaunchCommand {
        self.build_open_command_for_bundle(&self.app_bundle_path, uri)
    }

    fn assign_slot_for_account(&self, account_key: &str) -> usize {
        let Ok(mut slots) = self.account_slots.lock() else { return 0; };
        if let Some(&existing) = slots.get(account_key) { return existing; }
        let next = slots.len();
        slots.insert(account_key.to_owned(), next);
        next
    }
}

impl PlatformClientRuntime for MacOsPlatformRuntime {
    fn platform_id(&self) -> &'static str { "macos" }

    fn set_multi_instance(&self, enabled: bool) -> SamResult<MultiInstanceStatus> {
        self.multi_instance_enabled.store(enabled, Ordering::SeqCst);
        if enabled {
            let _ = unlink_roblox_singleton_semaphore();
            if cfg!(target_os = "macos") && !MacOsSlotCloner::is_codesign_available()
                && let Ok(mut w) = self.last_warning.lock()
            {
                *w = Some("Xcode Command Line Tools are not installed (`xcode-select --install`). Cloned slots will keep the original signature without patching Info.plist.".to_owned());
            }
        } else if let Ok(mut w) = self.last_warning.lock() {
            *w = None;
        }
        Ok(self.multi_instance_status())
    }

    fn multi_instance_status(&self) -> MultiInstanceStatus {
        let enabled = self.multi_instance_enabled.load(Ordering::SeqCst);
        MultiInstanceStatus {
            supported: true,
            enabled,
            singleton_guard_active: enabled,
            closed_remote_handles: 0,
            cookies_773_locked: false,
            active_handler: Some(if enabled { "Roblox.app (APFS CoW + Semaphore Unlink)" } else { "Roblox.app (Launch Services)" }.to_owned()),
            warning: self.last_warning.lock().ok().and_then(|g| g.clone()),
        }
    }

    fn set_cookies_773_lock(&self, _enabled: bool) -> SamResult<bool> { Ok(false) }

    fn prepare_before_launch(&self) -> SamResult<usize> {
        if !self.multi_instance_enabled.load(Ordering::SeqCst) { return Ok(0); }
        Ok(usize::from(unlink_roblox_singleton_semaphore().unwrap_or(false)))
    }

    fn preferred_launcher_mode(&self) -> &'static str {
        if self.multi_instance_enabled.load(Ordering::SeqCst) { "macos_apfs_multi" } else { "macos_launch_services" }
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
        let _ = self.prepare_before_launch();

        let (launch_uri, preview, mut channel_label) =
            if matches!(request.target, LaunchTarget::ShareLinkFallback { .. }) {
                let bundle = UniversalDeepLinkBuilder::build(&request.target)?;
                (
                    bundle.universal_scheme_uri.clone(),
                    bundle.universal_scheme_uri,
                    "macos_launch_services".to_owned(),
                )
            } else {
                let built = RobloxLaunchUriBuilder::build_now(request)?;
                (
                    built.uri.expose_secret().to_owned(),
                    built.redacted_preview,
                    "macos_roblox_app".to_owned(),
                )
            };

        if !cfg!(target_os = "macos") {
            return Err(SamError::platform_unsupported(
                "MacOsPlatformRuntime::launch_session can only spawn processes on macOS",
            ));
        }

        let target_bundle = if self.multi_instance_enabled.load(Ordering::SeqCst) {
            let slot_idx = self.assign_slot_for_account(&request.account_id.to_string());
            if slot_idx == 0 {
                self.app_bundle_path.clone()
            } else {
                let cloned = self.slot_cloner.ensure_slot(slot_idx, &self.app_bundle_path)?;
                if let Some(warn) = cloned.warning
                    && let Ok(mut w) = self.last_warning.lock()
                {
                    *w = Some(warn);
                }
                channel_label = format!("macos_apfs_slot_{slot_idx}");
                cloned.bundle_path
            }
        } else {
            self.app_bundle_path.clone()
        };

        let cmd = self.build_open_command_for_bundle(&target_bundle, &launch_uri);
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
            channel_label,
            redacted_uri_preview: preview,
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

        let status = rt.set_multi_instance(true)?;
        assert!(status.supported);
        assert!(status.enabled);
        assert_eq!(rt.preferred_launcher_mode(), "macos_apfs_multi");

        let multi = rt.build_open_command("roblox-player:1+launchmode:play");
        assert_eq!(multi.args[0], "-n");
        assert!(!multi.args.contains(&"--args".to_owned()));
        assert_eq!(
            multi.args.last().map(String::as_str),
            Some("roblox-player:1+launchmode:play")
        );
        Ok(())
    }
}
