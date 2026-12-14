//! External Chromium (Chrome/Edge/Brave) profile launcher with post-exit extension storage sync.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-14): Annotate `candidates: Vec<PathBuf>` so Android and iOS targets compile without E0282.
//! - 1.0.0 (2026-12-13): Initial ExternalChromiumLauncher with isolated user-data-dir, proxy flag, extension loading, and safe post-exit storage sync.

use crate::browser::extension_crx_unpacker::CrxExtensionUnpacker;
use sam_core::error::{SamError, SamResult};
use std::fs;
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
    /// Root folder storing per-account browser profiles.
    pub profiles_root: PathBuf,
    /// Optional `Extensions/` source directory to sync and load.
    pub extensions_source_dir: Option<PathBuf>,
    /// Directory where unpacked extensions and `extensions_manifest.json` live.
    pub extensions_unpacked_root: Option<PathBuf>,
}

/// Constructed Chromium command line ready for execution or inspection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChromiumCommandSpec {
    /// Browser binary path.
    pub executable: PathBuf,
    /// Arguments passed to Chromium.
    pub args: Vec<String>,
    /// Isolated user data directory for this account.
    pub profile_dir: PathBuf,
}

/// Launches external Chromium browsers with strict per-account profile isolation and crash-free sync.
pub struct ExternalChromiumLauncher;

impl ExternalChromiumLauncher {
    /// Discovers installed Chromium-based browsers on the host OS.
    pub fn discover_browsers() -> Vec<PathBuf> {
        let mut candidates: Vec<PathBuf> = Vec::new();
        #[cfg(target_os = "windows")]
        {
            for root_var in ["PROGRAMFILES", "PROGRAMFILES(X86)", "LOCALAPPDATA"] {
                if let Some(root) = std::env::var_os(root_var) {
                    let base = PathBuf::from(root);
                    candidates.push(base.join("Google\\Chrome\\Application\\chrome.exe"));
                    candidates.push(base.join("Microsoft\\Edge\\Application\\msedge.exe"));
                    candidates.push(
                        base.join("BraveSoftware\\Brave-Browser\\Application\\brave.exe"),
                    );
                }
            }
        }
        #[cfg(target_os = "macos")]
        {
            candidates.push(PathBuf::from(
                "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            ));
            candidates.push(PathBuf::from(
                "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
            ));
            candidates.push(PathBuf::from(
                "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
            ));
        }
        #[cfg(target_os = "linux")]
        {
            for bin in [
                "/usr/bin/google-chrome",
                "/usr/bin/chromium",
                "/usr/bin/brave-browser",
                "/usr/bin/microsoft-edge",
            ] {
                candidates.push(PathBuf::from(bin));
            }
        }

        candidates.into_iter().filter(|p| p.is_file()).collect()
    }

    /// Builds an isolated Chromium launch specification, syncing `Extensions/` first when configured.
    pub fn build_command(
        browser_exe: PathBuf,
        options: &ExternalBrowserLaunchOptions,
    ) -> SamResult<ChromiumCommandSpec> {
        let profile_dir = options
            .profiles_root
            .join(format!("chromium_{}", options.account_id.simple()));
        fs::create_dir_all(&profile_dir)?;

        let mut args = vec![
            format!("--user-data-dir={}", profile_dir.display()),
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

        if let (Some(src), Some(unpacked)) = (
            options.extensions_source_dir.as_deref(),
            options.extensions_unpacked_root.as_deref(),
        ) {
            let report = CrxExtensionUnpacker::sync_extensions_directory(src, unpacked)?;
            if !report.active_dirs.is_empty() {
                let joined = report
                    .active_dirs
                    .iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join(",");
                args.push(format!("--load-extension={joined}"));
            }
        }

        args.push(options.start_url.clone());

        Ok(ChromiumCommandSpec {
            executable: browser_exe,
            args,
            profile_dir,
        })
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

    /// Waits until `child` has completely exited before copying its `Local Extension Settings`
    /// directory cleanly to `shared_snapshot_dir` (prevents LevelDB corruption).
    pub fn wait_and_sync_storage_after_exit(
        mut child: Child,
        profile_dir: &Path,
        shared_snapshot_dir: &Path,
    ) -> SamResult<usize> {
        let _status = child.wait().map_err(|err| {
            SamError::process_launch(format!("Failed awaiting external browser exit: {err}"))
        })?;

        let source_settings = profile_dir.join("Default").join("Local Extension Settings");
        if !source_settings.is_dir() {
            return Ok(0);
        }

        // Replace snapshot atomically as a whole directory tree once browser file locks are released.
        let staging = shared_snapshot_dir.with_extension("sync_tmp");
        if staging.exists() {
            fs::remove_dir_all(&staging)?;
        }
        let copied = copy_dir_recursive(&source_settings, &staging)?;
        if shared_snapshot_dir.exists() {
            fs::remove_dir_all(shared_snapshot_dir)?;
        }
        fs::rename(&staging, shared_snapshot_dir)?;
        Ok(copied)
    }
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> SamResult<usize> {
    fs::create_dir_all(dst)?;
    let mut files_copied = 0usize;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        if src_path.is_dir() {
            files_copied += copy_dir_recursive(&src_path, &dst_path)?;
        } else if src_path.is_file() {
            fs::copy(&src_path, &dst_path)?;
            files_copied += 1;
        }
    }
    Ok(files_copied)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn builds_isolated_profile_command_and_syncs_storage_only_after_exit()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let opts = ExternalBrowserLaunchOptions {
            account_id: Uuid::new_v4(),
            start_url: "https://www.roblox.com/login".to_owned(),
            proxy_server: Some("http://127.0.0.1:49200".to_owned()),
            profiles_root: dir.path().join("profiles"),
            extensions_source_dir: None,
            extensions_unpacked_root: None,
        };
        let spec = ExternalChromiumLauncher::build_command(PathBuf::from("chrome.exe"), &opts)?;
        assert!(spec.args.iter().any(|a| a.starts_with("--user-data-dir=")));
        assert!(spec.args.contains(&"--proxy-server=http://127.0.0.1:49200".to_owned()));
        assert_eq!(spec.args.last().map(String::as_str), Some("https://www.roblox.com/login"));

        // Prepare dummy Local Extension Settings and verify post-exit sync on a quick-exiting process.
        let ext_settings = spec
            .profile_dir
            .join("Default")
            .join("Local Extension Settings")
            .join("ext_abc");
        fs::create_dir_all(&ext_settings)?;
        fs::write(ext_settings.join("CURRENT"), b"MANIFEST-000001")?;

        #[cfg(windows)]
        let child = Command::new("cmd").args(["/C", "exit", "0"]).spawn()?;
        #[cfg(not(windows))]
        let child = Command::new("sh").args(["-c", "exit 0"]).spawn()?;

        let snapshot = dir.path().join("shared_ext_snapshot");
        let count = ExternalChromiumLauncher::wait_and_sync_storage_after_exit(
            child,
            &spec.profile_dir,
            &snapshot,
        )?;
        assert_eq!(count, 1);
        assert!(snapshot.join("ext_abc").join("CURRENT").is_file());
        Ok(())
    }
}
