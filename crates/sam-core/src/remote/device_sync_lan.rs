//! LAN pairing DTOs, RFC1918/loopback LAN IP guard, and local LAN IP detector.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-14): Exchange persistent `iroh` P2P `EndpointId` during LAN pairing handshakes.
//! - 1.0.0 (2026-12-14): Split LAN pairing handshake DTOs and private-network IP verification from `device_sync_models.rs`.

use crate::remote::device_sync_models::DeviceKind;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, SocketAddr, UdpSocket};
use uuid::Uuid;

/// Pairing offer exchanged on the same LAN to establish a persistent X25519 trust relationship.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DevicePairingOffer {
    /// Protocol version (`2`).
    pub version: u8,
    /// One-time pairing offer identifier.
    pub offer_id: Uuid,
    /// Host device UUID.
    pub host_device_id: Uuid,
    /// Host display name.
    pub host_name: String,
    /// Host device class.
    pub host_kind: DeviceKind,
    /// Host LAN endpoint (`http://192.168.x.x:7964`).
    pub lan_endpoint: String,
    /// Host persistent `iroh` P2P QUIC `EndpointId` for cross-network hole-punching + DERP sync.
    #[serde(default)]
    pub host_iroh_id: Option<String>,
    /// Optional E2E relay URL for cross-network sync after pairing.
    pub relay_url: Option<String>,
    /// Base64-encoded 32-byte X25519 public key.
    pub host_public_key_b64: String,
    /// One-time 6-digit PIN verified during handshake.
    pub one_time_pin: String,
    /// Offer expiry timestamp.
    pub expires_at_utc: DateTime<Utc>,
}

/// Handshake request sent by the joining device over the local LAN.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DevicePairAcceptRequest {
    /// Offer identifier from the pairing code.
    pub offer_id: Uuid,
    /// Joining device UUID.
    pub joiner_device_id: Uuid,
    /// Joining device display name.
    pub joiner_name: String,
    /// Joining device class.
    pub joiner_kind: DeviceKind,
    /// Joining device LAN endpoint for future direct LAN sync.
    pub joiner_lan_endpoint: String,
    /// Joining device persistent `iroh` P2P QUIC `EndpointId`.
    #[serde(default)]
    pub joiner_iroh_id: Option<String>,
    /// Base64-encoded 32-byte X25519 public key of the joining device.
    pub joiner_public_key_b64: String,
    /// One-time 6-digit PIN.
    pub one_time_pin: String,
}

/// Handshake confirmation returned by the host device upon LAN pairing acceptance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DevicePairAcceptResponse {
    /// Newly assigned pairing session UUID.
    pub session_id: Uuid,
    /// Host device UUID.
    pub host_device_id: Uuid,
    /// Host device display name.
    pub host_name: String,
    /// Host device class.
    pub host_kind: DeviceKind,
    /// Host persistent `iroh` P2P QUIC `EndpointId`.
    #[serde(default)]
    pub host_iroh_id: Option<String>,
    /// Agreed optional cross-network E2E relay URL.
    pub relay_url: Option<String>,
}

/// Detects the active LAN IPv4 address without sending network traffic (falls back to `127.0.0.1`).
pub fn detect_lan_ip() -> String {
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0")
        && sock.connect("192.0.2.1:80").is_ok()
        && let Ok(local) = sock.local_addr()
        && is_lan_ip(local.ip())
    {
        return local.ip().to_string();
    }
    "127.0.0.1".to_owned()
}

/// Returns `true` strictly for private LAN, loopback, link-local, or CGNAT/VPN IPs.
pub fn is_lan_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || (v4.octets()[0] == 100 && (64..=127).contains(&v4.octets()[1]))
        }
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || (v6.segments()[0] & 0xfe00) == 0xfc00
                || (v6.segments()[0] & 0xffc0) == 0xfe80
        }
    }
}

/// Validates that an endpoint URL (`http://192.168.1.5:7964`) targets a local LAN or loopback IP.
pub fn is_lan_endpoint(endpoint: &str) -> bool {
    let trimmed = endpoint.trim();
    if let Ok(sock) = trimmed.parse::<SocketAddr>() {
        return is_lan_ip(sock.ip());
    }
    let Ok(parsed) = url::Url::parse(trimmed) else { return false };
    let Some(host) = parsed.host_str() else { return false };
    if host.eq_ignore_ascii_case("localhost") || host.ends_with(".local") {
        return true;
    }
    host.trim_matches(|c| c == '[' || c == ']')
        .parse::<IpAddr>()
        .is_ok_and(is_lan_ip)
}
