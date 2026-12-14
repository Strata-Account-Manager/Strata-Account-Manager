//! Rotating, redaction-enforced structured audit logger.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-13): Remove internal task/rule tags from module docs.
//! - 1.0.0 (2026-12-13): Initial rotating JSONL audit logger with live broadcast channel.

use crate::error::{SamError, SamResult};
use crate::security::SensitiveDataRedactor;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tokio::sync::broadcast;

/// Severity level for structured audit log records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum AuditLevel {
    /// Fine-grained diagnostic event.
    Debug,
    /// Normal operational milestone.
    Info,
    /// Recoverable anomaly or safety warning.
    Warn,
    /// Operation failure requiring attention.
    Error,
}

/// Single secret-scrubbed English audit log entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditLogEntry {
    /// Event creation timestamp in UTC.
    pub timestamp_utc: DateTime<Utc>,
    /// Severity level.
    pub level: AuditLevel,
    /// Subsystem identifier (e.g., `vault`, `region_guard`, `importer`).
    pub category: String,
    /// Redacted English diagnostic message.
    pub message: String,
    /// Optional non-sensitive account UUID associated with the event.
    pub account_id: Option<String>,
}

/// Rotating English audit logger writing JSONL records and streaming to the Live Console.
pub struct StructuredAuditLogger {
    log_dir: PathBuf,
    file_name: String,
    max_file_bytes: u64,
    max_rotated_files: usize,
    write_lock: Mutex<()>,
    broadcaster: broadcast::Sender<AuditLogEntry>,
}

impl StructuredAuditLogger {
    /// Creates a new rotating logger storing files inside `log_dir`.
    pub fn new(
        log_dir: impl Into<PathBuf>,
        max_file_bytes: u64,
        max_rotated_files: usize,
    ) -> SamResult<Self> {
        let dir = log_dir.into();
        fs::create_dir_all(&dir)?;
        let (broadcaster, _) = broadcast::channel(256);
        Ok(Self {
            log_dir: dir,
            file_name: "sam-audit.log".to_owned(),
            max_file_bytes: max_file_bytes.max(1024),
            max_rotated_files: max_rotated_files.max(1),
            write_lock: Mutex::new(()),
            broadcaster,
        })
    }

    /// Subscribes to the live redacted audit stream for UI Live Console display.
    pub fn subscribe(&self) -> broadcast::Receiver<AuditLogEntry> {
        self.broadcaster.subscribe()
    }

    /// Returns the path of the active primary log file.
    pub fn active_log_path(&self) -> PathBuf {
        self.log_dir.join(&self.file_name)
    }

    /// Scrubs and appends an audit record, rotating the active file when it exceeds `max_file_bytes`.
    pub fn log(
        &self,
        level: AuditLevel,
        category: impl Into<String>,
        message: impl Into<String>,
        account_id: Option<String>,
    ) -> SamResult<AuditLogEntry> {
        let entry = AuditLogEntry {
            timestamp_utc: Utc::now(),
            level,
            category: SensitiveDataRedactor::redact_str(&category.into()),
            message: SensitiveDataRedactor::redact_str(&message.into()),
            account_id: account_id.map(|id| SensitiveDataRedactor::redact_str(&id)),
        };

        let mut encoded = serde_json::to_string(&entry)
            .map_err(|err| SamError::internal(format!("Failed to serialize audit entry: {err}")))?;
        encoded.push('\n');

        {
            let _guard = self
                .write_lock
                .lock()
                .map_err(|_| SamError::internal("Audit logger mutex was poisoned"))?;

            let active = self.active_log_path();
            self.rotate_if_needed(&active, encoded.len() as u64)?;

            let mut file = OpenOptions::new().create(true).append(true).open(&active)?;
            file.write_all(encoded.as_bytes())?;
            file.flush()?;
        }

        let _ = self.broadcaster.send(entry.clone());
        Ok(entry)
    }

    fn rotate_if_needed(&self, active_path: &Path, incoming_bytes: u64) -> SamResult<()> {
        let current_size = match fs::metadata(active_path) {
            Ok(meta) => meta.len(),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => 0,
            Err(err) => return Err(SamError::from(err)),
        };

        if current_size == 0 || current_size.saturating_add(incoming_bytes) <= self.max_file_bytes {
            return Ok(());
        }

        for index in (1..=self.max_rotated_files).rev() {
            let target = self.rotated_path(index);
            if index == self.max_rotated_files {
                if target.exists() {
                    fs::remove_file(&target)?;
                }
            } else {
                let source = self.rotated_path(index);
                let next = self.rotated_path(index + 1);
                if source.exists() {
                    fs::rename(&source, &next)?;
                }
            }
        }

        if active_path.exists() {
            fs::rename(active_path, self.rotated_path(1))?;
        }
        Ok(())
    }

    fn rotated_path(&self, index: usize) -> PathBuf {
        self.log_dir.join(format!("{}.{index}", self.file_name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn rotates_files_and_redacts_secrets_from_disk_and_stream()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let logger = StructuredAuditLogger::new(dir.path(), 1024, 2)?;
        let mut rx = logger.subscribe();

        let secret_msg = "Login failed with _|WARNING:-DO-NOT-SHARE-THIS.--Sharing-this-will-allow-someone-to-log-in-as-you-and-to-steal-your-ROBUX-and-items.|_SUPERSECRET99 and socks5://bob:Pass123@1.2.3.4:1080";
        for idx in 0..12 {
            let entry = logger.log(
                AuditLevel::Warn,
                "auth",
                format!("Attempt #{idx}: {secret_msg}"),
                None,
            )?;
            assert!(!entry.message.contains("SUPERSECRET99"));
            assert!(!entry.message.contains("Pass123"));
        }

        let streamed = rx.try_recv()?;
        assert!(!streamed.message.contains("SUPERSECRET99"));
        assert!(streamed.message.contains("[REDACTED]"));

        let rotated = dir.path().join("sam-audit.log.1");
        assert!(rotated.exists(), "Expected rotated log file sam-audit.log.1");

        let active_content = fs::read_to_string(logger.active_log_path())?;
        let rotated_content = fs::read_to_string(&rotated)?;
        assert!(!active_content.contains("SUPERSECRET99"));
        assert!(!rotated_content.contains("SUPERSECRET99"));
        assert!(!rotated_content.contains("Pass123"));
        Ok(())
    }
}
