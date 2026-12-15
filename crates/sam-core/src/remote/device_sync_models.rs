//! Multi-device E2E sync domain models and persistent configuration schema.
//!
//! @version 1.0.8
//! Changelog:
//! - 1.0.8 (2026-12-15): Compact DeviceKind and SyncMode helper methods to stay strictly under 300 lines.
//! - 1.0.7 (2026-12-15): Compact Default and VaultSyncSnapshot attribute lines to stay comfortably below the 300-line ceiling.
//! - 1.0.6 (2026-12-15): Add DeviceIdentity::default_with_detected_name and DeviceSyncConfig::default_with_device_name to keep OS hostname detection strictly inside platform adapters.
//! - 1.0.5 (2026-12-15): Add PeerConnectionStatus (Active / DisconnectedByPeer), RevokedPeerNotice tombstones, PeerUnpairedNoticePayload (HTTP/QUIC 410), and disconnected_at_utc for fast 2-way disconnect confirmation.
//! - 1.0.4 (2026-12-14): Add `SyncMode::mirror_for_remote`, `policy_updated_utc`, `last_sync_error`, and `unpair_requested` for symmetric two-sided direction & unpair propagation and live offline error reporting.
//! - 1.0.3 (2026-12-14): Add optional `iroh_node_id` to `PairedPeerRecord` and `PairedPeerView` for P2P QUIC hole-punching + DERP sync.
//! - 1.0.2 (2026-12-14): Split LAN pairing DTOs and IP guard into `device_sync_lan.rs` to keep model definitions concise.
//! - 1.0.1 (2026-12-14): Compact field documentation to stay well under the file size budget.
//! - 1.0.0 (2026-12-14): Initial DeviceKind, SyncMode, DeviceIdentity, PairedPeerRecord, and DeviceSyncConfig.

use crate::account::AccountRecord;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Connection lifecycle status of a paired peer device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PeerConnectionStatus {
    /// Pairing is active and authorized for synchronization.
    #[default]
    Active,
    /// Remote device explicitly unpaired this device; awaiting local user confirmation to remove.
    DisconnectedByPeer,
}

/// Secret-free revocation / disconnect notice persisted after unpairing a peer device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevokedPeerNotice {
    /// Original pairing session UUID (128-bit secret token matching LAN reconnect probes).
    pub session_id: Uuid,
    /// Remote peer device UUID.
    pub peer_device_id: Uuid,
    /// Human-readable name of the peer that was disconnected.
    pub peer_name: String,
    /// Optional peer P2P EndpointId for TLS-authenticated QUIC 410 rejection.
    #[serde(default)]
    pub peer_iroh_id: Option<String>,
    /// Name of the device that initiated the disconnect.
    pub disconnected_by_name: String,
    /// UTC timestamp when the disconnect occurred.
    pub disconnected_at_utc: DateTime<Utc>,
}

/// Structured HTTP 410 Gone payload returned over LAN when a revoked peer attempts to sync.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerUnpairedNoticePayload {
    /// Fixed machine-readable code (`"peer_unpaired"`).
    pub code: String,
    /// Revoked pairing session UUID.
    pub session_id: Uuid,
    /// Device name that initiated the disconnect.
    pub disconnected_by: String,
    /// UTC timestamp of the disconnect.
    pub disconnected_at_utc: DateTime<Utc>,
}

/// Classifies a participating SAM device (Phone-PC, Phone-Phone, and PC-PC).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceKind {
    /// Desktop OS running SAM (Windows, macOS, Linux).
    Desktop,
    /// Mobile device running SAM (Android, iOS).
    Mobile,
}

impl DeviceKind {
    /// Returns the compile-time device kind for this binary.
    pub const fn current_host() -> Self {
        if cfg!(any(target_os = "android", target_os = "ios")) { Self::Mobile } else { Self::Desktop }
    }
}

/// Per-peer synchronization direction policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncMode {
    /// Automatically merge vault changes bidirectionally between both devices.
    #[default] TwoWay,
    /// One-way push only: send local device changes to peer; ignore peer changes locally.
    OneWayLocalToPeer,
    /// One-way pull only: apply peer changes to local device; never push local changes.
    OneWayPeerToLocal,
    /// Keep pairing active without synchronizing until re-enabled.
    Paused,
}

impl SyncMode {
    /// Translates a local sync direction into the exact mirrored perspective for the remote peer.
    pub const fn mirror_for_remote(self) -> Self {
        match self {
            Self::TwoWay => Self::TwoWay,
            Self::OneWayLocalToPeer => Self::OneWayPeerToLocal,
            Self::OneWayPeerToLocal => Self::OneWayLocalToPeer,
            Self::Paused => Self::Paused,
        }
    }
}

/// Persistent local device identity advertised during LAN pairing and shown in sync direction labels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceIdentity {
    /// Persistent UUID of this SAM installation.
    pub device_id: Uuid,
    /// Human-readable device name shown in direction selectors.
    pub device_name: String,
    /// Desktop or Mobile device class.
    pub device_kind: DeviceKind,
}

