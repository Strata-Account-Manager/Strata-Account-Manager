//! Fast two-way peer revocation, disconnect tombstones, and QUIC/HTTP 410 notice codecs.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-15): Initial revocation & disconnect confirmation module supporting <50ms local unpair, zero-leak tombstones, authenticated 410 reconnect notices, and Debug Lab mock peer helpers.

use crate::error::{SamError, SamResult};
use crate::remote::companion_protocol::{EncryptedCompanionFrame, encrypt_companion_frame};
use crate::remote::device_sync_engine::DeviceSyncEngine;
use crate::remote::device_sync_models::{
    DeviceKind, PairedPeerRecord, PairedPeerView, PeerConnectionStatus, RevokedPeerNotice,
    SyncMode, VaultSyncSnapshot,
};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use chrono::{DateTime, Utc};
use uuid::Uuid;

const MAX_REVOKED_HISTORY: usize = 32;
const MAX_RECENT_DISCONNECTS: usize = 20;

/// Self-contained delivery package built BEFORE erasing a peer's shared key so unpair returns instantly
/// while an optional bounded background task attempts to deliver the final encrypted notice.
#[derive(Debug, Clone)]
pub struct UnpairPreparation {
    /// Revoked peer notice persisted locally (secret-free).
    pub notice: RevokedPeerNotice,
    /// Pre-encrypted ChaCha20-Poly1305 unpair control frame (if shared key was valid).
    pub frame: Option<EncryptedCompanionFrame>,
    /// Peer LAN endpoint for fast 600ms LAN delivery.
    pub lan_endpoint: String,
    /// Peer P2P EndpointId for bounded P2P delivery and immediate QUIC teardown.
    pub iroh_node_id: Option<String>,
    /// Optional blind E2E relay URL.
    pub relay_url: Option<String>,
    /// Anonymous BLAKE3 relay channel ID.
    pub relay_channel_id: String,
    /// Local device UUID for relay mailbox addressing.
    pub local_device_id: Uuid,
}

impl DeviceSyncEngine {
    /// Atomically removes a single peer (erasing `shared_key_b64` immediately), records a secret-free
    /// revocation tombstone + recent disconnect notice, and returns a pre-encrypted delivery package.
    pub fn unpair_peer_fast(&self, session_id: Uuid) -> SamResult<Option<UnpairPreparation>> {
        self.mutate_and_persist(|cfg| {
            let Some(pos) = cfg.peers.iter().position(|p| p.session_id == session_id) else {
                return Ok(None);
            };
            let peer = cfg.peers.remove(pos);
            let now = Utc::now();
            let prep = prepare_unpair_package(&cfg.identity.device_name, cfg.identity.device_id, &peer, now);
            push_revocation_capped(&mut cfg.revoked_sessions, prep.notice.clone(), MAX_REVOKED_HISTORY);
            push_revocation_capped(&mut cfg.recent_disconnects, prep.notice.clone(), MAX_RECENT_DISCONNECTS);
            Ok(Some(prep))
        })
    }

    /// Atomically unpairs every peer in one write, recording tombstones & recent disconnect notices.
    pub fn unpair_all_fast(&self) -> SamResult<Vec<UnpairPreparation>> {
        self.mutate_and_persist(|cfg| {
            let now = Utc::now();
            let removed: Vec<PairedPeerRecord> = cfg.peers.drain(..).collect();
            let mut preps = Vec::with_capacity(removed.len());
            for peer in &removed {
                let prep = prepare_unpair_package(&cfg.identity.device_name, cfg.identity.device_id, peer, now);
                push_revocation_capped(&mut cfg.revoked_sessions, prep.notice.clone(), MAX_REVOKED_HISTORY);
                push_revocation_capped(&mut cfg.recent_disconnects, prep.notice.clone(), MAX_RECENT_DISCONNECTS);
                preps.push(prep);
            }
            Ok(preps)
        })
    }

    /// Looks up a secret-free revocation notice by 128-bit `session_id` (used for LAN HTTP 410).
    pub fn find_revoked_by_session(&self, session_id: Uuid) -> Option<RevokedPeerNotice> {
        self.snapshot_config()
            .revoked_sessions
            .into_iter()
            .find(|r| r.session_id == session_id)
    }

    /// Looks up the most recent revocation notice for a TLS-authenticated P2P `remote_iroh_id`.
    pub fn find_revoked_by_iroh_id(&self, remote_iroh_id: &str) -> Option<RevokedPeerNotice> {
        self.snapshot_config()
            .revoked_sessions
            .into_iter()
            .rev()
            .find(|r| r.peer_iroh_id.as_deref() == Some(remote_iroh_id))
    }

