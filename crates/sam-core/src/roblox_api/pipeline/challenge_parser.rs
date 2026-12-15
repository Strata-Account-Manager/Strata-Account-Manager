//! Parser for Roblox `rblx-challenge-*` HTTP 403 challenge envelopes.
//!
//! Handles `challengeMetadata` encoded either as a JSON object or as a nested JSON string,
//! unwraps `chef` generic challenge wrappers, and preserves the original `actionType`.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-15): Classify ProofOfWork explicitly, avoid defaulting non-2SV challenges to Authenticator, and support twoStepVerificationChallengeId / shouldShowRememberDeviceCheckbox metadata keys.
//! - 1.0.1 (2026-12-14): Expand TwoStepMediaType and ChallengeKind to cover all 7 Roblox verification methods (Authenticator, Email, SMS, RecoveryCodes, CrossDevice, Passkey, SecurityKey) plus Reauthentication and AccountPin.
//! - 1.0.0 (2026-12-13): Initial ChallengeEnvelopeParser supporting string/object metadata and chef unwrapping.

use crate::error::{SamError, SamResult};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Classified Roblox challenge mechanism.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChallengeKind {
    /// Two-step verification (Authenticator, Email, SMS, RecoveryCode, CrossDevice, Passkey, SecurityKey).
    TwoStepVerification,
    /// Arkose / FunCaptcha interactive verification.
    Captcha,
    /// Roblox browser Proof-of-Work anti-automation challenge (must be completed in browser).
    ProofOfWork,
    /// Hardware or biometric passkey verification.
    Passkey,
    /// FIDO2 hardware security key verification.
    SecurityKey,
    /// Security questions prompt.
    SecurityQuestions,
    /// Password re-authentication prompt.
    Reauthentication,
    /// Account PIN unlock prompt.
    AccountPin,
    /// Unrecognized challenge type name.
    Other(String),
}

/// Two-step verification delivery channel extracted from challenge metadata or user configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TwoStepMediaType {
    /// RFC 6238 Authenticator app TOTP.
    Authenticator,
    /// One-time code delivered via verified email.
    Email,
    /// One-time code delivered via SMS.
    Sms,
    /// Account recovery backup code.
    RecoveryCode,
    /// Trusted cross-device approval prompt.
    CrossDevice,
    /// Device passkey (TouchID / FaceID / Windows Hello).
    Passkey,
    /// Hardware FIDO2 / WebAuthn security key.
    SecurityKey,
    /// Unspecified media type.
    Unknown,
}

impl TwoStepMediaType {
    /// Parses a Roblox API media type string into a typed [`TwoStepMediaType`].
    pub fn from_roblox_str(raw: &str) -> Self {
        parse_media_type(raw)
    }

    /// Returns the human-readable English display label for UI selection.
    pub const fn display_label(self) -> &'static str {
        match self {
            Self::Authenticator => "Authenticator App (TOTP)",
            Self::Email => "Email Verification Code",
            Self::Sms => "SMS Text Code",
            Self::RecoveryCode => "Recovery Backup Code",
            Self::CrossDevice => "Trusted Device Prompt",
            Self::Passkey => "Passkey (Biometric / Device)",
            Self::SecurityKey => "Hardware Security Key",
            Self::Unknown => "Verification Code",
        }
    }
}

/// Decoded Roblox `rblx-challenge-*` envelope ready for automatic or interactive resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedChallengeEnvelope {
    /// Outer `rblx-challenge-id` header value.
    pub challenge_id: String,
    /// Raw `rblx-challenge-type` header value (e.g., `"twostepverification"`).
    pub raw_challenge_type: String,
    /// Typed challenge kind classification.
    pub kind: ChallengeKind,
    /// Inner two-step challenge ID (may differ from outer `rblx-challenge-id`).
    pub inner_challenge_id: String,
    /// Preserved Roblox `actionType` string (e.g., `"Generic"`, `"PasswordChange"`).
    pub action_type: String,
    /// Optional Roblox numeric user ID parsed from metadata.
    pub user_id: Option<u64>,
    /// Optional two-step verification channel.
    pub media_type: TwoStepMediaType,
    /// Whether Roblox requested `rememberDevice` support.
    pub remember_device: bool,
}

/// Decodes and normalizes Roblox HTTP 403 challenge response headers.
pub struct ChallengeEnvelopeParser;

