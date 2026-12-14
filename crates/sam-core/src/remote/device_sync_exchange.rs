//! Encrypted E2E sync frame builder and incoming/reply processor for Multi-Device Sync.
//!
//! @version 1.0.4
//! Changelog:
//! - 1.0.4 (2026-12-15): Transition peers receiving remote unpair_requested into PeerConnectionStatus::DisconnectedByPeer (preserving device name & timestamp for user confirmation) and skip syncing disconnected peers.
//! - 1.0.3 (2026-12-14): Add `build_encrypted_control_frame`, symmetric LWW `policy_updated_utc` direction propagation, remote `unpair_requested` handling, and automatic `last_sync_error` clearing.
//! - 1.0.2 (2026-12-14): Split HTTP LAN pairing and dual-transport LAN/E2E-Relay sync client into `device_sync_transport.rs`.
//! - 1.0.1 (2026-12-14): Import LAN pairing DTOs from `device_sync_lan.rs` and pass local port override.
//! - 1.0.0 (2026-12-14): Initial E2E sync frame builder and processor.

use crate::account::AccountRecord;
use crate::error::{SamError, SamResult};
use crate::remote::companion_protocol::{
    EncryptedCompanionFrame, decrypt_companion_frame, encrypt_companion_frame,
};
use crate::remote::device_sync_engine::DeviceSyncEngine;
use crate::remote::device_sync_merge::{SyncMergeStats, VaultSyncMerger};
use crate::remote::device_sync_models::{
    PairedPeerRecord, PeerConnectionStatus, SyncMode, VaultSyncSnapshot,
};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use chrono::Utc;
use uuid::Uuid;

/// Builds an encrypted E2E sync frame for `session_id` respecting its configured [`SyncMode`].
pub fn build_encrypted_sync_frame(
    engine: &DeviceSyncEngine,
    session_id: Uuid,
    local_accounts: &[AccountRecord],
) -> SamResult<(EncryptedCompanionFrame, PairedPeerRecord, Uuid)> {
    engine.mutate_and_persist(|cfg| {
        let identity = cfg.identity.clone();
        let tombstones = cfg.deleted_tombstones.clone();
        let peer = cfg
            .peers
            .iter_mut()
            .find(|p| p.session_id == session_id)
            .ok_or_else(|| SamError::remote_unauthorized("Unknown or unpaired device session"))?;
        if peer.peer_status == PeerConnectionStatus::DisconnectedByPeer {
            return Err(SamError::remote_unauthorized("Remote device has disconnected this pairing"));
        }
        if peer.sync_mode == SyncMode::Paused {
            return Err(SamError::invalid_input("Sync is paused for this paired device"));
        }
        let key = decode_key_32(&peer.shared_key_b64)?;
        let (send_accounts, send_tombs) = match peer.sync_mode {
            SyncMode::TwoWay | SyncMode::OneWayLocalToPeer => (local_accounts.to_vec(), tombstones),
            SyncMode::OneWayPeerToLocal | SyncMode::Paused => (Vec::new(), Vec::new()),
        };
        let payload = VaultSyncSnapshot {
            sender_device_id: identity.device_id,
            sender_name: identity.device_name,
            sender_mode: peer.sync_mode,
            policy_updated_utc: peer.policy_updated_utc,
            unpair_requested: false,
            disconnected_at_utc: None,
            generated_at_utc: Utc::now(),
            accounts: send_accounts,
            tombstones: send_tombs,
        };
        let seq = peer.next_tx_sequence;
        peer.next_tx_sequence = peer.next_tx_sequence.saturating_add(1);
        let frame = encrypt_companion_frame(&key, peer.session_id, seq, &payload)?;
        Ok((frame, peer.clone(), identity.device_id))
    })
}

