//! APFS Copy-on-Write (`cp -cR`) macOS `Roblox.app` slot cloner and version-change cleaner.
//!
//! Creates lightweight per-instance `Roblox.app` clones inside `SAMData/macos_instances/slot_<n>/`
//! using APFS clonefile (~0 extra disk space on Apple Silicon / modern macOS), strips quarantine,
//! and patches `LSMultipleInstancesProhibited` + ad-hoc `codesign` ONLY when Xcode Command Line
//! Tools are installed (preserving original Apple notarized signature if `codesign` is absent).
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-16): Initial MacOsSlotCloner with `/Applications` + `~/Applications` discovery, APFS CoW cloning, Xcode CLT pre-check before `plutil`, and auto-cleanup on Roblox update.

use sam_core::error::{SamError, SamResult};
use std::path::{Path, PathBuf};
use std::process::Command;

const SOURCE_VERSION_FILE: &str = ".sam_source_version";
const SLOT_VERSION_FILE: &str = ".sam_bundle_version";

/// Result describing a prepared macOS `Roblox.app` multi-instance slot bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClonedSlotOutcome {
    /// Path to the launchable `Roblox.app` bundle for this slot.
    pub bundle_path: PathBuf,
    /// True when the slot bundle was freshly cloned during this call.
    pub cloned_fresh: bool,
    /// True when `LSMultipleInstancesProhibited` was patched and ad-hoc signed with `codesign`.
    pub codesigned: bool,
    /// Optional non-fatal English warning (e.g. Xcode CLT missing).
    pub warning: Option<String>,
}

/// Discovers `Roblox.app` in `/Applications/Roblox.app` or `~/Applications/Roblox.app`.
pub fn discover_roblox_app_bundle(home_dir: Option<&Path>) -> Option<PathBuf> {
    let system_app = PathBuf::from("/Applications/Roblox.app");
    if system_app.exists() {
        return Some(system_app);
    }
    if let Some(home) = home_dir {
        let user_app = home.join("Applications").join("Roblox.app");
        if user_app.exists() {
            return Some(user_app);
        }
    }
    None
}

/// Manages APFS Copy-on-Write cloned `Roblox.app` bundles under `SAMData/macos_instances/`.
#[derive(Debug, Clone)]
pub struct MacOsSlotCloner {
    instances_root: PathBuf,
}

impl MacOsSlotCloner {
    /// Creates a new cloner storing slot bundles inside `instances_root`.
    pub fn new(instances_root: PathBuf) -> Self {
        Self { instances_root }
    }

    /// Returns the directory holding cloned `slot_<n>` folders.
    pub fn instances_root(&self) -> &Path {
        &self.instances_root
    }

    /// Returns `<instances_root>/slot_<slot_index>`.
    pub fn slot_dir(&self, slot_index: usize) -> PathBuf {
        self.instances_root.join(format!("slot_{slot_index}"))
    }

    /// Returns `<instances_root>/slot_<slot_index>/Roblox.app`.
    pub fn slot_app_path(&self, slot_index: usize) -> PathBuf {
        self.slot_dir(slot_index).join("Roblox.app")
    }

    /// Reads the source `Roblox.app` version token (`CFBundleVersion` via `plutil`, fallback `Info.plist` metadata).
    pub fn read_bundle_version(app_bundle: &Path) -> String {
        let plist = app_bundle.join("Contents").join("Info.plist");
        if cfg!(target_os = "macos")
            && let Ok(out) = Command::new("plutil")
                .args(["-extract", "CFBundleVersion", "raw", "-o", "-"])
                .arg(&plist)
                .output()
            && out.status.success()
        {
            let ver = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            if !ver.is_empty() {
                return ver;
            }
        }
        if let Ok(meta) = std::fs::metadata(&plist) {
            let secs = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            return format!("plist-{}-{}", meta.len(), secs);
        }
        "unknown".to_owned()
    }

    /// Returns `true` when Xcode Command Line Tools are installed without triggering a macOS GUI prompt.
    pub fn is_codesign_available() -> bool {
        if !cfg!(target_os = "macos") {
            return false;
        }
        Command::new("xcode-select")
            .arg("-p")
            .output()
            .is_ok_and(|o| o.status.success())
    }

    /// Invalidates all existing slots if the source `Roblox.app` version changed since last clone.
    pub fn purge_if_version_changed(&self, current_version: &str) -> SamResult<bool> {
        let marker_path = self.instances_root.join(SOURCE_VERSION_FILE);
        let previous = std::fs::read_to_string(&marker_path).ok();
        if previous.as_deref().map(str::trim) == Some(current_version) {
            return Ok(false);
        }
        let _ = self.cleanup_all_slots()?;
        std::fs::create_dir_all(&self.instances_root)?;
        std::fs::write(&marker_path, current_version)?;
        Ok(true)
    }

