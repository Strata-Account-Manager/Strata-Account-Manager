//! Multi-device LAN pairing manager and persistent peer registry (`SAMData/device_sync.json`).
//!
//! @version 1.0.13
//! Changelog:
//! - 1.0.13 (2026-12-15): Compact constructor and helper formatting to stay comfortably below the 300-line ceiling.
//! - 1.0.12 (2026-12-15): Add load_or_create_with_device_name for OS-adapter default naming and allow explicitly clearing device_name for a generic greeting.
//! - 1.0.11 (2026-12-15): Initialize PeerConnectionStatus::Active on new pairings and clear stale revocation tombstones when re-pairing the same device.
//! - 1.0.10 (2026-12-14): Stamp `policy_updated_utc` on mode changes and add `record_peer_sync_error` for live offline sync error tracking.
//! - 1.0.9 (2026-12-14): Compact `accept_p2p_lan_pairing` and `persist_config` to stay cleanly under 290 lines.
//! - 1.0.8 (2026-12-14): Add `accept_p2p_lan_pairing` enforcing same-LAN subnet + TLS EndpointId match.

use crate::error::{SamError, SamResult};
use crate::remote::companion_protocol::derive_companion_session_key;
use crate::remote::device_sync_lan::{
    DevicePairAcceptRequest, DevicePairAcceptResponse, DevicePairingOffer, detect_lan_ip,
    extract_lan_ip, is_lan_endpoint, is_lan_ip, is_same_lan_subnet,
};
use crate::remote::device_sync_models::{
    DeviceKind, DeviceSyncConfig, PairedPeerRecord, PairedPeerView, PeerConnectionStatus, SyncMode,
};
use crate::security::SecretString;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use chrono::{DateTime, Duration, Utc};
use rand::Rng;
use rand::rngs::OsRng;
use std::collections::HashMap;
use std::io::Write;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::RwLock;
use uuid::Uuid;
use x25519_dalek::{PublicKey, StaticSecret};

struct PendingDeviceOffer {
    host_secret: StaticSecret,
    one_time_pin: SecretString,
    relay_url: Option<String>,
    expires_at_utc: DateTime<Utc>,
}

/// Manages persistent multi-device pairings, sync mode configuration, and LAN pairing handshakes.
pub struct DeviceSyncEngine {
    config_path: PathBuf,
    config: RwLock<DeviceSyncConfig>,
    pending_offers: RwLock<HashMap<Uuid, PendingDeviceOffer>>,
    local_iroh_id: RwLock<Option<String>>,
}

impl DeviceSyncEngine {
    /// Loads `SAMData/device_sync.json` or initializes a fresh host device identity.
    pub fn load_or_create(data_dir: PathBuf) -> Self { Self::load_or_create_with_device_name(data_dir, None) }

    /// Loads `SAMData/device_sync.json` or initializes with `detected_device_name` when none is saved yet.
    pub fn load_or_create_with_device_name(data_dir: PathBuf, detected_device_name: Option<String>) -> Self {
        let config_path = data_dir.join("device_sync.json");
        let cfg = std::fs::read_to_string(&config_path).ok()
            .and_then(|raw| serde_json::from_str::<DeviceSyncConfig>(&raw).ok())
            .unwrap_or_else(|| DeviceSyncConfig::default_with_device_name(detected_device_name));
        Self { config_path, config: RwLock::new(cfg), pending_offers: RwLock::new(HashMap::new()), local_iroh_id: RwLock::new(None) }
    }

    /// Registers this device's active `iroh` P2P `EndpointId` once the QUIC node starts.
    pub fn set_local_iroh_id(&self, id: String) {
        if let Ok(mut guard) = self.local_iroh_id.write() { *guard = Some(id); }
    }
    /// Returns this device's active `iroh` P2P `EndpointId` if online.
    pub fn local_iroh_id(&self) -> Option<String> { self.local_iroh_id.read().ok().and_then(|g| g.clone()) }
    /// Strict P2P allowlist check: returns `true` only if `remote_iroh_id` belongs to a paired peer.
    pub fn is_paired_iroh_peer(&self, remote_iroh_id: &str) -> bool {
        self.config.read().map(|g| g.peers.iter().any(|p| p.iroh_node_id.as_deref() == Some(remote_iroh_id))).unwrap_or(false)
    }
    /// Verifies that `session_id` belongs strictly to the authenticated TLS `remote_iroh_id`.
    pub fn verify_session_matches_iroh_id(&self, session_id: Uuid, remote_iroh_id: &str) -> bool {
        self.config.read().map(|g| g.peers.iter().any(|p| p.session_id == session_id && p.iroh_node_id.as_deref() == Some(remote_iroh_id))).unwrap_or(false)
    }
    /// Returns a cloned snapshot of the current sync configuration.
    pub fn snapshot_config(&self) -> DeviceSyncConfig { self.config.read().map(|g| g.clone()).unwrap_or_default() }
    /// Returns secret-free projections of all currently paired peer devices.
    pub fn list_peers(&self) -> Vec<PairedPeerView> {
        self.config.read().map(|g| g.peers.iter().map(PairedPeerView::from).collect()).unwrap_or_default()
    }

