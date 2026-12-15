//! Safe two-way Chromium extension storage synchronizer with stale-aware file locking and newer-mtime merge.
//!
//! Synchronizes all three Chromium extension storage directories (`Local Extension Settings`,
//! `Sync Extension Settings`, and `IndexedDB`) between `SAMData/ExtensionStorageShared/` and
//! `<profile>/Default/` before browser launch and after clean browser exit.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-16): Initial ExtensionStorageSync with atomic .sync.lock (60s stale eviction) and stdlib File::set_modified newer-wins merge.

use crate::error::SamResult;
use crate::extensions::models::StorageSyncReport;
use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

const LOCK_FILENAME: &str = ".sync.lock";
const LOCK_WAIT_TIMEOUT: Duration = Duration::from_secs(30);
const LOCK_POLL_INTERVAL: Duration = Duration::from_millis(200);
const DEFAULT_STALE_LOCK_AGE: Duration = Duration::from_secs(60);

/// Chromium profile subdirectories storing per-extension persistent data.
pub const EXTENSION_STORAGE_SUBDIRS: [&str; 3] = [
    "Local Extension Settings",
    "Sync Extension Settings",
    "IndexedDB",
];

/// Coordinates crash-safe two-way extension data sync across isolated per-account Chromium profiles.
pub struct ExtensionStorageSync;

impl ExtensionStorageSync {
    /// Direction 1 (BEFORE launch): merges newer files from `shared_root` into `<profile_dir>/Default/`.
    pub fn sync_shared_into_profile(
        shared_root: &Path,
        profile_dir: &Path,
    ) -> SamResult<StorageSyncReport> {
        Self::sync_shared_into_profile_with_stale(shared_root, profile_dir, DEFAULT_STALE_LOCK_AGE)
    }

    /// Direction 2 (AFTER exit): merges newer files from `<profile_dir>/Default/` back into `shared_root`.
    pub fn sync_profile_into_shared(
        profile_dir: &Path,
        shared_root: &Path,
    ) -> SamResult<StorageSyncReport> {
        Self::sync_profile_into_shared_with_stale(profile_dir, shared_root, DEFAULT_STALE_LOCK_AGE)
    }

    /// Direction 1 with configurable stale-lock threshold (primarily for fast deterministic tests).
    pub fn sync_shared_into_profile_with_stale(
        shared_root: &Path,
        profile_dir: &Path,
        stale_after: Duration,
    ) -> SamResult<StorageSyncReport> {
        if !shared_root.is_dir() {
            return Ok(StorageSyncReport {
                lock_acquired: true,
                ..StorageSyncReport::default()
            });
        }
        let guard = FileLockGuard::acquire(shared_root, LOCK_WAIT_TIMEOUT, stale_after)?;
        let mut report = StorageSyncReport {
            lock_acquired: guard.acquired,
            ..StorageSyncReport::default()
        };
        let profile_default = profile_dir.join("Default");
        for subdir in EXTENSION_STORAGE_SUBDIRS {
            merge_directory_newer_wins(
                &shared_root.join(subdir),
                &profile_default.join(subdir),
                &mut report,
            );
        }
        Ok(report)
    }

    /// Direction 2 with configurable stale-lock threshold (primarily for fast deterministic tests).
    pub fn sync_profile_into_shared_with_stale(
        profile_dir: &Path,
        shared_root: &Path,
        stale_after: Duration,
    ) -> SamResult<StorageSyncReport> {
        fs::create_dir_all(shared_root)?;
        let guard = FileLockGuard::acquire(shared_root, LOCK_WAIT_TIMEOUT, stale_after)?;
        let mut report = StorageSyncReport {
            lock_acquired: guard.acquired,
            ..StorageSyncReport::default()
        };
        let profile_default = profile_dir.join("Default");
        for subdir in EXTENSION_STORAGE_SUBDIRS {
            merge_directory_newer_wins(
                &profile_default.join(subdir),
                &shared_root.join(subdir),
                &mut report,
            );
        }
        Ok(report)
    }
}

struct FileLockGuard {
    path: PathBuf,
    acquired: bool,
}

impl FileLockGuard {
    fn acquire(shared_root: &Path, wait_timeout: Duration, stale_after: Duration) -> SamResult<Self> {
        fs::create_dir_all(shared_root)?;
        let lock_path = shared_root.join(LOCK_FILENAME);
        let started = Instant::now();

        loop {
            match OpenOptions::new().write(true).create_new(true).open(&lock_path) {
                Ok(_file) => {
                    return Ok(Self {
                        path: lock_path,
                        acquired: true,
                    });
                }
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                    if is_lock_stale(&lock_path, stale_after) {
                        let _ = fs::remove_file(&lock_path);
                        continue;
                    }
                    if started.elapsed() >= wait_timeout {
                        return Ok(Self {
                            path: lock_path,
                            acquired: false,
                        });
                    }
                    thread::sleep(LOCK_POLL_INTERVAL);
                }
                Err(_) => {
                    return Ok(Self {
                        path: lock_path,
                        acquired: false,
                    });
                }
            }
        }
    }
}