impl DeviceIdentity {
    /// Creates a new identity initialized with a platform-adapter-detected host name.
    pub fn default_with_detected_name(detected: Option<String>) -> Self {
        let name = detected
            .map(|s| s.trim().chars().take(48).collect::<String>())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| match DeviceKind::current_host() {
                DeviceKind::Desktop => "SAM-Desktop".to_owned(),
                DeviceKind::Mobile => "SAM-Mobile".to_owned(),
            });
        Self {
            device_id: Uuid::new_v4(),
            device_name: name,
            device_kind: DeviceKind::current_host(),
        }
    }

    /// Creates a new identity initialized with a platform-neutral default host name.
    pub fn default_for_host() -> Self {
        Self::default_with_detected_name(None)
    }
}

/// Persistent record for one paired peer device (multiple concurrent peers supported).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairedPeerRecord {
    /// Unique pairing session identifier bound into ChaCha20-Poly1305 AAD.
    pub session_id: Uuid,
    /// Remote peer persistent device UUID.
    pub peer_device_id: Uuid,
    /// Remote peer display name shown in 1-way and 2-way sync selectors.
    pub peer_name: String,
    /// Remote peer class (`Desktop` or `Mobile`).
    pub peer_kind: DeviceKind,
    /// Last known direct LAN endpoint (`http://192.168.x.x:7964`).
    pub lan_endpoint: String,
    /// Persistent `iroh` P2P QUIC `EndpointId` exchanged during LAN pairing for cross-network sync.
    #[serde(default)] pub iroh_node_id: Option<String>,
    /// Optional E2E-encrypted cross-network relay URL used when LAN is unreachable.
    #[serde(default)] pub relay_url: Option<String>,
    /// Anonymous BLAKE3 channel identifier derived from the shared key for blind relay routing.
    pub relay_channel_id: String,
    /// Base64-encoded 32-byte X25519-derived ChaCha20-Poly1305 shared secret key.
    pub shared_key_b64: String,
    /// Configured sync mode for this specific peer.
    #[serde(default)] pub sync_mode: SyncMode,
    /// Last-write-wins UTC timestamp whenever either device updates `sync_mode`.
    #[serde(default)] pub policy_updated_utc: Option<DateTime<Utc>>,
    /// Timestamp when LAN pairing succeeded.
    pub paired_at_utc: DateTime<Utc>,
    /// Timestamp of the last successful sync round.
    #[serde(default)] pub last_sync_utc: Option<DateTime<Utc>>,
    /// Transport used during the last successful sync (`"lan"`, `"p2p"`, or `"relay"`).
    #[serde(default)] pub last_sync_transport: Option<String>,
    /// Most recent sync error (e.g. peer offline); cleared automatically once sync succeeds.
    #[serde(default)] pub last_sync_error: Option<String>,
    /// Current pairing lifecycle status (`active` or `disconnected_by_peer`).
    #[serde(default)] pub peer_status: PeerConnectionStatus,
    /// Device name that initiated a remote disconnect, when `peer_status == DisconnectedByPeer`.
    #[serde(default)] pub disconnected_by_name: Option<String>,
    /// UTC timestamp of a remote disconnect, when `peer_status == DisconnectedByPeer`.
    #[serde(default)] pub disconnected_at_utc: Option<DateTime<Utc>>,
    /// Last accepted incoming anti-replay sequence number.
    #[serde(default)] pub last_rx_sequence: u64,
    /// Next outgoing anti-replay sequence number.
    #[serde(default = "default_tx_seq")] pub next_tx_sequence: u64,
}

fn default_tx_seq() -> u64 { 1 }

/// Secret-free projection of a [`PairedPeerRecord`] returned to the frontend UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairedPeerView {
    /// Pairing session UUID.
    pub session_id: Uuid,
    /// Remote device UUID.
    pub peer_device_id: Uuid,
    /// Remote device display name.
    pub peer_name: String,
    /// Remote device kind (`desktop` or `mobile`).
    pub peer_kind: DeviceKind,
    /// Direct LAN endpoint.
    pub lan_endpoint: String,
    /// Persistent `iroh` P2P QUIC `EndpointId` (present when P2P hole-punching + DERP is ready).
    pub iroh_node_id: Option<String>,
    /// Optional cross-network E2E relay URL.
    pub relay_url: Option<String>,
    /// Configured sync direction mode for this peer.
    pub sync_mode: SyncMode,
    /// Timestamp of the most recent sync direction change.
    pub policy_updated_utc: Option<DateTime<Utc>>,
    /// Pairing timestamp.
    pub paired_at_utc: DateTime<Utc>,
    /// Last successful sync timestamp.
    pub last_sync_utc: Option<DateTime<Utc>>,
    /// Last sync transport (`lan`, `p2p`, or `relay`).
    pub last_sync_transport: Option<String>,
    /// Most recent offline or transport sync error, if any.
    pub last_sync_error: Option<String>,
    /// Current pairing lifecycle status (`active` or `disconnected_by_peer`).
    #[serde(default)] pub peer_status: PeerConnectionStatus,
    /// Device name that initiated remote disconnect, if any.
    #[serde(default)] pub disconnected_by_name: Option<String>,
    /// UTC timestamp of remote disconnect, if any.
    #[serde(default)] pub disconnected_at_utc: Option<DateTime<Utc>>,
}

