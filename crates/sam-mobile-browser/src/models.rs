//! Request and response models for the native mobile browser and OS Save File picker plugin.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-15): Add observer_script, detected_login_source, and SaveMobileFileRequest / SaveMobileFileOutcome for native iOS & Android file save location pickers.
//! - 1.0.1 (2026-12-15): Add optional hba_seed_script and companion_cookies fields for cross-platform Mobile HBA WebView seeding and session cookie capture.
//! - 1.0.0 (2026-12-14): Initial OpenMobileBrowserRequest and MobileBrowserOutcome DTOs.

use serde::{Deserialize, Serialize};

/// Payload sent to the native iOS (`WKWebView`) or Android (`WebView`) browser sheet.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenMobileBrowserRequest {
    /// Target URL to load (for example `https://www.roblox.com/login` or `/home`).
    pub url: String,
    /// Safe header title shown on the native browser sheet.
    pub account_title: String,
    /// Optional existing `.ROBLOSECURITY` cookie to inject in browse mode.
    pub existing_cookie: Option<String>,
    /// Optional non-secret companion cookies (`name=value`) to inject alongside `existing_cookie`.
    #[serde(default)]
    pub companion_cookies: Vec<String>,
    /// Optional ephemeral `document_start` JS bootstrap seeding SAM's ECDSA P-256 HBA keypair.
    #[serde(default)]
    pub hba_seed_script: Option<String>,
    /// Optional secret-free `document_start` JS script observing which Roblox login method was used.
    #[serde(default)]
    pub observer_script: Option<String>,
    /// Optional username prefill for login/recovery mode.
    pub prefill_username: Option<String>,
    /// Optional password prefill for login/recovery mode.
    pub prefill_password: Option<String>,
    /// When true, automatically closes the WebView and releases RAM upon capturing a fresh cookie.
    pub capture_and_close: bool,
}

/// Result returned when the native mobile browser sheet captures a cookie or is closed by the user.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MobileBrowserOutcome {
    /// True if a live `.ROBLOSECURITY` cookie was captured.
    #[serde(default)]
    pub captured: bool,
    /// Captured `.ROBLOSECURITY` cookie token if present.
    #[serde(default)]
    pub cookie: Option<String>,
    /// Captured non-secret Roblox companion cookies (`name=value`).
    #[serde(default)]
    pub companion_cookies: Vec<String>,
    /// Optional observed login method slug (`user_pass`, `email_one_time_code`, `passkey`, `quick_login`).
    #[serde(default)]
    pub detected_login_source: Option<String>,
    /// True once the native browser sheet was dismissed and memory cleared.
    #[serde(default)]
    pub closed: bool,
}

/// Request sent to iOS (`UIDocumentPickerViewController`) or Android (`ACTION_CREATE_DOCUMENT`)
/// to let the user choose where to save a staged export file.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveMobileFileRequest {
    /// Absolute path to the temporary staged file inside the app sandbox cache.
    pub temp_path: String,
    /// Suggested file name including extension (e.g. `sam-accounts-20261215.csv`).
    pub default_name: String,
    /// Standard MIME type (e.g. `text/csv`, `application/json`, `application/zip`).
    pub mime_type: String,
}

/// Outcome returned after the native mobile Save File picker finishes or is cancelled.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveMobileFileOutcome {
    /// True when the user chose a destination and the file was written cleanly.
    #[serde(default)]
    pub saved: bool,
    /// True when the user dismissed the picker without saving.
    #[serde(default)]
    pub cancelled: bool,
    /// Safe human-readable location label or URI returned by the OS picker.
    #[serde(default)]
    pub display_path: Option<String>,
    /// Final saved file name.
    #[serde(default)]
    pub file_name: Option<String>,
}