impl Drop for FileLockGuard {
    fn drop(&mut self) {
        if self.acquired {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn is_lock_stale(lock_path: &Path, stale_after: Duration) -> bool {
    let Ok(meta) = fs::metadata(lock_path) else {
        return false;
    };
    let Ok(modified) = meta.modified() else {
        return false;
    };
    SystemTime::now()
        .duration_since(modified)
        .is_ok_and(|age| age >= stale_after)
}

fn merge_directory_newer_wins(src_dir: &Path, dst_dir: &Path, report: &mut StorageSyncReport) {
    if !src_dir.is_dir() {
        return;
    }
    if fs::create_dir_all(dst_dir).is_err() {
        return;
    }
    let Ok(entries) = fs::read_dir(src_dir) else {
        return;
    };

    for entry in entries.flatten() {
        let src_path = entry.path();
        let name = entry.file_name();
        if name.to_string_lossy().eq_ignore_ascii_case("LOCK") {
            continue;
        }
        let dst_path = dst_dir.join(name);
        if src_path.is_dir() {
            merge_directory_newer_wins(&src_path, &dst_path, report);
            continue;
        }
        if !src_path.is_file() {
            continue;
        }

        let Ok(src_meta) = fs::metadata(&src_path) else {
            report.files_skipped_locked += 1;
            continue;
        };
        let Ok(src_mtime) = src_meta.modified() else {
            report.files_skipped_locked += 1;
            continue;
        };

        if let Ok(dst_meta) = fs::metadata(&dst_path)
            && let Ok(dst_mtime) = dst_meta.modified()
            && dst_mtime >= src_mtime
        {
            report.files_skipped_up_to_date += 1;
            continue;
        }

        if fs::copy(&src_path, &dst_path).is_ok() {
            if let Ok(dst_file) = File::options().write(true).open(&dst_path) {
                let _ = dst_file.set_modified(src_mtime);
            }
            report.files_copied += 1;
        } else {
            report.files_skipped_locked += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn syncs_all_three_subdirs_two_way_with_newer_mtime_wins_and_stale_lock_recovery()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let shared = dir.path().join("ExtensionStorageShared");
        let prof_a = dir.path().join("chromium_a");
        let prof_b = dir.path().join("chromium_b");

        let older = SystemTime::now() - Duration::from_secs(120);
        let newer = SystemTime::now() - Duration::from_secs(10);

        // Seed Profile A across all 3 Chromium extension storage subdirs.
        for sub in EXTENSION_STORAGE_SUBDIRS {
            let d = prof_a.join("Default").join(sub).join("ext_one");
            fs::create_dir_all(&d)?;
            let f = d.join("data.bin");
            fs::write(&f, b"v2-from-a")?;
            File::options().write(true).open(&f)?.set_modified(newer)?;
        }

        // Plant a stale lock file to verify crash-recovery eviction.
        fs::create_dir_all(&shared)?;
        let stale_lock = shared.join(LOCK_FILENAME);
        fs::write(&stale_lock, b"stale")?;
        File::options().write(true).open(&stale_lock)?.set_modified(older)?;

        let to_shared = ExtensionStorageSync::sync_profile_into_shared_with_stale(
            &prof_a,
            &shared,
            Duration::from_secs(30),
        )?;
        assert!(to_shared.lock_acquired);
        assert_eq!(to_shared.files_copied, 3);
        assert!(!stale_lock.exists());

        // Seed Profile B with an older conflicting file and an unrelated extension file.
        let b_conflict = prof_b
            .join("Default")
            .join("Local Extension Settings")
            .join("ext_one")
            .join("data.bin");
        fs::create_dir_all(b_conflict.parent().unwrap_or(&prof_b))?;
        fs::write(&b_conflict, b"v1-stale-b")?;
        File::options().write(true).open(&b_conflict)?.set_modified(older)?;

        let b_other = prof_b
            .join("Default")
            .join("Local Extension Settings")
            .join("ext_two")
            .join("keep.bin");
        fs::create_dir_all(b_other.parent().unwrap_or(&prof_b))?;
        fs::write(&b_other, b"preserve-me")?;

        let to_b = ExtensionStorageSync::sync_shared_into_profile(&shared, &prof_b)?;
        assert_eq!(to_b.files_copied, 3);
        assert_eq!(fs::read(&b_conflict)?, b"v2-from-a");
        assert_eq!(fs::read(&b_other)?, b"preserve-me");
        Ok(())
    }
}