    /// Transitions a paired peer into `DisconnectedByPeer` after receiving an authenticated remote
    /// disconnect signal (live encrypted frame, HTTP 410, or QUIC 410). Stops background retries
    /// until the local user explicitly confirms disconnect & removal.
    pub fn mark_peer_disconnected_by_remote(
        &self,
        session_id: Uuid,
        by_name: String,
        at_utc: DateTime<Utc>,
    ) -> SamResult<Option<PairedPeerView>> {
        self.mutate_and_persist(|cfg| {
            let Some(peer) = cfg.peers.iter_mut().find(|p| p.session_id == session_id) else {
                return Ok(None);
            };
            peer.peer_status = PeerConnectionStatus::DisconnectedByPeer;
            peer.sync_mode = SyncMode::Paused;
            peer.disconnected_by_name = Some(by_name.clone());
            peer.disconnected_at_utc = Some(at_utc);
            peer.last_sync_error = Some(format!(
                "Disconnected by '{}' at {} — confirm to remove this pairing",
                by_name,
                at_utc.format("%Y-%m-%d %H:%M:%S UTC")
            ));
            Ok(Some(PairedPeerView::from(&*peer)))
        })
    }

    /// Removes a peer after the local user confirms a `DisconnectedByPeer` notice (records local history).
    pub fn confirm_peer_disconnect(&self, session_id: Uuid) -> SamResult<(bool, Option<String>)> {
        self.mutate_and_persist(|cfg| {
            let Some(pos) = cfg.peers.iter().position(|p| p.session_id == session_id) else {
                return Ok((false, None));
            };
            let peer = cfg.peers.remove(pos);
            let notice = RevokedPeerNotice {
                session_id: peer.session_id,
                peer_device_id: peer.peer_device_id,
                peer_name: peer.peer_name.clone(),
                peer_iroh_id: peer.iroh_node_id.clone(),
                disconnected_by_name: peer
                    .disconnected_by_name
                    .unwrap_or_else(|| cfg.identity.device_name.clone()),
                disconnected_at_utc: peer.disconnected_at_utc.unwrap_or_else(Utc::now),
            };
            push_revocation_capped(&mut cfg.recent_disconnects, notice, MAX_RECENT_DISCONNECTS);
            Ok((true, peer.iroh_node_id))
        })
    }

    /// Dismisses a single entry from `recent_disconnects` (or all entries if `session_id` is `None`).
    pub fn dismiss_disconnect_notice(&self, session_id: Option<Uuid>) -> SamResult<usize> {
        self.mutate_and_persist(|cfg| {
            let before = cfg.recent_disconnects.len();
            match session_id {
                Some(sid) => cfg.recent_disconnects.retain(|r| r.session_id != sid),
                None => cfg.recent_disconnects.clear(),
            }
            Ok(before.saturating_sub(cfg.recent_disconnects.len()))
        })
    }

    /// Injects a synthetic debug peer (marked via `http://127.0.0.1:0` endpoint) for Debug Lab testing.
    pub fn inject_debug_mock_peer(
        &self,
        peer_name: String,
        peer_kind: DeviceKind,
        disconnected_by_remote: bool,
    ) -> SamResult<PairedPeerView> {
        let session_id = Uuid::new_v4();
        let now = Utc::now();
        let peer = PairedPeerRecord {
            session_id,
            peer_device_id: Uuid::new_v4(),
            peer_name: peer_name.clone(),
            peer_kind,
            lan_endpoint: "http://127.0.0.1:0".to_owned(),
            iroh_node_id: None,
            relay_url: None,
            relay_channel_id: format!("debug_{}", session_id.simple()),
            shared_key_b64: STANDARD.encode([0x42u8; 32]),
            sync_mode: if disconnected_by_remote { SyncMode::Paused } else { SyncMode::TwoWay },
            policy_updated_utc: Some(now),
            paired_at_utc: now,
            last_sync_utc: Some(now),
            last_sync_transport: Some("lan".to_owned()),
            last_sync_error: if disconnected_by_remote {
                Some(format!(
                    "Disconnected by '{}' at {} — confirm to remove this pairing",
                    peer_name,
                    now.format("%Y-%m-%d %H:%M:%S UTC")
                ))
            } else {
                None
            },
            peer_status: if disconnected_by_remote {
                PeerConnectionStatus::DisconnectedByPeer
            } else {
                PeerConnectionStatus::Active
            },
            disconnected_by_name: if disconnected_by_remote { Some(peer_name) } else { None },
            disconnected_at_utc: if disconnected_by_remote { Some(now) } else { None },
            last_rx_sequence: 0,
            next_tx_sequence: 1,
        };
        let view = PairedPeerView::from(&peer);
        self.mutate_and_persist(|cfg| {
            cfg.peers.push(peer);
            Ok(view)
        })
    }

