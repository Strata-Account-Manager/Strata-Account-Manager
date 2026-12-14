//! Typed error code catalog for Strata Account Manager (`SAM`).
//!
//! @version 1.0.3
//! Changelog:
//! - 1.0.3 (2026-12-13): Add platform unsupported, process launch, remote unauthorized, and update verification error codes.
//! - 1.0.2 (2026-12-13): Add proxy exhaustion, proxy collision, Roblox API rejection, and interactive challenge codes.
//! - 1.0.1 (2026-12-13): Remove internal specification tags from public doc comments.
//! - 1.0.0 (2026-12-13): Initial structured error code enum.

use serde::{Deserialize, Serialize};
use std::fmt;

/// Machine-readable error classification shared across core and UI layers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// Caller supplied invalid or malformed input data.
    InvalidInput,
    /// Cryptographic key derivation, encryption, or decryption failed.
    CryptoFailure,
    /// Vault binary header, checksum, or ciphertext integrity check failed.
    VaultCorrupted,
    /// Vault has not been unlocked with a master password or OS key.
    VaultLocked,
    /// Vault refused an unsafe mutation (for example, accidental empty overwrite).
    VaultGuardRejected,
    /// Filesystem read, write, sync, or atomic rename operation failed.
    StorageIo,
    /// Configuration key is unknown, immutable, or outside valid bounds.
    ConfigValidation,
    /// Two-factor secret or backup code could not be parsed or evaluated.
    InvalidTotpSecret,
    /// Legacy vault or external import file could not be decoded or parsed.
    LegacyImportFailed,
    /// Outbound HTTP or proxy transport request failed.
    NetworkFailure,
    /// All configured Geo-IP providers failed or timed out.
    GeoIpLookupFailed,
    /// Login was paused because the active exit IP belongs to Vietnam (`VN`).
    VietnamRegionBlocked,
    /// Proxy pool or failover strategy has zero online proxies available.
    ProxyPoolExhausted,
    /// Dedicated proxy or exit IP collision was detected during assignment.
    ProxyCollision,
    /// Roblox public API returned a structured rejection or rate-limit error.
    RobloxApiRejected,
    /// An interactive CAPTCHA, passkey, or manual 2FA prompt is required from the user.
    InteractiveChallengeRequired,
    /// Requested OS capability is unavailable on the current platform.
    PlatformUnsupported,
    /// Launching or inspecting an external game client process failed.
    ProcessLaunchFailed,
    /// Local API or mobile companion request failed authentication or permission checks.
    RemoteUnauthorized,
    /// Auto-update package failed SHA-256 digest or Ed25519 signature verification.
    UpdateVerificationFailed,
    /// Unexpected internal invariant violation.
    Internal,
}

impl ErrorCode {
    /// Returns a stable snake_case identifier string for audit logs and telemetry-free diagnostics.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InvalidInput => "invalid_input",
            Self::CryptoFailure => "crypto_failure",
            Self::VaultCorrupted => "vault_corrupted",
            Self::VaultLocked => "vault_locked",
            Self::VaultGuardRejected => "vault_guard_rejected",
            Self::StorageIo => "storage_io",
            Self::ConfigValidation => "config_validation",
            Self::InvalidTotpSecret => "invalid_totp_secret",
            Self::LegacyImportFailed => "legacy_import_failed",
            Self::NetworkFailure => "network_failure",
            Self::GeoIpLookupFailed => "geo_ip_lookup_failed",
            Self::VietnamRegionBlocked => "vietnam_region_blocked",
            Self::ProxyPoolExhausted => "proxy_pool_exhausted",
            Self::ProxyCollision => "proxy_collision",
            Self::RobloxApiRejected => "roblox_api_rejected",
            Self::InteractiveChallengeRequired => "interactive_challenge_required",
            Self::PlatformUnsupported => "platform_unsupported",
            Self::ProcessLaunchFailed => "process_launch_failed",
            Self::RemoteUnauthorized => "remote_unauthorized",
            Self::UpdateVerificationFailed => "update_verification_failed",
            Self::Internal => "internal",
        }
    }

    /// Returns whether callers may meaningfully retry the failing operation.
    pub const fn is_retryable(self) -> bool {
        matches!(
            self,
            Self::NetworkFailure | Self::GeoIpLookupFailed | Self::StorageIo
        )
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}
