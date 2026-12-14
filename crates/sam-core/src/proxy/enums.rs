//! Core proxy protocol, authentication, health, rotation, and routing enums.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Extract proxy enum types into dedicated module for clean single-responsibility layout.

use crate::security::SecretString;
use serde::{Deserialize, Serialize};

/// Supported upstream proxy transport protocols.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProxyScheme {
    /// Plain HTTP CONNECT / forward proxy.
    #[default]
    Http,
    /// HTTPS TLS-encrypted proxy tunnel.
    Https,
    /// SOCKS4 proxy.
    Socks4,
    /// SOCKS4a proxy with remote DNS resolution.
    Socks4a,
    /// SOCKS5 proxy.
    Socks5,
    /// SOCKS5h proxy with remote DNS resolution.
    Socks5h,
}

impl ProxyScheme {
    /// Returns the lowercase URI scheme string.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Https => "https",
            Self::Socks4 => "socks4",
            Self::Socks4a => "socks4a",
            Self::Socks5 => "socks5",
            Self::Socks5h => "socks5h",
        }
    }

    /// Parses a scheme label case-insensitively, defaulting to [`ProxyScheme::Http`].
    pub fn parse_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "https" => Self::Https,
            "socks4" => Self::Socks4,
            "socks4a" => Self::Socks4a,
            "socks5" => Self::Socks5,
            "socks5h" => Self::Socks5h,
            _ => Self::Http,
        }
    }

    /// Returns true if this scheme is any SOCKS4 or SOCKS5 protocol.
    pub const fn is_socks(self) -> bool {
        matches!(
            self,
            Self::Socks4 | Self::Socks4a | Self::Socks5 | Self::Socks5h
        )
    }
}

/// Proxy authentication mode and zeroized secret credentials.
#[derive(Debug, Clone, Default)]
pub enum ProxyAuthConfig {
    /// No authentication required.
    #[default]
    None,
    /// Standard username + password credentials (Basic for HTTP, RFC 1929 for SOCKS5).
    UserPass {
        /// Proxy username.
        username: String,
        /// Zeroized proxy password.
        password: SecretString,
    },
    /// Provider token sent via `Proxy-Authorization: Bearer <token>` or custom header.
    BearerToken {
        /// Optional custom header name (defaults to `Proxy-Authorization`).
        header_name: Option<String>,
        /// Zeroized bearer/API token.
        token: SecretString,
    },
    /// Whitelisted source IP authentication.
    IpWhitelist,
}

impl ProxyAuthConfig {
    /// Returns true if authentication credentials must be negotiated on outbound connections.
    pub const fn requires_credentials(&self) -> bool {
        matches!(self, Self::UserPass { .. } | Self::BearerToken { .. })
    }

    /// Returns the username component used in sticky-session deduplication keys.
    pub fn dedup_username(&self) -> Option<String> {
        match self {
            Self::UserPass { username, .. } => Some(username.clone()),
            _ => None,
        }
    }
}

/// Operational health state reported by [`crate::proxy::ProxyHealthProber`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProxyHealthState {
    /// Never probed yet.
    #[default]
    Unknown,
    /// Verified reachable with valid exit IP response.
    Online,
    /// Unreachable, timed out, or authentication rejected.
    Offline,
    /// Health probe currently in progress.
    Checking,
}

/// Automatic rotation cadence attached to a proxy or pool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "mode", content = "value", rename_all = "snake_case")]
pub enum ProxyRotationPolicy {
    /// No automatic rotation.
    #[default]
    Static,
    /// Rotate after every `N` outbound HTTP requests.
    PerRequests(u64),
    /// Rotate after every `N` accounts processed in a batch.
    PerAccounts(u64),
    /// Rotate after every `N` elapsed seconds.
    IntervalSeconds(u64),
}

/// Proxy pool load-balancing and selection strategy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PoolSelectionAlgorithm {
    /// Cycles deterministically through online pool members.
    #[default]
    RoundRobin,
    /// Picks the online member with the lowest measured RTT latency.
    LowestLatency,
    /// Picks the online member with the fewest active leases and bindings.
    LeastActiveLeases,
    /// Picks a random online member.
    Random,
    /// Deterministically hashes `account_id` onto an online member for session affinity.
    StickyAccount,
    /// Prefers online proxies whose detected exit country is not Vietnam (`VN`).
    NonVietnamPreferred,
}

/// Per-account proxy binding mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProxyAssignmentMode {
    /// No explicit assignment (falls back to global default or direct).
    #[default]
    None,
    /// Exclusive proxy reserved for a single account (collision-guarded).
    Dedicated,
    /// Proxy shared across multiple accounts.
    Shared,
    /// Dynamic selection from a configured [`crate::proxy::ProxyPoolConfig`].
    Pool,
}