impl ChallengeEnvelopeParser {
    /// Parses `rblx-challenge-id`, `rblx-challenge-type`, and base64 `rblx-challenge-metadata`.
    pub fn parse(
        challenge_id: &str,
        challenge_type: &str,
        metadata_base64: &str,
    ) -> SamResult<ParsedChallengeEnvelope> {
        let decoded_bytes = BASE64_STD
            .decode(metadata_base64.trim())
            .map_err(|err| SamError::roblox_api(format!("Invalid base64 challenge metadata: {err}")))?;
        let raw_value: Value = serde_json::from_slice(&decoded_bytes)
            .map_err(|err| SamError::roblox_api(format!("Invalid JSON challenge metadata: {err}")))?;

        // Accept either a JSON object OR a double-encoded JSON string.
        let normalized = normalize_json_value(raw_value)?;
        let (effective_type, meta_obj) = unwrap_chef_envelope(challenge_type, normalized)?;

        let kind = classify_challenge_type(&effective_type);
        let inner_challenge_id = ["challengeId", "twoStepVerificationChallengeId", "genericChallengeId"]
            .iter()
            .find_map(|key| {
                meta_obj
                    .get(*key)
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or(challenge_id.trim())
            .to_owned();

        let action_type = meta_obj
            .get("actionType")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Generic")
            .to_owned();

        let user_id = meta_obj.get("userId").and_then(parse_json_u64);
        let media_type = meta_obj
            .get("mediaType")
            .and_then(Value::as_str)
            .map(parse_media_type)
            .unwrap_or_else(|| {
                if kind == ChallengeKind::TwoStepVerification {
                    TwoStepMediaType::Authenticator
                } else {
                    TwoStepMediaType::Unknown
                }
            });
        let remember_device = meta_obj
            .get("rememberDevice")
            .or_else(|| meta_obj.get("shouldShowRememberDeviceCheckbox"))
            .and_then(Value::as_bool)
            .unwrap_or(false);

        Ok(ParsedChallengeEnvelope {
            challenge_id: challenge_id.trim().to_owned(),
            raw_challenge_type: effective_type,
            kind,
            inner_challenge_id,
            action_type,
            user_id,
            media_type,
            remember_device,
        })
    }
}

fn normalize_json_value(value: Value) -> SamResult<Value> {
    match value {
        Value::String(inner_str) => serde_json::from_str::<Value>(&inner_str).map_err(|err| {
            SamError::roblox_api(format!("Failed to decode nested string challengeMetadata: {err}"))
        }),
        other => Ok(other),
    }
}

fn unwrap_chef_envelope(challenge_type: &str, value: Value) -> SamResult<(String, Value)> {
    let trimmed_type = challenge_type.trim();
    if trimmed_type.eq_ignore_ascii_case("chef")
        || trimmed_type.eq_ignore_ascii_case("generic")
    {
        if let Some(nested_type) = value.get("challengeType").and_then(Value::as_str) {
            let nested_meta = match value.get("challengeMetadata") {
                Some(raw_nested) => normalize_json_value(raw_nested.clone())?,
                None => value.clone(),
            };
            return Ok((nested_type.to_owned(), nested_meta));
        }
    }
    Ok((trimmed_type.to_owned(), value))
}

fn classify_challenge_type(raw: &str) -> ChallengeKind {
    match raw.trim().to_ascii_lowercase().as_str() {
        "twostepverification" => ChallengeKind::TwoStepVerification,
        "captcha" | "arkose" => ChallengeKind::Captcha,
        "proofofwork" | "proof_of_work" | "pow" => ChallengeKind::ProofOfWork,
        "passkey" => ChallengeKind::Passkey,
        "securitykey" | "security_key" => ChallengeKind::SecurityKey,
        "securityquestions" | "security_questions" => ChallengeKind::SecurityQuestions,
        "reauthentication" | "password" => ChallengeKind::Reauthentication,
        "accountpin" | "account_pin" => ChallengeKind::AccountPin,
        other => ChallengeKind::Other(other.to_owned()),
    }
}

fn parse_media_type(raw: &str) -> TwoStepMediaType {
    match raw.trim().to_ascii_lowercase().as_str() {
        "authenticator" => TwoStepMediaType::Authenticator,
        "email" => TwoStepMediaType::Email,
        "sms" => TwoStepMediaType::Sms,
        "recoverycode" | "recovery_code" | "recoverycodes" | "recovery_codes" => {
            TwoStepMediaType::RecoveryCode
        }
        "crossdevice" | "cross_device" => TwoStepMediaType::CrossDevice,
        "passkey" => TwoStepMediaType::Passkey,
        "securitykey" | "security_key" => TwoStepMediaType::SecurityKey,
        _ => TwoStepMediaType::Unknown,
    }
}

fn parse_json_u64(val: &Value) -> Option<u64> {
    val.as_u64()
        .or_else(|| val.as_str().and_then(|s| s.trim().parse::<u64>().ok()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_both_object_and_double_encoded_string_metadata_and_unwraps_chef()
    -> Result<(), Box<dyn std::error::Error>> {
        // Case 1: Standard JSON object metadata.
        let obj_json = r#"{"userId":"123456","challengeId":"inner-1","actionType":"PasswordChange","mediaType":"Authenticator"}"#;
        let obj_b64 = BASE64_STD.encode(obj_json);
        let parsed_obj =
            ChallengeEnvelopeParser::parse("outer-1", "twostepverification", &obj_b64)?;
        assert_eq!(parsed_obj.kind, ChallengeKind::TwoStepVerification);
        assert_eq!(parsed_obj.action_type, "PasswordChange");
        assert_eq!(parsed_obj.user_id, Some(123_456));
        assert_eq!(parsed_obj.inner_challenge_id, "inner-1");

        // Case 2: Double-encoded JSON string metadata wrapped in a `chef` envelope.
        let nested_str = serde_json::to_string(obj_json)?;
        let chef_json = format!(
            r#"{{"challengeType":"twostepverification","challengeMetadata":{nested_str}}}"#
        );
        let chef_b64 = BASE64_STD.encode(chef_json);
        let parsed_chef = ChallengeEnvelopeParser::parse("outer-2", "chef", &chef_b64)?;
        assert_eq!(parsed_chef.kind, ChallengeKind::TwoStepVerification);
        assert_eq!(parsed_chef.action_type, "PasswordChange");
        assert_eq!(parsed_chef.user_id, Some(123_456));

        // Case 3: Proof-of-Work challenge must NEVER default to Authenticator TOTP.
        let pow_b64 = BASE64_STD.encode(r#"{"sessionId":"pow-sess-1","artifacts":"{}"}"#);
        let parsed_pow = ChallengeEnvelopeParser::parse("outer-pow", "proofofwork", &pow_b64)?;
        assert_eq!(parsed_pow.kind, ChallengeKind::ProofOfWork);
        assert_eq!(parsed_pow.media_type, TwoStepMediaType::Unknown);
        Ok(())
    }
}