/// Builds an encrypted control frame propagating a direction change (including `Paused`) or unpair signal.
pub fn build_encrypted_control_frame(
    engine: &DeviceSyncEngine,
    session_id: Uuid,
    unpair_requested: bool,
) -> SamResult<(EncryptedCompanionFrame, PairedPeerRecord, Uuid)> {
    engine.mutate_and_persist(|cfg| {
        let identity = cfg.identity.clone();
        let peer = cfg
            .peers
            .iter_mut()
            .find(|p| p.session_id == session_id)
            .ok_or_else(|| SamError::remote_unauthorized("Unknown or unpaired device session"))?;
        let key = decode_key_32(&peer.shared_key_b64)?;
        let payload = VaultSyncSnapshot {
            sender_device_id: identity.device_id,
            sender_name: identity.device_name,
            sender_mode: peer.sync_mode,
            policy_updated_utc: peer.policy_updated_utc.or_else(|| Some(Utc::now())),
            unpair_requested,
            disconnected_at_utc: if unpair_requested { Some(Utc::now()) } else { None },
            generated_at_utc: Utc::now(),
            accounts: Vec::new(),
            tombstones: Vec::new(),
        };
        let seq = peer.next_tx_sequence;
        peer.next_tx_sequence = peer.next_tx_sequence.saturating_add(1);
        let frame = encrypt_companion_frame(&key, peer.session_id, seq, &payload)?;
        Ok((frame, peer.clone(), identity.device_id))
    })
}

/// Decrypts an incoming E2E sync frame, merges into `local_accounts` honoring local [`SyncMode`],
/// and returns `(merged_accounts, local_modified, stats, reply_frame)`.
pub fn process_incoming_sync_frame(
    engine: &DeviceSyncEngine,
    frame: &EncryptedCompanionFrame,
    local_accounts: &[AccountRecord],
    transport_label: &str,
) -> SamResult<(Vec<AccountRecord>, bool, SyncMergeStats, EncryptedCompanionFrame)> {
    engine.mutate_and_persist(|cfg| {
        let identity = cfg.identity.clone();
        let local_tombs = cfg.deleted_tombstones.clone();
        let peer_idx = cfg
            .peers
            .iter()
            .position(|p| p.session_id == frame.session_id)
            .ok_or_else(|| {
                SamError::remote_unauthorized("Rejected sync frame from unknown or unpaired device")
            })?;
        let peer = &mut cfg.peers[peer_idx];
        if frame.sequence <= peer.last_rx_sequence {
            return Err(SamError::remote_unauthorized(
                "Rejected replayed or out-of-order sync frame",
            ));
        }
        let key = decode_key_32(&peer.shared_key_b64)?;
        let incoming: VaultSyncSnapshot = decrypt_companion_frame(&key, frame)?;
        peer.last_rx_sequence = frame.sequence;
        peer.last_sync_error = None;

        // If the remote device unpaired us, send an encrypted ACK and mark peer DisconnectedByPeer
        // so the local user sees who disconnected and when, and confirms removal cleanly.
        if incoming.unpair_requested {
            let disc_at = incoming.disconnected_at_utc.unwrap_or(incoming.generated_at_utc);
            let ack = VaultSyncSnapshot {
                sender_device_id: identity.device_id,
                sender_name: identity.device_name,
                sender_mode: SyncMode::Paused,
                policy_updated_utc: Some(Utc::now()),
                unpair_requested: true,
                disconnected_at_utc: Some(disc_at),
                generated_at_utc: Utc::now(),
                accounts: Vec::new(),
                tombstones: Vec::new(),
            };
            let tx_seq = peer.next_tx_sequence;
            let reply_frame = encrypt_companion_frame(&key, peer.session_id, tx_seq, &ack)?;
            peer.peer_status = PeerConnectionStatus::DisconnectedByPeer;
            peer.sync_mode = SyncMode::Paused;
            peer.disconnected_by_name = Some(incoming.sender_name.clone());
            peer.disconnected_at_utc = Some(disc_at);
            peer.last_sync_error = Some(format!(
                "Disconnected by '{}' at {} — confirm to remove this pairing",
                incoming.sender_name,
                disc_at.format("%Y-%m-%d %H:%M:%S UTC")
            ));
            return Ok((local_accounts.to_vec(), false, SyncMergeStats::default(), reply_frame));
        }

        // Adopt remote sync direction symmetrically whenever its LWW policy timestamp is newer.
        if let Some(inc_ts) = incoming.policy_updated_utc
            && peer.policy_updated_utc.is_none_or(|cur| inc_ts > cur)
        {
            peer.sync_mode = incoming.sender_mode.mirror_for_remote();
            peer.policy_updated_utc = Some(inc_ts);
        }

        let mode = peer.sync_mode;
        let merge_res = VaultSyncMerger::merge(
            local_accounts,
            &local_tombs,
            &incoming.accounts,
            &incoming.tombstones,
            mode,
        );
        let (reply_accounts, reply_tombs) = match mode {
            SyncMode::TwoWay | SyncMode::OneWayLocalToPeer => (
                merge_res.merged_accounts.clone(),
                merge_res.merged_tombstones.clone(),
            ),
            SyncMode::OneWayPeerToLocal | SyncMode::Paused => (Vec::new(), Vec::new()),
        };
        let reply_payload = VaultSyncSnapshot {
            sender_device_id: identity.device_id,
            sender_name: identity.device_name,
            sender_mode: mode,
            policy_updated_utc: peer.policy_updated_utc,
            unpair_requested: false,
            disconnected_at_utc: None,
            generated_at_utc: Utc::now(),
            accounts: reply_accounts,
            tombstones: reply_tombs,
        };
        let tx_seq = peer.next_tx_sequence;
        peer.next_tx_sequence = peer.next_tx_sequence.saturating_add(1);
        peer.last_sync_utc = Some(Utc::now());
        peer.last_sync_transport = Some(transport_label.to_owned());
        let reply_frame = encrypt_companion_frame(&key, peer.session_id, tx_seq, &reply_payload)?;
        cfg.deleted_tombstones = merge_res.merged_tombstones;

        Ok((
            merge_res.merged_accounts,
            merge_res.local_modified,
            merge_res.stats,
            reply_frame,
        ))
    })
}