impl From<&PairedPeerRecord> for PairedPeerView {
    fn from(p: &PairedPeerRecord) -> Self {
        Self {
            session_id: p.session_id, peer_device_id: p.peer_device_id, peer_name: p.peer_name.clone(),
            peer_kind: p.peer_kind, lan_endpoint: p.lan_endpoint.clone(), iroh_node_id: p.iroh_node_id.clone(),
            relay_url: p.relay_url.clone(), sync_mode: p.sync_mode, policy_updated_utc: p.policy_updated_utc,
            paired_at_utc: p.paired_at_utc, last_sync_utc: p.last_sync_utc,
            last_sync_transport: p.last_sync_transport.clone(), last_sync_error: p.last_sync_error.clone(),
            peer_status: p.peer_status, disconnected_by_name: p.disconnected_by_name.clone(),
            disconnected_at_utc: p.disconnected_at_utc,
        }
    }
}

/// Persistent multi-device sync configuration stored in `SAMData/device_sync.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceSyncConfig {
    /// Local device identity.
    pub identity: DeviceIdentity,
    /// Global switch enabling automatic background synchronization across paired peers.
    #[serde(default = "default_true")] pub auto_sync_enabled: bool,
    /// Auto-sync polling interval in seconds (`10..=3600`).
    #[serde(default = "default_interval")] pub sync_interval_secs: u64,
    /// Optional default E2E relay URL shared during new pairings for cross-network sync.
    #[serde(default)] pub default_relay_url: Option<String>,
    /// Local LAN sync HTTP port (`7964` by default).
    #[serde(default = "default_port")] pub listen_port: u16,
    /// All paired peer devices (supports multiple concurrent devices).
    #[serde(default)] pub peers: Vec<PairedPeerRecord>,
    /// Account UUIDs explicitly deleted locally (tombstones prevent resurrection during 2-way sync).
    #[serde(default)] pub deleted_tombstones: Vec<(Uuid, DateTime<Utc>)>,
    /// Secret-free revocation tombstones so offline peers receive an authenticated 410 disconnect notice on reconnect.
    #[serde(default)] pub revoked_sessions: Vec<RevokedPeerNotice>,
    /// Recent user-facing disconnect notices shown on the initiating device until dismissed.
    #[serde(default)] pub recent_disconnects: Vec<RevokedPeerNotice>,
}

fn default_true() -> bool { true }
fn default_interval() -> u64 { 30 }
fn default_port() -> u16 { 7964 }

impl DeviceSyncConfig {
    /// Creates default sync config initialized with an adapter-detected host device name.
    pub fn default_with_device_name(detected_name: Option<String>) -> Self {
        Self {
            identity: DeviceIdentity::default_with_detected_name(detected_name),
            auto_sync_enabled: true, sync_interval_secs: 30, default_relay_url: None, listen_port: 7964,
            peers: Vec::new(), deleted_tombstones: Vec::new(), revoked_sessions: Vec::new(), recent_disconnects: Vec::new(),
        }
    }
}

impl Default for DeviceSyncConfig {
    fn default() -> Self { Self::default_with_device_name(None) }
}

/// Encrypted-in-transit vault state snapshot exchanged between two paired SAM devices.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultSyncSnapshot {
    /// Sender device UUID.
    pub sender_device_id: Uuid,
    /// Sender human-readable device name.
    pub sender_name: String,
    /// Sender sync mode toward this receiver.
    pub sender_mode: SyncMode,
    /// Last-write-wins timestamp of the sender's sync direction policy.
    #[serde(default)] pub policy_updated_utc: Option<DateTime<Utc>>,
    /// When true, notifies the remote peer that this device has unpaired it so both sides stay consistent.
    #[serde(default)] pub unpair_requested: bool,
    /// Optional exact UTC timestamp when an unpair was initiated.
    #[serde(default)] pub disconnected_at_utc: Option<DateTime<Utc>>,
    /// Snapshot creation timestamp.
    pub generated_at_utc: DateTime<Utc>,
    /// Account records (empty when sender is in pull-only mode).
    pub accounts: Vec<AccountRecord>,
    /// Deleted account tombstones `(account_id, deleted_at_utc)`.
    #[serde(default)] pub tombstones: Vec<(Uuid, DateTime<Utc>)>,
}
