//! Isolated per-account `$HOME` profile manager for Linux Sober Flatpak (`org.vinegarhq.Sober`).
//!
//! Enables running concurrent Sober instances on Linux by giving each account an isolated
//! Flatpak home under `SAMData/linux_sober_profiles/acc_<short>/`, passing `--filesystem`
//! and `--env=HOME=...` while sharing read-only APK assets (`packages`/`assets`/`app`) via
//! `--filesystem=<dir>:ro` and preserving Wayland, X11, and PipeWire audio variables.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-16): Initial SoberProfileManager with `flatpak info` detection, isolated `$HOME` slots, read-only APK asset sharing, and profile listing/deletion.

use sam_core::error::{SamError, SamResult};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Official Sober Flatpak application ID on Linux.
pub const SOBER_FLATPAK_ID: &str = "org.vinegarhq.Sober";

/// Read-only Sober game asset directory candidates eligible for cross-slot sharing (never cookies/auth).
const SHAREABLE_READONLY_SUBDIRS: &[&str] = &["packages", "assets", "app", "package_bundle"];

/// Scope where Sober Flatpak was detected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SoberInstallScope {
    /// Installed for the current user (`flatpak --user`).
    User,
    /// Installed system-wide (`flatpak --system`).
    System,
}

/// Summary metadata for one isolated Linux Sober profile on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SoberProfileSummary {
    /// Safe directory identifier (e.g. `acc_a1b2c3d4`).
    pub profile_id: String,
    /// Absolute path to this profile's isolated `$HOME`.
    pub path: PathBuf,
    /// Approximate disk footprint in kilobytes (excluding read-only symlinked APK assets).
    pub size_kb: u64,
    /// True when read-only host APK/asset folders are linked to avoid 200MB duplication.
    pub has_shared_assets: bool,
}

/// Prepared isolated Sober profile ready for Flatpak invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedSoberProfile {
    /// Safe directory identifier.
    pub profile_id: String,
    /// Isolated `$HOME` directory passed to Flatpak.
    pub profile_home: PathBuf,
    /// Host read-only asset directories mounted via `--filesystem=<dir>:ro`.
    pub shared_ro_dirs: Vec<PathBuf>,
}

/// Command invocation plan for launching an isolated Sober instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoberLaunchPlan {
    /// Executable program (`flatpak`).
    pub program: String,
    /// Full Flatpak argument list.
    pub args: Vec<String>,
    /// Environment overrides applied to the child process (all graphics/audio vars remain inherited).
    pub env_overrides: Vec<(String, String)>,
}

/// Detects whether `org.vinegarhq.Sober` is installed via Flatpak (`--user` or `--system`).
pub fn detect_sober_flatpak() -> Option<SoberInstallScope> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    if Command::new("flatpak")
        .args(["info", "--user", SOBER_FLATPAK_ID])
        .output()
        .is_ok_and(|o| o.status.success())
    {
        return Some(SoberInstallScope::User);
    }
    if Command::new("flatpak")
        .args(["info", "--system", SOBER_FLATPAK_ID])
        .output()
        .is_ok_and(|o| o.status.success())
    {
        return Some(SoberInstallScope::System);
    }
    None
}

/// Manages per-account isolated Sober Flatpak profiles inside `SAMData/linux_sober_profiles/`.
#[derive(Debug, Clone)]
pub struct SoberProfileManager {
    profiles_root: PathBuf,
    host_home: PathBuf,
}

impl SoberProfileManager {
    /// Creates a profile manager rooted at `profiles_root` using `host_home` for read-only asset discovery.
    pub fn new(profiles_root: PathBuf, host_home: PathBuf) -> Self {
        Self {
            profiles_root,
            host_home,
        }
    }

    /// Derives a safe deterministic profile folder ID from an account UUID string (`acc_<8-hex>`).
    pub fn profile_id_for_account_str(account_id: &str) -> String {
        let hex: String = account_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(8)
            .collect();
        if hex.is_empty() {
            "slot_default".to_owned()
        } else {
            format!("acc_{}", hex.to_ascii_lowercase())
        }
    }

    /// Validates a profile directory name against path traversal (`[A-Za-z0-9_-]`, max 40 chars).
    pub fn validate_profile_id(profile_id: &str) -> SamResult<String> {
        let clean = profile_id.trim();
        let valid = !clean.is_empty()
            && clean.len() <= 40
            && clean
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        if !valid {
            return Err(SamError::invalid_input(
                "Invalid Sober profile identifier (expected alphanumeric, '_' or '-')",
            ));
        }
        Ok(clean.to_owned())
    }

    /// Ensures the isolated `$HOME` skeleton exists, copies initial `config.json`, and links
    /// read-only host APK assets so each slot avoids redownloading ~200 MB of Roblox binaries.
    pub fn prepare_profile(&self, profile_id: &str) -> SamResult<PreparedSoberProfile> {
        let safe_id = Self::validate_profile_id(profile_id)?;
        let profile_home = self.profiles_root.join(&safe_id);
        let slot_app_root = profile_home.join(".var").join("app").join(SOBER_FLATPAK_ID);
        let slot_cfg_dir = slot_app_root.join("config").join("sober");
        let slot_data_dir = slot_app_root.join("data").join("sober");
        std::fs::create_dir_all(&slot_cfg_dir)?;
        std::fs::create_dir_all(&slot_data_dir)?;

        let host_app_root = self.host_home.join(".var").join("app").join(SOBER_FLATPAK_ID);
        let host_cfg = host_app_root.join("config").join("sober").join("config.json");
        let slot_cfg = slot_cfg_dir.join("config.json");
        if host_cfg.is_file() && !slot_cfg.exists() {
            let _ = std::fs::copy(&host_cfg, &slot_cfg);
        }

        let host_data_dir = host_app_root.join("data").join("sober");
        let mut shared_ro_dirs = Vec::new();
        for sub in SHAREABLE_READONLY_SUBDIRS {
            let host_sub = host_data_dir.join(sub);
            if !host_sub.is_dir() {
                continue;
            }
            let slot_sub = slot_data_dir.join(sub);
            if !slot_sub.exists() {
                #[cfg(unix)]
                {
                    if std::os::unix::fs::symlink(&host_sub, &slot_sub).is_ok() {
                        shared_ro_dirs.push(host_sub);
                    }
                }
                #[cfg(not(unix))]
                {
                    // Record intended read-only mount even during cross-OS tests.
                    shared_ro_dirs.push(host_sub);
                }
            } else if slot_sub.is_symlink() {
                shared_ro_dirs.push(host_sub);
            }
        }

        Ok(PreparedSoberProfile {
            profile_id: safe_id,
            profile_home,
            shared_ro_dirs,
        })
    }