    /// Mutates config under write lock and persists atomically to `SAMData/device_sync.json`.
    pub(crate) fn mutate_and_persist<F, R>(&self, mutator: F) -> SamResult<R>
    where F: FnOnce(&mut DeviceSyncConfig) -> SamResult<R> {
        let (result, snapshot) = {
            let mut cfg = self.config.write().map_err(|_| SamError::internal("DeviceSyncConfig lock poisoned"))?;
            let res = mutator(&mut cfg)?;
            (res, cfg.clone())
        };
        self.persist_config(&snapshot)?;
        Ok(result)
    }

    /// Updates local device name, global auto-sync switch, sync interval, or optional custom relay URL.
    pub fn update_settings(
        &self, device_name: Option<String>, auto_sync_enabled: Option<bool>,
        sync_interval_secs: Option<u64>, default_relay_url: Option<String>,
    ) -> SamResult<DeviceSyncConfig> {
        self.mutate_and_persist(|cfg| {
            if let Some(name) = device_name {
                cfg.identity.device_name = name.trim().chars().take(48).collect();
            }
            if let Some(en) = auto_sync_enabled { cfg.auto_sync_enabled = en; }
            if let Some(sec) = sync_interval_secs { cfg.sync_interval_secs = sec.clamp(10, 3600); }
            if let Some(url) = default_relay_url {
                let cleaned = url.trim().trim_end_matches('/').to_owned();
                cfg.default_relay_url = if cleaned.is_empty() { None } else { Some(cleaned) };
            }
            Ok(cfg.clone())
        })
    }

    /// Creates a one-time LAN pairing offer (6-digit PIN + ephemeral X25519 key + LAN endpoint + P2P EndpointId).
    pub fn create_pairing_offer(&self, ttl_seconds: i64, port_override: Option<u16>) -> SamResult<DevicePairingOffer> {
        let cfg = self.snapshot_config();
        let offer_id = Uuid::new_v4();
        let host_secret = StaticSecret::random_from_rng(OsRng);
        let host_public = PublicKey::from(&host_secret);
        let pin_str = format!("{:06}", OsRng.gen_range(100_000u32..1_000_000u32));
        let expires_at_utc = Utc::now() + Duration::seconds(ttl_seconds.clamp(30, 600));
        let lan_endpoint = format!("http://{}:{}", detect_lan_ip(), port_override.unwrap_or(cfg.listen_port));

        self.pending_offers
            .write()
            .map_err(|_| SamError::internal("Pending offers lock poisoned"))?
            .insert(offer_id, PendingDeviceOffer {
                host_secret, one_time_pin: SecretString::new(pin_str.clone()),
                relay_url: cfg.default_relay_url.clone(), expires_at_utc,
            });
        Ok(DevicePairingOffer {
            version: 2, offer_id, host_device_id: cfg.identity.device_id,
            host_name: cfg.identity.device_name, host_kind: cfg.identity.device_kind,
            lan_endpoint, host_iroh_id: self.local_iroh_id(), relay_url: cfg.default_relay_url,
            host_public_key_b64: STANDARD.encode(host_public.as_bytes()),
            one_time_pin: pin_str, expires_at_utc,
        })
    }

