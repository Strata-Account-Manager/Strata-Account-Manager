//! External Chromium browser launcher with paired CLI flags, Chrome 137+ CDP fallback, and two-way storage sync.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-16): Wire ChromiumBrowserDiscovery, paired --disable-extensions-except + --load-extension with normalized forward slashes, Chrome 137+ CDP runtime loading, and safe two-way ExtensionStorageSync (Local, Sync, IndexedDB).
//! - 1.0.1 (2026-12-14): Annotate `candidates: Vec<PathBuf>` so Android and iOS targets compile without E0282.
//! - 1.0.0 (2026-12-13): Initial ExternalChromiumLauncher with isolated user-data-dir, proxy flag, extension loading, and safe post-exit storage sync.

use crate::browser::chromium_discovery::{
    ChromiumBrowserDiscovery, DetectedChromiumBrowser, ExtensionLoadSupport,
};
use sam_core::error::{SamError, SamResult};
use sam_core::extensions::{ExtensionStorageSync, StorageSyncReport, normalize_launch_path};
use std::fs;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use uuid::Uuid;

/// Configuration for launching an isolated external Chromium browser session.
#[derive(Debug, Clone)]
pub struct ExternalBrowserLaunchOptions {
    /// Account identifier isolating `--user-data-dir`.
    pub account_id: Uuid,
    /// Target startup URL (for example, `https://www.roblox.com/home`).
    pub start_url: String,
    /// Optional local proxy server endpoint (`http://127.0.0.1:<port>`).
    pub proxy_server: Option<String>,
    /// Root folder storing per-account browser profiles (`SAMData/profiles`).
    pub profiles_root: PathBuf,
    /// Shared extension storage root (`SAMData/ExtensionStorageShared`).
    pub shared_storage_root: Option<PathBuf>,
    /// Pre-validated canonical unpacked extension launch paths (forward-slash normalized).
    pub extension_launch_paths: Vec<String>,
}

/// Constructed Chromium command line ready for execution, logging, or inspection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChromiumCommandSpec {
    /// Selected browser descriptor (brand, version, capability).
    pub browser: DetectedChromiumBrowser,
    /// Browser binary path.
    pub executable: PathBuf,
    /// Arguments passed to Chromium.
    pub args: Vec<String>,
    /// Isolated user data directory for this account.
    pub profile_dir: PathBuf,
    /// Optional loopback CDP port allocated when launching Google Chrome 137+ with extensions.
    pub cdp_debug_port: Option<u16>,
    /// Extension paths scheduled for CDP `Extensions.loadUnpacked` after spawn.
    pub cdp_extension_paths: Vec<String>,
}

/// Launches external Chromium browsers with strict per-account isolation, proxy routing, and two-way storage sync.
pub struct ExternalChromiumLauncher;

impl ExternalChromiumLauncher {
    /// Discovers installed Chromium-family browsers ranked by extension compatibility.
    pub fn discover_browsers(custom_exe_path: Option<&str>) -> Vec<DetectedChromiumBrowser> {
        ChromiumBrowserDiscovery::discover_all(custom_exe_path)
    }

    /// Builds an isolated Chromium launch specification, choosing paired CLI flags or Chrome 137+ CDP mode.
    pub fn build_command(
        browser: DetectedChromiumBrowser,
        options: &ExternalBrowserLaunchOptions,
    ) -> SamResult<ChromiumCommandSpec> {
        let profile_dir = options
            .profiles_root
            .join(format!("chromium_{}", options.account_id.simple()));
        fs::create_dir_all(&profile_dir)?;

        let profile_arg = normalize_launch_path(&profile_dir);
        let mut args = vec![
            format!("--user-data-dir={profile_arg}"),
            "--no-first-run".to_owned(),
            "--no-default-browser-check".to_owned(),
        ];

        if let Some(proxy) = options
            .proxy_server
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            args.push(format!("--proxy-server={proxy}"));
        }

        let clean_ext_paths: Vec<String> = options
            .extension_launch_paths
            .iter()
            .map(|p| normalize_launch_path(Path::new(p)))
            .filter(|p| !p.is_empty())
            .collect();

        let mut cdp_debug_port = None;
        let mut cdp_extension_paths = Vec::new();

        if !clean_ext_paths.is_empty() {
            match browser.load_support {
                ExtensionLoadSupport::CliFlagsSupported | ExtensionLoadSupport::CustomUnverified => {
                    let joined = clean_ext_paths.join(",");
                    args.push(format!("--disable-extensions-except={joined}"));
                    args.push(format!("--load-extension={joined}"));
                }
                ExtensionLoadSupport::Chrome137CdpFallback => {
                    // Branded Google Chrome 137+ ignores --load-extension; enable isolated loopback CDP loading.
                    let port = allocate_ephemeral_loopback_port()?;
                    args.push(format!("--remote-debugging-port={port}"));
                    args.push("--enable-unsafe-extension-debugging".to_owned());
                    cdp_debug_port = Some(port);
                    cdp_extension_paths = clean_ext_paths;
                }
            }
        }

