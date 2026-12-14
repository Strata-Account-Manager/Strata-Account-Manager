//! Proxy profile, pool, assignment, and deduplication models.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-13): Extract enum definitions into proxy/enums.rs for single-responsibility clarity.
//! - 1.0.0 (2026-12-13): Initial ProxyProfile, ProxyPoolConfig, ProxyAssignment, and ProxyDedupKey models.

use crate::importers::ImportedProxyEntry;
use crate::proxy::{
    PoolSelectionAlgorithm, ProxyAssignmentMode, ProxyAuthConfig, ProxyHealthState,
    ProxyRotationPolicy, ProxyScheme,
};
use crate::security::SecretString;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Canonical deduplication key preserving sticky sub-user sessions on shared gateways.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProxyDedupKey {
    /// Proxy protocol scheme.
    pub scheme: ProxyScheme,
    /// Lowercased hostname or IPv6 literal without surrounding brackets.
    pub host_lower: String,
    /// TCP port.
    pub port: u16,
    /// Optional username differentiating sticky residential sub-sessions.
    pub username: Option<String>,
    /// Optional explicit sticky session identifier.
    pub session_id: Option<String>,
}

/// Complete configuration and live diagnostic state for a single proxy server.
#[derive(Debug, Clone)]
pub struct ProxyProfile {
    /// Unique proxy identifier.
    pub id: String,
    /// Human-friendly display label.
    pub name: String,
    /// Transport protocol scheme.
    pub scheme: ProxyScheme,
    /// Hostname or IP address (IPv6 stored without brackets).
    pub host: String,
    /// TCP port (`1..=65535`).
    pub port: u16,
    /// Authentication configuration.
    pub auth: ProxyAuthConfig,
    /// Automatic rotation policy.
    pub rotation: ProxyRotationPolicy,
    /// Optional sticky session identifier.
    pub session_id: Option<String>,
    /// Whether TLS certificate validation is enforced.
    pub verify_ssl: bool,
    /// Optional custom TLS SNI server name.
    pub sni_server_name: Option<String>,
    /// Connection establishment timeout in milliseconds.
    pub connect_timeout_ms: u64,
    /// Per-request read timeout in milliseconds.
    pub read_timeout_ms: u64,
    /// Maximum idle connections retained per host.
    pub max_connections: usize,
    /// Enables HTTP keep-alive connection pooling.
    pub keep_alive: bool,
    /// Optional operator notes.
    pub notes: String,
    /// Latest health probe state.
    pub health_state: ProxyHealthState,
    /// Last observed public exit IP.
    pub exit_ip: Option<String>,
    /// Last observed ISO 3166-1 alpha-2 exit country code (e.g., `"SG"`, `"US"`, `"VN"`).
    pub country_code: Option<String>,
    /// Last measured single-endpoint RTT in milliseconds.
    pub latency_ms: Option<u64>,
    /// Timestamp of the last completed health probe.
    pub last_checked_utc: Option<DateTime<Utc>>,
}

impl ProxyProfile {
    /// Creates a new proxy profile with safe default timeouts and pooling parameters.
    pub fn new(scheme: ProxyScheme, host: impl Into<String>, port: u16) -> Self {
        let cleaned_host = strip_ipv6_brackets(host.into().trim());
        let label = format_host_port(&cleaned_host, port);
        Self {
            id: Uuid::new_v4().to_string(),
            name: label,
            scheme,
            host: cleaned_host,
            port,
            auth: ProxyAuthConfig::None,
            rotation: ProxyRotationPolicy::Static,
            session_id: None,
            verify_ssl: true,
            sni_server_name: None,
            connect_timeout_ms: 10_000,
            read_timeout_ms: 15_000,
            max_connections: 10,
            keep_alive: true,
            notes: String::new(),
            health_state: ProxyHealthState::Unknown,
            exit_ip: None,
            country_code: None,
            latency_ms: None,
            last_checked_utc: None,
        }
    }

    /// Computes the deduplication key preserving distinct sticky sessions on the same gateway.
    pub fn dedup_key(&self) -> ProxyDedupKey {
        ProxyDedupKey {
            scheme: self.scheme,
            host_lower: self.host.to_ascii_lowercase(),
            port: self.port,
            username: self.auth.dedup_username(),
            session_id: self.session_id.clone(),
        }
    }

    /// Returns a secret-free `scheme://host:port` endpoint string (IPv6 bracketed).
    pub fn display_endpoint(&self) -> String {
        format!(
            "{}://{}",
            self.scheme.as_str(),
            format_host_port(&self.host, self.port)
        )
    }

    /// Formats the host and port with RFC 3986 brackets when `host` is an IPv6 literal.
    pub fn canonical_host_port(&self) -> String {
        format_host_port(&self.host, self.port)
    }