    /// Host side: validates same-LAN origin, verifies PIN, derives shared key, and persists peer.
    pub fn accept_lan_pairing(&self, remote_ip: IpAddr, req: &DevicePairAcceptRequest) -> SamResult<DevicePairAcceptResponse> {
        if !is_lan_ip(remote_ip) {
            return Err(SamError::remote_unauthorized("Initial device pairing is strictly restricted to devices on the same local network (LAN)"));
        }
        let offer = self.pending_offers.write().map_err(|_| SamError::internal("Pending offers lock poisoned"))?
            .remove(&req.offer_id)
            .ok_or_else(|| SamError::remote_unauthorized("Pairing offer is unknown, expired, or already used"))?;
        if Utc::now() > offer.expires_at_utc {
            return Err(SamError::remote_unauthorized("Pairing offer has expired"));
        }
        if !offer.one_time_pin.constant_time_eq_str(req.one_time_pin.trim()) {
            return Err(SamError::remote_unauthorized("Invalid 6-digit pairing PIN"));
        }
        let session_id = Uuid::new_v4();
        let key = derive_companion_session_key(&offer.host_secret, &req.joiner_public_key_b64, session_id)?;
        let peer = build_peer_record(
            session_id, req.joiner_device_id, req.joiner_name.trim().to_owned(), req.joiner_kind,
            req.joiner_lan_endpoint.clone(), req.joiner_iroh_id.clone(), offer.relay_url.clone(), key.as_ref(),
        );
        let host_iroh_id = self.local_iroh_id();
        self.mutate_and_persist(|cfg| {
            cfg.peers.retain(|p| p.peer_device_id != peer.peer_device_id);
            cfg.revoked_sessions.retain(|r| r.peer_device_id != peer.peer_device_id);
            cfg.peers.push(peer);
            Ok(DevicePairAcceptResponse {
                session_id, host_device_id: cfg.identity.device_id, host_name: cfg.identity.device_name.clone(),
                host_kind: cfg.identity.device_kind, host_iroh_id, relay_url: offer.relay_url,
            })
        })
    }

    /// Host side (P2P QUIC pairing fallback): enforces same-LAN subnet proximity + TLS `EndpointId` match.
    pub fn accept_p2p_lan_pairing(&self, authenticated_remote_iroh_id: &str, req: &DevicePairAcceptRequest) -> SamResult<DevicePairAcceptResponse> {
        let joiner_ip = extract_lan_ip(&req.joiner_lan_endpoint)
            .ok_or_else(|| SamError::remote_unauthorized("Initial pairing rejected: joining device reported non-LAN address"))?;
        let host_ip: IpAddr = detect_lan_ip().parse().unwrap_or(IpAddr::V4(std::net::Ipv4Addr::LOCALHOST));
        if !is_same_lan_subnet(host_ip, joiner_ip) {
            return Err(SamError::remote_unauthorized("Initial pairing requires both devices to be on the same Wi-Fi/LAN subnet"));
        }
        if req.joiner_iroh_id.as_deref() != Some(authenticated_remote_iroh_id) {
            return Err(SamError::remote_unauthorized("P2P TLS EndpointId mismatch during pairing"));
        }
        self.accept_lan_pairing(joiner_ip, req)
    }

    /// Joiner side: builds a LAN-verified pairing handshake request and ephemeral secret.
    pub fn prepare_join_request(
        &self, offer: &DevicePairingOffer, pin_input: &str, local_port_override: Option<u16>,
    ) -> SamResult<(StaticSecret, DevicePairAcceptRequest)> {
        if !is_lan_endpoint(&offer.lan_endpoint) {
            return Err(SamError::remote_unauthorized("Pairing rejected: offer endpoint is not on the local LAN"));
        }
        let cfg = self.snapshot_config();
        let joiner_secret = StaticSecret::random_from_rng(OsRng);
        let joiner_pub = PublicKey::from(&joiner_secret);
        Ok((joiner_secret, DevicePairAcceptRequest {
            offer_id: offer.offer_id, joiner_device_id: cfg.identity.device_id,
            joiner_name: cfg.identity.device_name, joiner_kind: cfg.identity.device_kind,
            joiner_lan_endpoint: format!("http://{}:{}", detect_lan_ip(), local_port_override.unwrap_or(cfg.listen_port)),
            joiner_iroh_id: self.local_iroh_id(),
            joiner_public_key_b64: STANDARD.encode(joiner_pub.as_bytes()),
            one_time_pin: pin_input.trim().to_owned(),
        }))
    }

    /// Joiner side: finalizes pairing after receiving [`DevicePairAcceptResponse`] from host.
    pub fn finalize_join_pairing(
        &self, offer: &DevicePairingOffer, joiner_secret: &StaticSecret, resp: &DevicePairAcceptResponse,
    ) -> SamResult<PairedPeerView> {
        let key = derive_companion_session_key(joiner_secret, &offer.host_public_key_b64, resp.session_id)?;
        let relay = resp.relay_url.clone().or_else(|| offer.relay_url.clone()).or_else(|| self.snapshot_config().default_relay_url);
        let peer_iroh = resp.host_iroh_id.clone().or_else(|| offer.host_iroh_id.clone());
        let peer = build_peer_record(
            resp.session_id, resp.host_device_id, resp.host_name.clone(), resp.host_kind,
            offer.lan_endpoint.clone(), peer_iroh, relay, key.as_ref(),
        );
        let view = PairedPeerView::from(&peer);
        self.mutate_and_persist(|cfg| {
            cfg.peers.retain(|p| p.peer_device_id != peer.peer_device_id);
            cfg.revoked_sessions.retain(|r| r.peer_device_id != peer.peer_device_id);
            cfg.peers.push(peer);
            Ok(view)
        })
    }

