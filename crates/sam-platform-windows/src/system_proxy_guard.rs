//! Opt-in crash-safe Windows WinInet System Proxy manager with recovery journal and watchdog support.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-13): Delegate WinInet registry operations to wininet_registry module.
//! - 1.0.0 (2026-12-13): Initial CrashSafeWindowsSystemProxy with recovery journal, loopback bridge validation, and watchdog spawning.

pub use crate::wininet_registry::SystemProxySnapshot;
use crate::wininet_registry;
use sam_core::error::{SamError, SamResult};
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

/// On-disk recovery journal read by `sam-proxy-watchdog` on abnormal parent termination.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SystemProxyRecoveryJournal {
    /// PID of the owning `SAM` process.
    pub owner_pid: u32,
    /// Target endpoint applied by `SAM` (always host:port or loopback relay without credentials).
    pub applied_proxy_server: String,
    /// Original WinInet settings captured before activation.
    pub original: SystemProxySnapshot,
    /// True while the override is active and requires recovery if the owner dies unexpectedly.
    pub active: bool,
}

/// Manages opt-in Windows System Proxy activation with guaranteed crash recovery.
pub struct CrashSafeWindowsSystemProxy {
    journal_path: PathBuf,
    watchdog_exe: Option<PathBuf>,
    watchdog_child: Option<Child>,
}

impl CrashSafeWindowsSystemProxy {
    /// Creates a new manager storing its recovery journal at `journal_path`.
    pub fn new(journal_path: impl Into<PathBuf>, watchdog_exe: Option<PathBuf>) -> Self {
        Self {
            journal_path: journal_path.into(),
            watchdog_exe,
            watchdog_child: None,
        }
    }

    /// Validates that `endpoint` is WinInet-compatible (no embedded `user:pass@` credentials).
    /// Callers with authenticated or SOCKS5 proxies must pass their `LocalLoopbackProxyBridge` address.
    pub fn validate_wininet_endpoint(endpoint: &str) -> SamResult<String> {
        let trimmed = endpoint.trim();
        if trimmed.is_empty() {
            return Err(SamError::invalid_input(
                "System proxy endpoint must not be empty",
            ));
        }
        if trimmed.contains('@') {
            return Err(SamError::invalid_input(
                "WinInet Registry cannot store proxy credentials; route authenticated or SOCKS5 proxies through LocalLoopbackProxyBridge (127.0.0.1:<port>) first",
            ));
        }
        Ok(trimmed.to_owned())
    }

    /// Writes `journal` atomically to disk prior to changing Windows Internet Settings.
    pub fn write_journal(path: &Path, journal: &SystemProxyRecoveryJournal) -> SamResult<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let encoded = serde_json::to_string_pretty(journal)
            .map_err(|err| SamError::internal(format!("Failed serializing proxy journal: {err}")))?;
        let tmp = path.with_extension("journal.tmp");
        {
            let mut file = OpenOptions::new()
                .create(true)
                .truncate(true)
                .write(true)
                .open(&tmp)?;
            file.write_all(encoded.as_bytes())?;
            file.sync_all()?;
        }
        if fs::rename(&tmp, path).is_err() {
            fs::copy(&tmp, path)?;
            let _ = fs::remove_file(&tmp);
        }
        Ok(())
    }

    /// Reads an existing recovery journal from disk.
    pub fn read_journal(path: &Path) -> SamResult<SystemProxyRecoveryJournal> {
        let raw = fs::read_to_string(path)?;
        serde_json::from_str(&raw)
            .map_err(|err| SamError::storage_io(format!("Invalid proxy recovery journal: {err}")))
    }

    /// Reads the current HKCU WinInet proxy settings on Windows.
    pub fn read_wininet_snapshot() -> SamResult<SystemProxySnapshot> {
        wininet_registry::read_wininet_snapshot()
    }

    /// Applies `snapshot` to HKCU WinInet Internet Settings and notifies Windows immediately.
    pub fn apply_wininet_snapshot(snapshot: &SystemProxySnapshot) -> SamResult<()> {
        wininet_registry::apply_wininet_snapshot(snapshot)
    }

    /// Enables the opt-in system proxy after persisting the recovery journal and launching the watchdog.
    pub fn enable(&mut self, endpoint: &str) -> SamResult<()> {
        let validated = Self::validate_wininet_endpoint(endpoint)?;
        let original = Self::read_wininet_snapshot()?;
        let journal = SystemProxyRecoveryJournal {
            owner_pid: std::process::id(),
            applied_proxy_server: validated.clone(),
            original,
            active: true,
        };
        Self::write_journal(&self.journal_path, &journal)?;

        if let Some(exe) = &self.watchdog_exe
            && exe.is_file()
        {
            let child = Command::new(exe)
                .arg("--parent-pid")
                .arg(std::process::id().to_string())
                .arg("--journal")
                .arg(&self.journal_path)
                .spawn()
                .map_err(|err| {
                    SamError::process_launch(format!("Failed spawning sam-proxy-watchdog: {err}"))
                })?;
            self.watchdog_child = Some(child);
        }

        Self::apply_wininet_snapshot(&SystemProxySnapshot {
            proxy_enable: 1,
            proxy_server: Some(validated),
            proxy_override: Some("localhost;127.*;10.*;192.168.*;<local>".to_owned()),
        })
    }

    /// Restores the original WinInet snapshot from the journal and clears the active flag.
    pub fn restore_and_disable(&mut self) -> SamResult<()> {
        if self.journal_path.exists() {
            let mut journal = Self::read_journal(&self.journal_path)?;
            if journal.active {
                Self::apply_wininet_snapshot(&journal.original)?;
                journal.active = false;
                Self::write_journal(&self.journal_path, &journal)?;
            }
            let _ = fs::remove_file(&self.journal_path);
        }
        if let Some(mut child) = self.watchdog_child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        Ok(())
    }
}

impl Drop for CrashSafeWindowsSystemProxy {
    fn drop(&mut self) {
        let _ = self.restore_and_disable();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn rejects_credentialed_endpoint_and_round_trips_recovery_journal()
    -> Result<(), Box<dyn std::error::Error>> {
        assert!(
            CrashSafeWindowsSystemProxy::validate_wininet_endpoint("user:pass@1.2.3.4:8080")
                .is_err()
        );
        assert_eq!(
            CrashSafeWindowsSystemProxy::validate_wininet_endpoint("127.0.0.1:49152")?,
            "127.0.0.1:49152"
        );

        let dir = tempdir()?;
        let path = dir.path().join("system_proxy_recovery.journal");
        let journal = SystemProxyRecoveryJournal {
            owner_pid: 4242,
            applied_proxy_server: "127.0.0.1:49152".to_owned(),
            original: SystemProxySnapshot {
                proxy_enable: 0,
                proxy_server: None,
                proxy_override: Some("<local>".to_owned()),
            },
            active: true,
        };
        CrashSafeWindowsSystemProxy::write_journal(&path, &journal)?;
        let loaded = CrashSafeWindowsSystemProxy::read_journal(&path)?;
        assert_eq!(loaded, journal);
        Ok(())
    }
}