    /// Builds a `reqwest`-compatible proxy URL containing embedded Basic/SOCKS credentials if set.
    pub fn to_transport_url(&self) -> SecretString {
        let host_port = self.canonical_host_port();
        match &self.auth {
            ProxyAuthConfig::UserPass { username, password } => {
                let enc_user = percent_encode_userinfo(username);
                let enc_pass = percent_encode_userinfo(password.expose_secret());
                SecretString::new(format!(
                    "{}://{enc_user}:{enc_pass}@{host_port}",
                    self.scheme.as_str()
                ))
            }
            _ => SecretString::new(format!("{}://{host_port}", self.scheme.as_str())),
        }
    }
}

impl From<ImportedProxyEntry> for ProxyProfile {
    fn from(entry: ImportedProxyEntry) -> Self {
        let mut profile = Self::new(
            ProxyScheme::parse_lossy(&entry.proxy_type),
            entry.host,
            entry.port,
        );
        profile.id = entry.id;
        if !entry.name.trim().is_empty() {
            profile.name = entry.name;
        }
        profile.auth = match entry.auth_type.as_str() {
            "user_pass" => match (entry.username, entry.password) {
                (Some(username), Some(password)) => ProxyAuthConfig::UserPass { username, password },
                _ => ProxyAuthConfig::None,
            },
            "token" => match entry.token {
                Some(token) => ProxyAuthConfig::BearerToken {
                    header_name: None,
                    token,
                },
                None => ProxyAuthConfig::None,
            },
            "ip_whitelist" => ProxyAuthConfig::IpWhitelist,
            _ => ProxyAuthConfig::None,
        };
        profile.session_id = entry.session_id;
        profile.notes = entry.notes;
        profile.verify_ssl = entry.verify_ssl;
        profile.connect_timeout_ms = entry.timeout_conn_ms.max(500);
        profile.read_timeout_ms = entry.timeout_read_ms.max(500);
        profile
    }
}

/// Named group of proxies selected dynamically according to [`PoolSelectionAlgorithm`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProxyPoolConfig {
    /// Unique pool identifier.
    pub id: String,
    /// Human-readable pool name.
    pub name: String,
    /// Load-balancing algorithm.
    pub algorithm: PoolSelectionAlgorithm,
    /// Member proxy IDs belonging to this pool.
    pub proxy_ids: Vec<String>,
    /// Automatic rotation cadence for pool leases.
    pub rotation: ProxyRotationPolicy,
    /// When true, fails closed if zero members are currently `Online`.
    pub strict_online_only: bool,
}

/// Per-account proxy routing assignment stored alongside accounts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProxyAssignment {
    /// Target account UUID.
    pub account_id: Uuid,
    /// Routing assignment mode.
    pub mode: ProxyAssignmentMode,
    /// Proxy ID for `Dedicated` or `Shared` modes.
    pub proxy_id: Option<String>,
    /// Pool ID for `Pool` mode.
    pub pool_id: Option<String>,
}

/// Formats `host:port`, wrapping bare IPv6 addresses in `[...]`.
pub(crate) fn format_host_port(host: &str, port: u16) -> String {
    let bare = strip_ipv6_brackets(host);
    if bare.contains(':') {
        format!("[{bare}]:{port}")
    } else {
        format!("{bare}:{port}")
    }
}

pub(crate) fn strip_ipv6_brackets(host: &str) -> String {
    host.strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(host)
        .to_owned()
}

fn percent_encode_userinfo(raw: &str) -> String {
    let mut encoded = String::with_capacity(raw.len());
    for byte in raw.bytes() {
        let unreserved = byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~');
        if unreserved {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dedup_key_preserves_distinct_sticky_sessions_and_brackets_ipv6() {
        let mut p1 = ProxyProfile::new(ProxyScheme::Socks5h, "gw.residential.net", 1080);
        p1.auth = ProxyAuthConfig::UserPass {
            username: "user-session-1".to_owned(),
            password: SecretString::new("p@ss:1"),
        };
        p1.session_id = Some("s1".to_owned());

        let mut p2 = ProxyProfile::new(ProxyScheme::Socks5h, "GW.RESIDENTIAL.NET", 1080);
        p2.auth = ProxyAuthConfig::UserPass {
            username: "user-session-2".to_owned(),
            password: SecretString::new("p@ss:1"),
        };
        p2.session_id = Some("s2".to_owned());

        assert_ne!(p1.dedup_key(), p2.dedup_key());
        assert!(p1.to_transport_url().expose_secret().contains("p%40ss%3A1"));

        let ipv6 = ProxyProfile::new(ProxyScheme::Socks5, "2001:db8::1", 1080);
        assert_eq!(ipv6.canonical_host_port(), "[2001:db8::1]:1080");
        assert_eq!(ipv6.display_endpoint(), "socks5://[2001:db8::1]:1080");
    }
}