    /// Updates sync direction (`TwoWay`, `OneWayLocalToPeer`, `OneWayPeerToLocal`, `Paused`) with LWW timestamp.
    pub fn set_peer_sync_mode(&self, session_id: Uuid, mode: SyncMode) -> SamResult<PairedPeerView> {
        self.mutate_and_persist(|cfg| {
            let peer = cfg.peers.iter_mut().find(|p| p.session_id == session_id)
                .ok_or_else(|| SamError::invalid_input("Paired device not found"))?;
            peer.sync_mode = mode;
            peer.policy_updated_utc = Some(Utc::now());
            Ok(PairedPeerView::from(&*peer))
        })
    }

    /// Persists or clears the most recent offline/transport sync error for one peer.
    pub fn record_peer_sync_error(&self, session_id: Uuid, error: Option<String>) {
        let _ = self.mutate_and_persist(|cfg| {
            if let Some(p) = cfg.peers.iter_mut().find(|x| x.session_id == session_id) { p.last_sync_error = error; }
            Ok(())
        });
    }
    /// Unpairs and revokes a single device immediately, returning its `iroh_node_id` if present.
    pub fn unpair_peer(&self, session_id: Uuid) -> SamResult<(bool, Option<String>)> {
        self.mutate_and_persist(|cfg| {
            let iroh_id = cfg.peers.iter().find(|p| p.session_id == session_id).and_then(|p| p.iroh_node_id.clone());
            let before = cfg.peers.len();
            cfg.peers.retain(|p| p.session_id != session_id);
            Ok((cfg.peers.len() < before, iroh_id))
        })
    }
    /// Unpairs and revokes all paired devices immediately.
    pub fn unpair_all(&self) -> SamResult<usize> {
        self.mutate_and_persist(|cfg| { let count = cfg.peers.len(); cfg.peers.clear(); Ok(count) })
    }
    /// Records deleted account tombstones so 2-way sync propagates deletions cleanly.
    pub fn record_tombstones(&self, account_ids: &[Uuid]) -> SamResult<()> {
        if account_ids.is_empty() { return Ok(()); }
        let now = Utc::now();
        self.mutate_and_persist(|cfg| {
            for &id in account_ids {
                cfg.deleted_tombstones.retain(|(existing, _)| *existing != id);
                cfg.deleted_tombstones.push((id, now));
            }
            Ok(())
        })
    }
    fn persist_config(&self, cfg: &DeviceSyncConfig) -> SamResult<()> {
        if let Some(parent) = self.config_path.parent() { std::fs::create_dir_all(parent)?; }
        let encoded = serde_json::to_string_pretty(cfg)
            .map_err(|err| SamError::storage_io(format!("Failed serializing device_sync.json: {err}")))?;
        let tmp = self.config_path.with_extension("json.tmp");
        { let mut f = std::fs::File::create(&tmp)?; f.write_all(encoded.as_bytes())?; f.sync_all()?; }
        if self.config_path.exists() { std::fs::remove_file(&self.config_path)?; }
        std::fs::rename(&tmp, &self.config_path)?;
        Ok(())
    }
}

#[allow(clippy::too_many_arguments)]
fn build_peer_record(
    session_id: Uuid, peer_device_id: Uuid, peer_name: String, peer_kind: DeviceKind,
    lan_endpoint: String, iroh_node_id: Option<String>, relay_url: Option<String>, shared_key: &[u8],
) -> PairedPeerRecord {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"SAM-BLIND-RELAY-CHANNEL-V1");
    hasher.update(session_id.as_bytes());
    hasher.update(shared_key);
    PairedPeerRecord {
        session_id, peer_device_id, peer_name, peer_kind, lan_endpoint, iroh_node_id, relay_url,
        relay_channel_id: hasher.finalize().to_hex()[..32].to_owned(),
        shared_key_b64: STANDARD.encode(shared_key),
        sync_mode: SyncMode::TwoWay, policy_updated_utc: None, paired_at_utc: Utc::now(),
        last_sync_utc: None, last_sync_transport: None, last_sync_error: None,
        peer_status: PeerConnectionStatus::Active, disconnected_by_name: None, disconnected_at_utc: None,
        last_rx_sequence: 0, next_tx_sequence: 1,
    }
}