    /// Removes all synthetic Debug Lab mock peers (`lan_endpoint == "http://127.0.0.1:0"`).
    pub fn clear_debug_mock_peers(&self) -> SamResult<usize> {
        self.mutate_and_persist(|cfg| {
            let before = cfg.peers.len();
            cfg.peers.retain(|p| p.lan_endpoint != "http://127.0.0.1:0");
            cfg.revoked_sessions.retain(|r| !r.peer_name.starts_with("[DEBUG]"));
            cfg.recent_disconnects.retain(|r| !r.peer_name.starts_with("[DEBUG]"));
            Ok(before.saturating_sub(cfg.peers.len()))
        })
    }
}

/// Encodes an authenticated QUIC 410 close reason (`"UNPAIRED|<device_name>|<rfc3339>"`).
pub fn encode_revoked_quic_reason(device_name: &str, at_utc: DateTime<Utc>) -> Vec<u8> {
    let clean_name = device_name.replace('|', " ").chars().take(40).collect::<String>();
    format!("UNPAIRED|{clean_name}|{}", at_utc.to_rfc3339()).into_bytes()
}

/// Parses a QUIC 410 close reason string into `(disconnected_by_name, disconnected_at_utc)`.
pub fn parse_revoked_quic_reason(raw: &str) -> Option<(String, DateTime<Utc>)> {
    let idx = raw.find("UNPAIRED|")?;
    let tail = &raw[idx + "UNPAIRED|".len()..];
    let mut parts = tail.splitn(2, '|');
    let name = parts.next()?.trim().to_owned();
    let ts_raw = parts.next()?.trim().trim_end_matches(|c: char| !c.is_ascii_alphanumeric() && c != 'Z' && c != '+' && c != '-');
    let ts = DateTime::parse_from_rfc3339(ts_raw)
        .map(|dt| dt.with_timezone(&Utc))
        .unwrap_or_else(|_| Utc::now());
    if name.is_empty() { return None; }
    Some((name, ts))
}

fn prepare_unpair_package(
    local_name: &str,
    local_device_id: Uuid,
    peer: &PairedPeerRecord,
    now: DateTime<Utc>,
) -> UnpairPreparation {
    let frame = decode_key_32(&peer.shared_key_b64).ok().and_then(|key| {
        let payload = VaultSyncSnapshot {
            sender_device_id: local_device_id,
            sender_name: local_name.to_owned(),
            sender_mode: SyncMode::Paused,
            policy_updated_utc: Some(now),
            unpair_requested: true,
            disconnected_at_utc: Some(now),
            generated_at_utc: now,
            accounts: Vec::new(),
            tombstones: Vec::new(),
        };
        encrypt_companion_frame(&key, peer.session_id, peer.next_tx_sequence, &payload).ok()
    });
    UnpairPreparation {
        notice: RevokedPeerNotice {
            session_id: peer.session_id,
            peer_device_id: peer.peer_device_id,
            peer_name: peer.peer_name.clone(),
            peer_iroh_id: peer.iroh_node_id.clone(),
            disconnected_by_name: local_name.to_owned(),
            disconnected_at_utc: now,
        },
        frame,
        lan_endpoint: peer.lan_endpoint.clone(),
        iroh_node_id: peer.iroh_node_id.clone(),
        relay_url: peer.relay_url.clone(),
        relay_channel_id: peer.relay_channel_id.clone(),
        local_device_id,
    }
}

fn push_revocation_capped(list: &mut Vec<RevokedPeerNotice>, item: RevokedPeerNotice, cap: usize) {
    list.retain(|r| r.session_id != item.session_id && r.peer_device_id != item.peer_device_id);
    list.push(item);
    if list.len() > cap {
        let drain_count = list.len() - cap;
        list.drain(0..drain_count);
    }
}

fn decode_key_32(b64: &str) -> SamResult<[u8; 32]> {
    let raw = STANDARD
        .decode(b64.trim())
        .map_err(|err| SamError::crypto(format!("Invalid shared sync key Base64: {err}")))?;
    raw.try_into()
        .map_err(|_| SamError::crypto("Shared sync key must be 32 bytes"))
}
