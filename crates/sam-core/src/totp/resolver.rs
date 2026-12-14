//! RFC 6238 TOTP and static 6-digit backup code resolver.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-13): Remove internal task and bug-tracking tags from comments.
//! - 1.0.0 (2026-12-13): Initial RFC 6238 HMAC-SHA1 TOTP generator with static 6-digit backup support.

use crate::error::{SamError, SamResult};
use crate::security::SecretString;
use chrono::Utc;
use data_encoding::BASE32_NOPAD;
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha1::Sha1;
use zeroize::Zeroizing;

type HmacSha1 = Hmac<Sha1>;

/// Default TOTP time step in seconds (RFC 6238 standard for Roblox Authenticator).
pub const TOTP_PERIOD_SECONDS: u64 = 30;

/// Number of decimal digits produced for Roblox 2FA codes.
pub const TOTP_DIGITS: u32 = 6;

/// Indicates whether a resolved 2FA code was generated dynamically or taken verbatim.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TwoFactorCodeSource {
    /// Dynamically derived from a Base32 TOTP secret (RFC 6238).
    Totp,
    /// Provided directly as a static 6-digit backup or one-time code.
    StaticBackupCode,
}

/// Output produced by [`TotpOrBackupResolver`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedTwoFactorCode {
    /// Six-digit numeric verification code.
    pub code: String,
    /// Origin classification of the code.
    pub source: TwoFactorCodeSource,
    /// Remaining validity window in seconds (`None` for static 6-digit codes).
    pub ttl_seconds: Option<u64>,
}

/// Resolves either a Base32 RFC 6238 TOTP secret or a static 6-digit numeric code.
pub struct TotpOrBackupResolver;

impl TotpOrBackupResolver {
    /// Resolves a verification code using the current UTC wall-clock timestamp.
    pub fn resolve(secret: &SecretString) -> SamResult<ResolvedTwoFactorCode> {
        let now_secs = u64::try_from(Utc::now().timestamp())
            .map_err(|_| SamError::totp("System clock returned a negative Unix timestamp"))?;
        Self::resolve_at(secret, now_secs)
    }

    /// Resolves a verification code at an explicit Unix timestamp (in seconds).
    pub fn resolve_at(
        secret: &SecretString,
        unix_timestamp_secs: u64,
    ) -> SamResult<ResolvedTwoFactorCode> {
        let compact: String = secret
            .expose_secret()
            .chars()
            .filter(|ch| !ch.is_whitespace() && *ch != '-')
            .collect();

        if compact.is_empty() {
            return Err(SamError::totp("Two-factor secret or backup code is empty"));
        }

        // Static 6-digit backup or one-time code passthrough.
        if compact.len() == 6 && compact.bytes().all(|b| b.is_ascii_digit()) {
            return Ok(ResolvedTwoFactorCode {
                code: compact,
                source: TwoFactorCodeSource::StaticBackupCode,
                ttl_seconds: None,
            });
        }

        let normalized = compact.trim_end_matches('=').to_ascii_uppercase();
        let key_bytes = Zeroizing::new(
            BASE32_NOPAD
                .decode(normalized.as_bytes())
                .map_err(|_| SamError::totp("Invalid Base32 TOTP secret format"))?,
        );
        if key_bytes.is_empty() {
            return Err(SamError::totp("Decoded Base32 TOTP key is empty"));
        }

        let code = compute_hotp_sha1(&key_bytes, unix_timestamp_secs / TOTP_PERIOD_SECONDS)?;
        let elapsed = unix_timestamp_secs % TOTP_PERIOD_SECONDS;
        let ttl = TOTP_PERIOD_SECONDS - elapsed;

        Ok(ResolvedTwoFactorCode {
            code,
            source: TwoFactorCodeSource::Totp,
            ttl_seconds: Some(ttl),
        })
    }
}

fn compute_hotp_sha1(key: &[u8], counter: u64) -> SamResult<String> {
    let mut mac = HmacSha1::new_from_slice(key)
        .map_err(|_| SamError::totp("Failed to initialize HMAC-SHA1 for TOTP"))?;
    mac.update(&counter.to_be_bytes());
    let digest = mac.finalize().into_bytes();

    let offset = usize::from(digest[19] & 0x0f);
    let binary = ((u32::from(digest[offset]) & 0x7f) << 24)
        | (u32::from(digest[offset + 1]) << 16)
        | (u32::from(digest[offset + 2]) << 8)
        | u32::from(digest[offset + 3]);

    let modulo = 10u32.pow(TOTP_DIGITS);
    Ok(format!("{:06}", binary % modulo))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_rfc6238_sha1_test_vectors() -> Result<(), Box<dyn std::error::Error>> {
        // RFC 6238 ASCII secret "12345678901234567890" encoded in Base32.
        let rfc_secret = SecretString::new("GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ");

        // Standard RFC 6238 SHA-1 vectors (truncated to last 6 digits).
        let vectors: &[(u64, &str, u64)] = &[
            (59, "287082", 1),
            (1_111_111_109, "081804", 1),
            (1_111_111_111, "050471", 29),
            (1_234_567_890, "005924", 30),
            (2_000_000_000, "279037", 10),
        ];

        for &(timestamp, expected_code, expected_ttl) in vectors {
            let resolved = TotpOrBackupResolver::resolve_at(&rfc_secret, timestamp)?;
            assert_eq!(resolved.code, expected_code);
            assert_eq!(resolved.source, TwoFactorCodeSource::Totp);
            assert_eq!(resolved.ttl_seconds, Some(expected_ttl));
        }
        Ok(())
    }

    #[test]
    fn accepts_spaced_lowercase_base32_and_static_six_digit_codes()
    -> Result<(), Box<dyn std::error::Error>> {
        let spaced = SecretString::new("gezd gnbv-gy3t qojq gezd gnbv gy3t qojq===");
        let dynamic = TotpOrBackupResolver::resolve_at(&spaced, 59)?;
        assert_eq!(dynamic.code, "287082");

        let static_backup = SecretString::new(" 482 910 ");
        let resolved = TotpOrBackupResolver::resolve_at(&static_backup, 1_700_000_000)?;
        assert_eq!(resolved.code, "482910");
        assert_eq!(resolved.source, TwoFactorCodeSource::StaticBackupCode);
        assert_eq!(resolved.ttl_seconds, None);
        Ok(())
    }

    #[test]
    fn rejects_empty_or_invalid_base32() {
        let empty = SecretString::new("   ");
        assert!(TotpOrBackupResolver::resolve_at(&empty, 100).is_err());

        let invalid = SecretString::new("NOT!VALID!BASE32");
        assert!(TotpOrBackupResolver::resolve_at(&invalid, 100).is_err());
    }
}