    /// Ensures `slot_<slot_index>/Roblox.app` is up-to-date and ready to launch on macOS.
    pub fn ensure_slot(&self, slot_index: usize, source_app: &Path) -> SamResult<ClonedSlotOutcome> {
        if !source_app.exists() {
            return Err(SamError::process_launch(format!(
                "Source Roblox.app bundle not found at '{}'",
                source_app.display()
            )));
        }

        let current_version = Self::read_bundle_version(source_app);
        let _ = self.purge_if_version_changed(&current_version)?;

        let slot_dir = self.slot_dir(slot_index);
        let dest_app = self.slot_app_path(slot_index);
        let slot_marker = slot_dir.join(SLOT_VERSION_FILE);
        if dest_app.exists()
            && std::fs::read_to_string(&slot_marker)
                .ok()
                .as_deref()
                .map(str::trim)
                == Some(current_version.as_str())
        {
            return Ok(ClonedSlotOutcome {
                bundle_path: dest_app,
                cloned_fresh: false,
                codesigned: Self::is_codesign_available(),
                warning: None,
            });
        }

        if slot_dir.exists() {
            let _ = std::fs::remove_dir_all(&slot_dir);
        }
        std::fs::create_dir_all(&slot_dir)?;

        if !cfg!(target_os = "macos") {
            return Err(SamError::platform_unsupported(
                "APFS slot cloning is only supported on macOS",
            ));
        }

        // Prefer instant APFS Copy-on-Write (`cp -cR`), falling back to `cp -a` on non-APFS volumes.
        let cow_ok = Command::new("cp")
            .arg("-cR")
            .arg(source_app)
            .arg(&dest_app)
            .status()
            .is_ok_and(|s| s.success());
        if !cow_ok {
            let _ = std::fs::remove_dir_all(&dest_app);
            let fallback_ok = Command::new("cp")
                .arg("-a")
                .arg(source_app)
                .arg(&dest_app)
                .status()
                .is_ok_and(|s| s.success());
            if !fallback_ok {
                return Err(SamError::process_launch(format!(
                    "Failed cloning Roblox.app into '{}'",
                    dest_app.display()
                )));
            }
        }

        // Strip extended quarantine attributes (best-effort).
        let _ = Command::new("xattr").arg("-cr").arg(&dest_app).status();

        // Check Xcode CLT BEFORE editing Info.plist so Apple Silicon AMFI never SIGKILLs an unsigned patch.
        let mut codesigned = false;
        let mut warning = None;
        if Self::is_codesign_available() {
            let dest_plist = dest_app.join("Contents").join("Info.plist");
            let patched = Command::new("plutil")
                .args(["-replace", "LSMultipleInstancesProhibited", "-bool", "NO"])
                .arg(&dest_plist)
                .status()
                .is_ok_and(|s| s.success());
            let signed = Command::new("codesign")
                .args(["--force", "--deep", "--sign", "-"])
                .arg(&dest_app)
                .status()
                .is_ok_and(|s| s.success());
            if patched && signed {
                codesigned = true;
            } else {
                warning = Some(
                    "Ad-hoc codesign did not complete; if macOS blocks the cloned app, run `xcode-select --install`."
                        .to_owned(),
                );
            }
        } else {
            warning = Some(
                "Xcode Command Line Tools are not installed (`xcode-select --install`); cloned Roblox.app kept its original signature without Info.plist patching."
                    .to_owned(),
            );
        }

        let _ = std::fs::write(&slot_marker, &current_version);
        Ok(ClonedSlotOutcome {
            bundle_path: dest_app,
            cloned_fresh: true,
            codesigned,
            warning,
        })
    }

    /// Deletes all `slot_*` directories under `instances_root` and returns the count removed.
    pub fn cleanup_all_slots(&self) -> SamResult<usize> {
        if !self.instances_root.exists() {
            return Ok(0);
        }
        let mut removed = 0usize;
        for entry in std::fs::read_dir(&self.instances_root)?.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("slot_") && entry.path().is_dir() {
                std::fs::remove_dir_all(entry.path())?;
                removed += 1;
            }
        }
        Ok(removed)
    }

    /// Counts how many cloned `slot_*` directories currently exist on disk.
    pub fn slot_count(&self) -> usize {
        let Ok(rd) = std::fs::read_dir(&self.instances_root) else {
            return 0;
        };
        rd.flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("slot_") && e.path().is_dir())
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(1);

    fn temp_root(label: &str) -> PathBuf {
        let id = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("sam-macos-{label}-{}-{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn discovers_user_applications_and_purges_stale_slots_on_version_change()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = temp_root("slots");
        let fake_home = root.join("home");
        let user_app = fake_home.join("Applications").join("Roblox.app");
        std::fs::create_dir_all(user_app.join("Contents"))?;
        std::fs::write(user_app.join("Contents").join("Info.plist"), b"plist-v1")?;

        let found = discover_roblox_app_bundle(Some(&fake_home));
        assert!(found.is_some());

        let cloner = MacOsSlotCloner::new(root.join("macos_instances"));
        std::fs::create_dir_all(cloner.slot_dir(1))?;
        assert_eq!(cloner.slot_count(), 1);

        assert!(cloner.purge_if_version_changed("v100")?);
        assert_eq!(cloner.slot_count(), 0);

        std::fs::create_dir_all(cloner.slot_dir(2))?;
        assert!(!cloner.purge_if_version_changed("v100")?);
        assert_eq!(cloner.slot_count(), 1);

        let cleaned = cloner.cleanup_all_slots()?;
        assert_eq!(cleaned, 1);
        assert_eq!(cloner.slot_count(), 0);
        let _ = std::fs::remove_dir_all(&root);
        Ok(())
    }
}