    /// Builds the Flatpak `run` command plan isolating `$HOME` while preserving graphics/audio env.
    pub fn build_isolated_launch_plan(
        prepared: &PreparedSoberProfile,
        uri: &str,
    ) -> SoberLaunchPlan {
        let home_str = prepared.profile_home.to_string_lossy().into_owned();
        let mut args = vec![
            "run".to_owned(),
            format!("--filesystem={home_str}"),
        ];
        for ro_dir in &prepared.shared_ro_dirs {
            args.push(format!("--filesystem={}:ro", ro_dir.to_string_lossy()));
        }
        args.push(format!("--env=HOME={home_str}"));
        args.push(SOBER_FLATPAK_ID.to_owned());
        args.push(uri.to_owned());

        SoberLaunchPlan {
            program: "flatpak".to_owned(),
            args,
            env_overrides: vec![("HOME".to_owned(), home_str)],
        }
    }

    /// Lists all isolated Sober profile directories currently stored on disk.
    pub fn list_profiles(&self) -> Vec<SoberProfileSummary> {
        let Ok(rd) = std::fs::read_dir(&self.profiles_root) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for entry in rd.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let profile_id = entry.file_name().to_string_lossy().into_owned();
            let data_dir = path
                .join(".var")
                .join("app")
                .join(SOBER_FLATPAK_ID)
                .join("data")
                .join("sober");
            let has_shared_assets = SHAREABLE_READONLY_SUBDIRS
                .iter()
                .any(|sub| data_dir.join(sub).is_symlink());
            let bytes = shallow_dir_bytes(&path, 0);
            out.push(SoberProfileSummary {
                profile_id,
                path,
                size_kb: bytes.div_ceil(1024),
                has_shared_assets,
            });
        }
        out.sort_by(|a, b| a.profile_id.cmp(&b.profile_id));
        out
    }

    /// Deletes a single isolated Sober profile directory by validated `profile_id`.
    pub fn delete_profile(&self, profile_id: &str) -> SamResult<bool> {
        let safe_id = Self::validate_profile_id(profile_id)?;
        let target = self.profiles_root.join(safe_id);
        if !target.is_dir() {
            return Ok(false);
        }
        std::fs::remove_dir_all(&target)?;
        Ok(true)
    }
}

fn shallow_dir_bytes(dir: &Path, depth: u8) -> u64 {
    if depth > 6 {
        return 0;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in rd.flatten() {
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_file() {
            total = total.saturating_add(meta.len());
        } else if meta.is_dir() {
            total = total.saturating_add(shallow_dir_bytes(&entry.path(), depth + 1));
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(1);

    #[test]
    fn prepares_isolated_home_shares_readonly_packages_and_deletes_cleanly()
    -> Result<(), Box<dyn std::error::Error>> {
        let seq = COUNTER.fetch_add(1, Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!("sam-linux-sober-{}-{seq}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let host_home = root.join("host_home");
        let host_cfg = host_home.join(".var/app/org.vinegarhq.Sober/config/sober");
        let host_pkgs = host_home.join(".var/app/org.vinegarhq.Sober/data/sober/packages");
        std::fs::create_dir_all(&host_cfg)?;
        std::fs::create_dir_all(&host_pkgs)?;
        std::fs::write(host_cfg.join("config.json"), b"{\"fps\":240}")?;

        let mgr = SoberProfileManager::new(root.join("linux_sober_profiles"), host_home);
        let id = SoberProfileManager::profile_id_for_account_str("550e8400-e29b-41d4-a716-446655440000");
        assert_eq!(id, "acc_550e8400");
        assert!(SoberProfileManager::validate_profile_id("../escape").is_err());

        let prepared = mgr.prepare_profile(&id)?;
        assert!(prepared.profile_home.join(".var/app/org.vinegarhq.Sober/config/sober/config.json").is_file());
        assert_eq!(prepared.shared_ro_dirs.len(), 1);

        let plan = SoberProfileManager::build_isolated_launch_plan(
            &prepared,
            "roblox://experiences/start?placeId=2753915549",
        );
        assert_eq!(plan.program, "flatpak");
        assert!(plan.args.iter().any(|a| a.starts_with("--filesystem=") && a.ends_with(":ro")));
        assert!(plan.args.iter().any(|a| a.starts_with("--env=HOME=")));
        assert_eq!(plan.args.last().map(String::as_str), Some("roblox://experiences/start?placeId=2753915549"));

        assert_eq!(mgr.list_profiles().len(), 1);
        assert!(mgr.delete_profile(&id)?);
        assert!(mgr.list_profiles().is_empty());
        let _ = std::fs::remove_dir_all(&root);
        Ok(())
    }
}