        args.push(options.start_url.clone());

        Ok(ChromiumCommandSpec {
            executable: PathBuf::from(&browser.path),
            browser,
            args,
            profile_dir,
            cdp_debug_port,
            cdp_extension_paths,
        })
    }

    /// Runs Direction-1 extension storage sync (`SAMData/ExtensionStorageShared` -> `<profile>/Default/`)
    /// before spawning Chromium.
    pub fn sync_storage_before_launch(
        shared_storage_root: &Path,
        profile_dir: &Path,
    ) -> SamResult<StorageSyncReport> {
        ExtensionStorageSync::sync_shared_into_profile(shared_storage_root, profile_dir)
    }

    /// Spawns Chromium using `spec`.
    pub fn spawn(spec: &ChromiumCommandSpec) -> SamResult<Child> {
        Command::new(&spec.executable)
            .args(&spec.args)
            .spawn()
            .map_err(|err| {
                SamError::process_launch(format!(
                    "Failed launching external browser '{}': {err}",
                    spec.executable.display()
                ))
            })
    }

    /// Awaits clean browser exit and runs Direction-2 extension storage sync (`<profile>/Default/` -> shared store).
    pub fn wait_and_sync_storage_after_exit(
        mut child: Child,
        profile_dir: &Path,
        shared_storage_root: &Path,
    ) -> SamResult<StorageSyncReport> {
        let _status = child.wait().map_err(|err| {
            SamError::process_launch(format!("Failed awaiting external browser exit: {err}"))
        })?;
        ExtensionStorageSync::sync_profile_into_shared(profile_dir, shared_storage_root)
    }
}

fn allocate_ephemeral_loopback_port() -> SamResult<u16> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|err| {
        SamError::network(format!("Failed reserving loopback CDP port for Chrome 137+: {err}"))
    })?;
    let port = listener
        .local_addr()
        .map_err(|err| SamError::network(format!("Failed inspecting reserved CDP port: {err}")))?
        .port();
    drop(listener);
    Ok(port)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::chromium_discovery::ChromiumBrand;
    use tempfile::tempdir;

    #[test]
    fn builds_paired_extension_flags_for_edge_and_cdp_flags_for_chrome_137()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let ext_a = dir.path().join("ext_a");
        fs::create_dir_all(&ext_a)?;

        let edge = DetectedChromiumBrowser {
            path: "msedge.exe".to_owned(),
            display_name: "Microsoft Edge".to_owned(),
            brand: ChromiumBrand::Edge,
            version: Some("137.0.0.0".to_owned()),
            major_version: Some(137),
            load_support: ExtensionLoadSupport::CliFlagsSupported,
            support_note: String::new(),
            priority_rank: 25,
            is_custom: false,
        };
        let opts = ExternalBrowserLaunchOptions {
            account_id: Uuid::new_v4(),
            start_url: "https://www.roblox.com/login".to_owned(),
            proxy_server: Some("http://127.0.0.1:49200".to_owned()),
            profiles_root: dir.path().join("profiles"),
            shared_storage_root: Some(dir.path().join("ExtensionStorageShared")),
            extension_launch_paths: vec![ext_a.display().to_string()],
        };
        let edge_spec = ExternalChromiumLauncher::build_command(edge, &opts)?;
        assert!(edge_spec.args.iter().any(|a| a.starts_with("--disable-extensions-except=")));
        assert!(edge_spec.args.iter().any(|a| a.starts_with("--load-extension=")));
        assert!(edge_spec.args.iter().all(|a| !a.starts_with("--load-extension=") || !a.contains('\\')));
        assert!(edge_spec.cdp_debug_port.is_none());

        let chrome138 = DetectedChromiumBrowser {
            path: "chrome.exe".to_owned(),
            display_name: "Google Chrome v138.0.0.0".to_owned(),
            brand: ChromiumBrand::GoogleChrome,
            version: Some("138.0.0.0".to_owned()),
            major_version: Some(138),
            load_support: ExtensionLoadSupport::Chrome137CdpFallback,
            support_note: String::new(),
            priority_rank: 80,
            is_custom: false,
        };
        let chrome_spec = ExternalChromiumLauncher::build_command(chrome138, &opts)?;
        assert!(chrome_spec.cdp_debug_port.is_some());
        assert!(chrome_spec.args.contains(&"--enable-unsafe-extension-debugging".to_owned()));
        assert!(!chrome_spec.args.iter().any(|a| a.starts_with("--load-extension=")));
        Ok(())
    }
}
