//! DTO models and method-option descriptors for interactive Roblox 2FA verification.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-15): Add explicit ProofOfWork and generic browser-required challenge labels in browser_fallback_option.
//! - 1.0.0 (2026-12-14): Split ChallengeMethodOption and configuration response models from interactive_challenge.rs.

use crate::roblox_api::pipeline::{ChallengeKind, TwoStepMediaType};
use serde::{Deserialize, Serialize};

/// UI-ready verification option supported by a specific Roblox account for a challenge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChallengeMethodOption {
    /// Two-step media channel identifier.
    pub media_type: TwoStepMediaType,
    /// Human-readable English label shown in the verification modal.
    pub label: String,
    /// Whether the user enters a verification code (6-digit OTP or recovery code).
    pub requires_code_input: bool,
    /// Whether Roblox exposes an explicit Send / Resend Code action for this channel.
    pub supports_send_code: bool,
    /// Whether completion requires native WebAuthn/CAPTCHA in an isolated browser window.
    pub requires_browser: bool,
    /// True if this channel is the account's primary 2FA method.
    pub is_primary: bool,
}

#[derive(Debug, Deserialize)]
pub(crate) struct TwoStepConfigResponse {
    #[serde(rename = "primaryMediaType", default)]
    pub primary_media_type: String,
    #[serde(default)]
    pub methods: Vec<TwoStepConfigMethod>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct TwoStepConfigMethod {
    #[serde(rename = "mediaType", default)]
    pub media_type: String,
    #[serde(default)]
    pub enabled: bool,
}

#[derive(Debug, Deserialize)]
pub(crate) struct VerifyTokenPayload {
    #[serde(rename = "verificationToken", default)]
    pub verification_token: Option<String>,
}

pub(crate) fn build_method_option(
    media_type: TwoStepMediaType,
    is_primary: bool,
) -> ChallengeMethodOption {
    let (requires_code_input, supports_send_code, requires_browser) = match media_type {
        TwoStepMediaType::Authenticator | TwoStepMediaType::RecoveryCode => (true, false, false),
        TwoStepMediaType::Email | TwoStepMediaType::Sms => (true, true, false),
        TwoStepMediaType::CrossDevice => (false, true, false),
        TwoStepMediaType::Passkey | TwoStepMediaType::SecurityKey => (false, false, true),
        TwoStepMediaType::Unknown => (true, false, false),
    };
    ChallengeMethodOption {
        media_type,
        label: media_type.display_label().to_owned(),
        requires_code_input,
        supports_send_code,
        requires_browser,
        is_primary,
    }
}

pub(crate) fn browser_fallback_option(
    kind: &ChallengeKind,
    media_type: TwoStepMediaType,
) -> ChallengeMethodOption {
    let (mt, label) = match kind {
        ChallengeKind::Passkey => (TwoStepMediaType::Passkey, "Passkey (Complete in Browser)"),
        ChallengeKind::SecurityKey => (
            TwoStepMediaType::SecurityKey,
            "Hardware Security Key (Complete in Browser)",
        ),
        ChallengeKind::ProofOfWork => (
            TwoStepMediaType::Unknown,
            "Browser Verification Required (Proof-of-Work)",
        ),
        ChallengeKind::Captcha => (
            TwoStepMediaType::Unknown,
            "Browser Verification Required (CAPTCHA)",
        ),
        _ => (
            if media_type == TwoStepMediaType::Authenticator {
                TwoStepMediaType::Unknown
            } else {
                media_type
            },
            "Complete Verification in Isolated Browser",
        ),
    };
    ChallengeMethodOption {
        media_type: mt,
        label: label.to_owned(),
        requires_code_input: false,
        supports_send_code: false,
        requires_browser: true,
        is_primary: true,
    }
}
