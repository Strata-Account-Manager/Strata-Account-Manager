//! Shared metadata and response DTOs for two-factor authentication management.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-14): Mark TwoFactorConfigTool as single-account only for safe per-account 2FA management.
//! - 1.0.0 (2026-12-13): Extract 2FA metadata and response parsers from TwoFactorConfigTool.

use crate::tools::{CredentialRequirement, ToolCategory, ToolMetadata};
use serde::{Deserialize, Serialize};

/// Static metadata for `TwoFactorConfigTool`.
pub const TWO_FACTOR_CONFIG_META: ToolMetadata = ToolMetadata {
    id: "two_factor_config",
    name: "Two-Factor & Passkey Manager",
    description: "Inspects 2FA/Passkey methods and enables or disables Authenticator, Email, or SMS 2FA.",
    category: ToolCategory::AccountSecurity,
    supports_batch: false,
    credential_requirement: CredentialRequirement::RequiresCookie,
};

/// Active 2FA configuration summary returned by Roblox.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TwoFactorConfigSummary {
    /// Primary enabled media type (`Authenticator`, `Email`, `SecurityKey`, `None`).
    pub primary_media_type: String,
    /// True if Authenticator TOTP is enabled.
    pub authenticator_enabled: bool,
    /// True if Email 2FA is enabled.
    pub email_enabled: bool,
    /// True if SMS 2FA is enabled.
    pub sms_enabled: bool,
    /// True if Passkey / Security Key is registered and enabled.
    pub passkey_enabled: bool,
}

#[derive(Debug, Deserialize)]
struct TwoStepConfigJson {
    #[serde(rename = "primaryMediaType", default)]
    primary_media_type: String,
    #[serde(default)]
    methods: Vec<TwoStepMethodJson>,
}

#[derive(Debug, Deserialize)]
struct TwoStepMethodJson {
    #[serde(rename = "mediaType", default)]
    media_type: String,
    #[serde(default)]
    enabled: bool,
}

/// Response returned by the authenticator `enable` endpoint.
#[derive(Debug, Deserialize)]
pub(crate) struct EnableAuthSetupJson {
    #[serde(rename = "setupToken", default)]
    pub(crate) setup_token: Option<String>,
    #[serde(rename = "manualEntryKey", default)]
    pub(crate) manual_entry_key: Option<String>,
}

/// Parses Roblox's `/v1/users/{uid}/configuration` JSON into `TwoFactorConfigSummary`.
pub(crate) fn parse_two_factor_summary(body: &str) -> Result<TwoFactorConfigSummary, String> {
    let parsed: TwoStepConfigJson =
        serde_json::from_str(body).map_err(|err| format!("Invalid 2FA configuration JSON: {err}"))?;

    let has_enabled = |target: &str| {
        parsed
            .methods
            .iter()
            .any(|m| m.enabled && m.media_type.eq_ignore_ascii_case(target))
    };

    Ok(TwoFactorConfigSummary {
        primary_media_type: parsed.primary_media_type,
        authenticator_enabled: has_enabled("Authenticator"),
        email_enabled: has_enabled("Email"),
        sms_enabled: has_enabled("SMS"),
        passkey_enabled: has_enabled("SecurityKey") || has_enabled("Passkey"),
    })
}
