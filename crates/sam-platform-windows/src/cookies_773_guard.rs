//! Exclusive file lock guard for `RobloxCookies.dat` (error 773 mitigation).
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Initial hot-toggleable RobloxCookiesLockGuard with RAII file handle cleanup.

use sam_core::error::{SamError, SamResult};
use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[cfg(windows)]
use std::os::windows::fs::OpenOptionsExt;

/// Holds an exclusive OS file lock on `RobloxCookies.dat` to prevent multi-instance error 773.
pub struct RobloxCookiesLockGuard {
    target_path: PathBuf,
    held_file: Mutex<Option<File>>,
}

impl RobloxCookiesLockGuard {
    /// Creates a lock guard targeting the default `%LocalAppData%\Roblox\LocalStorage\RobloxCookies.dat`.
    pub fn default_location() -> SamResult<Self> {
        let local_app_data = std::env::var_os("LOCALAPPDATA").ok_or_else(|| {
            SamError::storage_io("LOCALAPPDATA environment variable is not defined")
        })?;
        let path = PathBuf::from(local_app_data)
            .join("Roblox")
            .join("LocalStorage")
            .join("RobloxCookies.dat");
        Ok(Self::for_path(path))
    }

    /// Creates a lock guard targeting an explicit file path (used in tests or custom installs).
    pub fn for_path(path: impl Into<PathBuf>) -> Self {
        Self {
            target_path: path.into(),
            held_file: Mutex::new(None),
        }
    }

    /// Returns the target `RobloxCookies.dat` file path.
    pub fn target_path(&self) -> &Path {
        &self.target_path
    }

    /// Enables or disables the exclusive file lock without restarting `SAM`.
    pub fn set_locked(&self, enabled: bool) -> SamResult<bool> {
        let mut slot = self
            .held_file
            .lock()
            .map_err(|_| SamError::internal("RobloxCookiesLockGuard mutex poisoned"))?;

        if !enabled {
            *slot = None;
            return Ok(false);
        }

        if slot.is_some() {
            return Ok(true);
        }

        if let Some(parent) = self.target_path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let mut opts = OpenOptions::new();
        opts.read(true).write(true).create(true);
        #[cfg(windows)]
        {
            // Share mode 0 grants exclusive read/write access on Windows.
            opts.share_mode(0);
        }
        let file = opts.open(&self.target_path).map_err(|err| {
            SamError::storage_io(format!(
                "Failed to acquire exclusive lock on '{}': {err}",
                self.target_path.display()
            ))
        })?;
        *slot = Some(file);
        Ok(true)
    }

    /// Returns true while the exclusive file lock is actively held.
    pub fn is_locked(&self) -> bool {
        self.held_file
            .lock()
            .map(|slot| slot.is_some())
            .unwrap_or(false)
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn locks_file_exclusively_and_releases_cleanly_on_disable()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let path = dir.path().join("RobloxCookies.dat");
        let guard = RobloxCookiesLockGuard::for_path(&path);

        assert!(guard.set_locked(true)?);
        assert!(guard.is_locked());

        // Second open must fail with a sharing violation while locked.
        let competing = OpenOptions::new().read(true).write(true).open(&path);
        assert!(competing.is_err());

        assert!(!guard.set_locked(false)?);
        assert!(!guard.is_locked());

        // File opens cleanly again immediately after release.
        let reopened = OpenOptions::new().read(true).write(true).open(&path);
        assert!(reopened.is_ok());
        Ok(())
    }
}
