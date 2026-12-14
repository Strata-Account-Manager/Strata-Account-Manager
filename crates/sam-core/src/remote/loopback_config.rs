//! Configuration, permission flags, and Host/Origin/Bearer validation for `LocalLoopbackApiServer`.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Initial LoopbackApiConfig, granular permissions, and CSRF/DNS-rebinding guards.

use crate::security::SecretString;
use serde::{Deserialize, Serialize};

/// Fine-grained authorization flags for the local loopback HTTP API.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoopbackApiPermissions {
    /// Allows `GET /v1/accounts` (metadata summary only; never returns cookies).
    pub allow_get_accounts: bool,
    /// Allows `POST /v1/accounts/{username}/launch`.
    pub allow_launch: bool,
    /// Allows `PATCH /v1/accounts/{username}/description`.
    pub allow_edit: bool,
    /// Allows `GET /v1/accounts/{username}/cookie` (disabled by default).
    pub allow_get_cookie: bool,
}

impl Default for LoopbackApiPermissions {
    fn default() -> Self {
        Self {
            allow_get_accounts: true,
            allow_launch: false,
            allow_edit: false,
            allow_get_cookie: false,
        }
    }
}

/// Configuration for `LocalLoopbackApiServer` (disabled by default; strictly binds `127.0.0.1`).
#[derive(Debug, Clone)]
pub struct LoopbackApiConfig {
    /// Whether the local loopback server is enabled (default `false`).
    pub enabled: bool,
    /// Loopback TCP port on `127.0.0.1` (`0` selects an ephemeral port for tests).
    pub port: u16,
    /// Mandatory non-empty Bearer token verified in constant time.
    pub bearer_token: SecretString,
    /// Granular endpoint permissions.
    pub permissions: LoopbackApiPermissions,
}

impl LoopbackApiConfig {
    /// Creates a conservative loopback configuration with the provided Bearer token.
    pub fn with_token(port: u16, bearer_token: SecretString) -> Self {
        Self {
            enabled: false,
            port,
            bearer_token,
            permissions: LoopbackApiPermissions::default(),
        }
    }
}

/// Validates HTTP `Host`, `Origin`, and `Authorization: Bearer` headers against CSRF and DNS rebinding.
pub struct LoopbackRequestGuard;

impl LoopbackRequestGuard {
    /// Returns true only if `host` refers strictly to `127.0.0.1` or `localhost` (with optional port).
    pub fn is_valid_loopback_host(host: Option<&str>) -> bool {
        let Some(raw) = host.map(str::trim).filter(|h| !h.is_empty()) else {
            return false;
        };
        let host_only = raw.split(':').next().unwrap_or("");
        host_only.eq_ignore_ascii_case("127.0.0.1") || host_only.eq_ignore_ascii_case("localhost")
    }

    /// Rejects cross-origin browser requests (`Origin` must be absent or strictly loopback).
    pub fn is_valid_origin(origin: Option<&str>) -> bool {
        let Some(raw) = origin.map(str::trim).filter(|o| !o.is_empty()) else {
            return true;
        };
        let Ok(parsed) = url::Url::parse(raw) else {
            return false;
        };
        matches!(parsed.scheme(), "http" | "https")
            && matches!(parsed.host_str(), Some("127.0.0.1" | "localhost"))
    }

    /// Verifies `Authorization: Bearer <token>` in constant time; rejects empty tokens.
    pub fn is_authorized_bearer(auth_header: Option<&str>, expected: &SecretString) -> bool {
        if expected.expose_secret().trim().is_empty() {
            return false;
        }
        let Some(raw) = auth_header.map(str::trim) else {
            return false;
        };
        let Some(provided) = raw.strip_prefix("Bearer ").map(str::trim) else {
            return false;
        };
        if provided.is_empty() {
            return false;
        }
        expected.constant_time_eq_str(provided)
    }
}