/// Applies an encrypted reply or relay mailbox frame received from a peer after initiating sync.
pub fn apply_peer_reply_frame(
    engine: &DeviceSyncEngine,
    frame: &EncryptedCompanionFrame,
    local_accounts: &[AccountRecord],
    transport_label: &str,
) -> SamResult<(Vec<AccountRecord>, bool, SyncMergeStats)> {
    engine.mutate_and_persist(|cfg| {
        let local_tombs = cfg.deleted_tombstones.clone();
        let peer_idx = cfg
            .peers
            .iter()
            .position(|p| p.session_id == frame.session_id)
            .ok_or_else(|| SamError::remote_unauthorized("Unknown or unpaired device session"))?;
        let peer = &mut cfg.peers[peer_idx];
        peer.last_sync_utc = Some(Utc::now());
        peer.last_sync_transport = Some(transport_label.to_owned());
        peer.last_sync_error = None;
        if frame.sequence <= peer.last_rx_sequence {
            return Ok((local_accounts.to_vec(), false, SyncMergeStats::default()));
        }
        let key = decode_key_32(&peer.shared_key_b64)?;
        let incoming: VaultSyncSnapshot = decrypt_companion_frame(&key, frame)?;
        peer.last_rx_sequence = frame.sequence;

        if incoming.unpair_requested {
            let disc_at = incoming.disconnected_at_utc.unwrap_or(incoming.generated_at_utc);
            peer.peer_status = PeerConnectionStatus::DisconnectedByPeer;
            peer.sync_mode = SyncMode::Paused;
            peer.disconnected_by_name = Some(incoming.sender_name.clone());
            peer.disconnected_at_utc = Some(disc_at);
            peer.last_sync_error = Some(format!(
                "Disconnected by '{}' at {} — confirm to remove this pairing",
                incoming.sender_name,
                disc_at.format("%Y-%m-%d %H:%M:%S UTC")
            ));
            return Ok((local_accounts.to_vec(), false, SyncMergeStats::default()));
        }
        if let Some(inc_ts) = incoming.policy_updated_utc
            && peer.policy_updated_utc.is_none_or(|cur| inc_ts > cur)
        {
            peer.sync_mode = incoming.sender_mode.mirror_for_remote();
            peer.policy_updated_utc = Some(inc_ts);
        }

        let res = VaultSyncMerger::merge(
            local_accounts,
            &local_tombs,
            &incoming.accounts,
            &incoming.tombstones,
            peer.sync_mode,
        );
        cfg.deleted_tombstones = res.merged_tombstones;
        Ok((res.merged_accounts, res.local_modified, res.stats))
    })
}

fn decode_key_32(b64: &str) -> SamResult<[u8; 32]> {
    let raw = STANDARD
        .decode(b64.trim())
        .map_err(|err| SamError::crypto(format!("Invalid shared sync key Base64: {err}")))?;
    raw.try_into()
        .map_err(|_| SamError::crypto("Shared sync key must be 32 bytes"))
}
