//! Structured, redaction-safe error type for Strata Account Manager (`SAM`).
//!
//! @version 1.0.3
//! Changelog:
//! - 1.0.3 (2026-12-13): Add constructors for platform, process launch, remote unauthorized, and update verification errors.
//! - 1.0.2 (2026-12-13): Add constructors for proxy exhaustion, proxy collision, Roblox API rejection, and challenge errors.
//! - 1.0.1 (2026-12-13): Generalize legacy import error doc comment.
//! - 1.0.0 (2026-12-13): Initial SamError, SamResult, and redaction-safe UI payload.

use crate::error::ErrorCode;
use crate::security::SensitiveDataRedactor;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Convenience result alias used across all `sam-core` modules.
pub type SamResult<T> = Result<T, SamError>;

/// Secret-scrubbed error payload safe to serialize across Tauri IPC and logs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SerializableError {
    /// Stable snake_case error classification code.
    pub code: ErrorCode,
    /// Human-readable English diagnostic message guaranteed to be redacted.
    pub message: String,
    /// Indicates whether retrying the operation may succeed.
    pub retryable: bool,
}

/// Primary typed error returned by `sam-core` services.
#[derive(Debug, Error)]
#[error("[{code}] {message}")]
pub struct SamError {
    code: ErrorCode,
    message: String,
}

impl SamError {
    /// Constructs a new `SamError`, immediately scrubbing any accidental secret tokens.
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        let redacted = SensitiveDataRedactor::redact_str(&message.into());
        Self {
            code,
            message: redacted,
        }
    }

    /// Creates an invalid-input error.
    pub fn invalid_input(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::InvalidInput, message)
    }

    /// Creates a cryptographic error.
    pub fn crypto(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::CryptoFailure, message)
    }

    /// Creates a vault-corruption error.
    pub fn vault_corrupted(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::VaultCorrupted, message)
    }

    /// Creates a vault-locked error.
    pub fn vault_locked(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::VaultLocked, message)
    }

    /// Creates a vault-guard rejection error.
    pub fn vault_guard(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::VaultGuardRejected, message)
    }

    /// Creates a filesystem or storage I/O error.
    pub fn storage_io(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::StorageIo, message)
    }

    /// Creates a configuration validation error.
    pub fn config(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::ConfigValidation, message)
    }

    /// Creates a TOTP parsing or evaluation error.
    pub fn totp(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::InvalidTotpSecret, message)
    }

    /// Creates a legacy import decoding or parsing error.
    pub fn legacy_import(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::LegacyImportFailed, message)
    }

    /// Creates a network transport error.
    pub fn network(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::NetworkFailure, message)
    }

    /// Creates a Geo-IP lookup error.
    pub fn geo_ip(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::GeoIpLookupFailed, message)
    }

    /// Creates a fail-closed proxy pool exhaustion error.
    pub fn proxy_pool_exhausted(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::ProxyPoolExhausted, message)
    }

    /// Creates a dedicated proxy or exit IP collision error.
    pub fn proxy_collision(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::ProxyCollision, message)
    }

    /// Creates a structured Roblox API rejection error.
    pub fn roblox_api(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::RobloxApiRejected, message)
    }

    /// Creates an interactive challenge required error.
    pub fn interactive_challenge(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::InteractiveChallengeRequired, message)
    }

    /// Creates a platform-unsupported capability error.
    pub fn platform_unsupported(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::PlatformUnsupported, message)
    }

    /// Creates a process launch or OS inspection failure error.
    pub fn process_launch(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::ProcessLaunchFailed, message)
    }

    /// Creates a remote API or mobile companion authorization error.
    pub fn remote_unauthorized(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::RemoteUnauthorized, message)
    }

    /// Creates an auto-update cryptographic integrity error.
    pub fn update_verification(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::UpdateVerificationFailed, message)
    }

    /// Creates an internal invariant error.
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Internal, message)
    }

    /// Returns the structured error classification code.
    pub const fn code(&self) -> ErrorCode {
        self.code
    }

    /// Returns the redacted English diagnostic message.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// Converts this error into a JSON-serializable payload safe for UI and IPC.
    pub fn to_serializable(&self) -> SerializableError {
        SerializableError {
            code: self.code,
            message: SensitiveDataRedactor::redact_str(&self.message),
            retryable: self.code.is_retryable(),
        }
    }
}

impl From<std::io::Error> for SamError {
    fn from(err: std::io::Error) -> Self {
        Self::storage_io(format!("Storage I/O error ({}): {}", err.kind(), err))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_serializes_all_codes_and_redacts_secrets() -> Result<(), Box<dyn std::error::Error>> {
        let leaked = "Failed with _|WARNING:-DO-NOT-SHARE-THIS.--Sharing-this-will-allow-someone-to-log-in-as-you-and-to-steal-your-ROBUX-and-items.|_ABC123SECRETTOKEN";
        let err = SamError::network(leaked);
        let payload = err.to_serializable();
        let json = serde_json::to_string(&payload)?;

        assert_eq!(payload.code, ErrorCode::NetworkFailure);
        assert!(payload.retryable);
        assert!(!json.contains("ABC123SECRETTOKEN"));
        assert!(json.contains("[REDACTED]"));

        let codes = [
            ErrorCode::InvalidInput,
            ErrorCode::CryptoFailure,
            ErrorCode::VaultCorrupted,
            ErrorCode::VaultLocked,
            ErrorCode::VaultGuardRejected,
            ErrorCode::StorageIo,
            ErrorCode::ConfigValidation,
            ErrorCode::InvalidTotpSecret,
            ErrorCode::LegacyImportFailed,
            ErrorCode::NetworkFailure,
            ErrorCode::GeoIpLookupFailed,
            ErrorCode::VietnamRegionBlocked,
            ErrorCode::ProxyPoolExhausted,
            ErrorCode::ProxyCollision,
            ErrorCode::RobloxApiRejected,
            ErrorCode::InteractiveChallengeRequired,
            ErrorCode::PlatformUnsupported,
            ErrorCode::ProcessLaunchFailed,
            ErrorCode::RemoteUnauthorized,
            ErrorCode::UpdateVerificationFailed,
            ErrorCode::Internal,
        ];
        for code in codes {
            let item = SamError::new(code, format!("Diagnostic for {code}"));
            let encoded = serde_json::to_string(&item.to_serializable())?;
            let decoded: SerializableError = serde_json::from_str(&encoded)?;
            assert_eq!(decoded.code, code);
            assert_eq!(decoded.retryable, code.is_retryable());
        }
        Ok(())
    }
}
