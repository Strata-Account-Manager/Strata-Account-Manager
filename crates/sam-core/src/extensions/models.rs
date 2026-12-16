//! Domain models and typed reports for SAM cross-platform Chromium extension management.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-16): Add Disabled status, manifest icon/ID fields, structured ExtensionErrorCategory/ExtensionFailureDetail, and ExtensionImportOutcome.
//! - 1.0.0 (2026-12-16): Initial platform-agnostic models for extension syncing, manifests, profile import, and two-way storage sync.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Origin source kind for a discovered browser extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtensionSourceKind {
    /// Local `.crx` archive placed in `SAMData/Extensions/`.
    ArchiveCrx,
    /// Local `.zip` archive placed in `SAMData/Extensions/`.
    ArchiveZip,
    /// Extension downloaded from a Chrome Web Store link.
    StoreLink,
    /// Extension downloaded from a direct `.crx` URL.
    DirectCrxLink,
    /// Unpacked directory containing `manifest.json` dropped directly into `SAMData/Extensions/`.
    UnpackedFolder,
}

/// Classification of an extracted link inside a link list file or user paste box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtensionLinkKind {
    /// Chrome Web Store detail URL carrying a 32-character extension ID.
    Store,
    /// Direct HTTP(S) URL pointing to a `.crx` package.
    DirectCrx,
}

/// Normalized extension link parsed from `.txt`, `.log`, `.md`, `.docx`, `.xlsx`, or UI input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionLinkEntry {
    /// Normalized HTTPS/HTTP URL.
    pub url: String,
    /// Link classification (`store` or `direct_crx`).
    pub kind: ExtensionLinkKind,
    /// 32-character lowercase Chrome Web Store ID when `kind == Store`.
    pub extension_id: Option<String>,
}

/// Validated metadata parsed from an unpacked extension's `manifest.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionManifestMeta {
    /// Human-readable extension name (localized `__MSG_*__` keys resolved when available).
    pub name: String,
    /// Extension version string (for example, `4.8.1`).
    pub version: String,
    /// Chrome Manifest format version (`2` or `3`).
    pub manifest_version: u32,
    /// Optional short description from `manifest.json`.
    pub description: Option<String>,
    /// Optional lightweight `data:` URI extracted from `manifest.json` icons (<= 128 KiB).
    #[serde(default)]
    pub icon_data_uri: Option<String>,
    /// Optional 32-character `a-p` extension ID derived from `manifest.json`'s `"key"` field.
    #[serde(default)]
    pub derived_id: Option<String>,
}

/// Operational health status of an extension entry after sync.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtensionItemStatus {
    /// Validated, unpacked, enabled, and ready to pass to Chromium.
    Active,
    /// Validated and unpacked, but intentionally disabled by the user (not passed to Chromium).
    Disabled,
    /// Skipped because identical content or link was already active.
    Duplicate,
    /// Failed download, unpack, or `manifest.json` validation.
    Error,
}

fn default_enabled_true() -> bool {
    true
}

/// High-level error category rendered as a colored badge inside SAM's Extension Error modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtensionErrorCategory {
    /// Archive magic bytes or ZIP/CRX payload is corrupted or truncated.
    CorruptedArchive,
    /// Archive or folder is missing a root `manifest.json`.
    MissingManifest,
    /// `manifest.json` is malformed or missing required fields (`name`, `version`, `manifest_version`).
    InvalidExtension,
    /// Remote Chrome Web Store or direct `.crx` download failed (HTTP 404, HTML page, or network error).
    DownloadFailed,
    /// File extension is not a supported extension package, link list, or folder.
    UnsupportedFile,
    /// Browser refused runtime extension loading (for example, Google Chrome 137+ CDP block).
    LoadBlocked,
    /// Local filesystem read/write permission or I/O failure.
    IoError,
}

/// Structured, human-readable failure item rendered inside `ExtensionErrorModal`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionFailureDetail {
    /// Source filename, folder name, or URL that failed.
    pub source_label: String,
    /// High-level category badge for quick diagnosis.
    pub category: ExtensionErrorCategory,
    /// Exact technical error reason in English.
    pub message: String,
    /// Concise actionable remediation tip for the user.
    pub hint: String,
}

