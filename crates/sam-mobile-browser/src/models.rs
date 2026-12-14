//! Request and response models for the native mobile in-app browser plugin.
//!
//! @version 1.0.0
//! Changelog:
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
    /// True once the native browser sheet was dismissed and memory cleared.
    #[serde(default)]
    pub closed: bool,
}