/// Structured record describing one extension processed during sync.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledExtensionRecord {
    /// Stable tracking key (filename, extension ID, or direct-link hash key).
    pub key: String,
    /// Human-readable display name (`manifest.json` name or source label on error).
    pub name: String,
    /// Extension version string when manifest parsed successfully.
    pub version: String,
    /// Manifest format version (`2` or `3`, or `0` when failed before manifest parse).
    pub manifest_version: u32,
    /// Origin source type (`archive_crx`, `archive_zip`, `store_link`, `direct_crx_link`, `unpacked_folder`).
    pub source_kind: ExtensionSourceKind,
    /// Source filename or URL label shown in UI and logs.
    pub source_label: String,
    /// Optional 32-character Chrome Web Store ID.
    pub store_id: Option<String>,
    /// BLAKE3 hex content digest when available.
    pub content_hash: Option<String>,
    /// Canonical unpacked directory path passed to Chromium (forward slashes on Windows).
    pub unpacked_dir: Option<String>,
    /// Optional short description parsed from `manifest.json`.
    #[serde(default)]
    pub description: Option<String>,
    /// Optional embedded icon `data:` URI extracted from the unpacked extension folder.
    #[serde(default)]
    pub icon_data_uri: Option<String>,
    /// Whether this extension is enabled for Chromium launches.
    #[serde(default = "default_enabled_true")]
    pub enabled: bool,
    /// Operational status (`active`, `disabled`, `duplicate`, or `error`).
    pub status: ExtensionItemStatus,
    /// Diagnostic detail or error message.
    pub detail: Option<String>,
}

/// Structured English log line emitted by the extension subsystem for Live Console forwarding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionLogEntry {
    /// Severity level (`info`, `warn`, `error`).
    pub level: String,
    /// Human-readable redacted English message.
    pub message: String,
}

impl ExtensionLogEntry {
    /// Creates an informational log entry.
    pub fn info(message: impl Into<String>) -> Self {
        Self { level: "info".to_owned(), message: message.into() }
    }

    /// Creates a warning log entry.
    pub fn warn(message: impl Into<String>) -> Self {
        Self { level: "warn".to_owned(), message: message.into() }
    }

    /// Creates an error log entry.
    pub fn error(message: impl Into<String>) -> Self {
        Self { level: "error".to_owned(), message: message.into() }
    }
}

/// Complete outcome produced after synchronizing `SAMData/Extensions/` with `SAMData/ExtensionsUnpacked/`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionSyncSummary {
    /// Canonical absolute paths of active unpacked extension directories ready for Chromium launch.
    pub active_dirs: Vec<PathBuf>,
    /// Normalized forward-slash string paths ready for `--load-extension` / `--disable-extensions-except`.
    pub active_launch_paths: Vec<String>,
    /// Detailed per-extension records (active, duplicate, and error items) for UI display.
    pub items: Vec<InstalledExtensionRecord>,
    /// Number of archives downloaded from links during this sync.
    pub downloaded_count: usize,
    /// Number of packages freshly unpacked or updated during this sync.
    pub unpacked_count: usize,
    /// Number of stale unpacked directories removed after their sources were deleted.
    pub removed_count: usize,
    /// Number of valid extensions currently disabled by the user.
    #[serde(default)]
    pub disabled_count: usize,
    /// Descriptions of skipped duplicate packages or links.
    pub skipped_duplicates: Vec<String>,
    /// Descriptions of download, unpack, or manifest validation errors.
    pub errors: Vec<String>,
    /// Structured failure items with category badges and remediation hints for the error modal.
    #[serde(default)]
    pub failure_details: Vec<ExtensionFailureDetail>,
    /// Structured English audit log entries generated during sync.
    pub logs: Vec<ExtensionLogEntry>,
}

/// Result returned after validating and importing one or more user-selected extension files/folders.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionImportOutcome {
    /// Number of valid files, folders, or links accepted into `SAMData/Extensions/`.
    pub imported_count: usize,
    /// Number of duplicate items skipped cleanly.
    pub skipped_duplicates: usize,
    /// Structured list of invalid, corrupted, or unsupported items rejected before acceptance.
    pub failures: Vec<ExtensionFailureDetail>,
    /// Full post-import sync summary.
    pub summary: ExtensionSyncSummary,
}

/// Extension discovered inside an isolated Chromium user profile (`Default/Extensions/<id>/<ver>/`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileExtensionCandidate {
    /// 32-character Chrome extension identifier.
    pub extension_id: String,
    /// Resolved extension name from `manifest.json`.
    pub name: String,
    /// Highest installed version folder found in the profile.
    pub version: String,
    /// Manifest format version (`2` or `3`).
    pub manifest_version: u32,
    /// Profile directory name where this extension was found (for example, `chromium_abc123`).
    pub profile_name: String,
    /// Full filesystem path to the version folder containing `manifest.json`.
    pub source_dir: PathBuf,
    /// Canonical Chrome Web Store URL candidate for downloading the official `.crx`.
    pub store_url: String,
    /// Optional embedded icon `data:` URI extracted from the profile's unpacked folder.
    #[serde(default)]
    pub icon_data_uri: Option<String>,
}

/// Summary returned after two-way extension storage sync between shared store and an account profile.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageSyncReport {
    /// Number of newer files copied during sync.
    pub files_copied: usize,
    /// Number of files skipped because the destination was already newer or identical.
    pub files_skipped_up_to_date: usize,
    /// Number of files skipped because they were temporarily locked or unreadable.
    pub files_skipped_locked: usize,
    /// Whether the `.sync.lock` file lock was cleanly acquired (false means lock wait timed out).
    pub lock_acquired: bool,
}
