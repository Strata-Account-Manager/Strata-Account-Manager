//! 3-tier sync transport waterfall: Tier 1 Direct LAN -> Tier 2 Iroh P2P QUIC (Hole Punch + DERP) -> Tier 3 Custom E2E Relay.
//!
//! @version 1.0.5
//! Changelog:
//! - 1.0.5 (2026-12-15): Add bounded non-blocking unpair frame delivery (<=2.5s), detect HTTP 410 Gone and QUIC 410 UNPAIRED notices to transition peers into DisconnectedByPeer, and add automated 2-way disconnect tests.
//! - 1.0.4 (2026-12-14): Add `push_control_signal` for symmetric direction/unpair propagation and persist offline peer errors automatically.
//! - 1.0.3 (2026-12-14): Add automatic P2P QUIC (`SAM_PAIR_ALPN`) same-LAN pairing fallback when LAN HTTP port 7964 is blocked by Windows Firewall / AP Isolation / iOS.
//! - 1.0.2 (2026-12-14): Add Tier 2 Tailscale-style `IrohP2pSyncNode` (QUIC + UDP Hole Punching + DERP fallback) and tune LAN fast-fail timeout to 800ms.
//! - 1.0.1 (2026-12-14): Expose reusable `DeviceSyncClient` wrapper so callers outside `sam-core` do not need a direct `reqwest` dependency.
//! - 1.0.0 (2026-12-14): Split LAN pairing HTTP client and LAN-first / E2E-Relay fallback sync from `device_sync_exchange.rs`.

use crate::account::AccountRecord;
use crate::error::{SamError, SamResult};
use crate::remote::companion_protocol::EncryptedCompanionFrame;
use crate::remote::device_sync_engine::DeviceSyncEngine;
use crate::remote::device_sync_exchange::{
    apply_peer_reply_frame, build_encrypted_control_frame, build_encrypted_sync_frame,
};
use crate::remote::device_sync_lan::{DevicePairAcceptResponse, DevicePairingOffer};
use crate::remote::device_sync_merge::SyncMergeStats;
use crate::remote::device_sync_models::{
    PairedPeerView, PeerUnpairedNoticePayload, SyncMode,
};
use crate::remote::device_sync_p2p::IrohP2pSyncNode;
use crate::remote::device_sync_revocation::{UnpairPreparation, parse_revoked_quic_reason};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::time::Duration;
use uuid::Uuid;

/// Reusable HTTP client for LAN pairing handshakes and 3-tier cross-network sync.
#[derive(Clone, Default)]
pub struct DeviceSyncClient {
    http: reqwest::Client,
}

impl DeviceSyncClient {
    /// Creates a new reusable sync HTTP client.
    pub fn new() -> Self {
        Self { http: reqwest::Client::new() }
    }

    /// Joiner handshake over LAN HTTP with automatic P2P QUIC same-LAN fallback if port 7964 is blocked.
    pub async fn join_pairing_over_lan(
        &self, engine: &DeviceSyncEngine, p2p_node: Option<&IrohP2pSyncNode>,
        offer: &DevicePairingOffer, pin_input: &str, local_port_override: Option<u16>,
    ) -> SamResult<PairedPeerView> {
        join_pairing_over_lan(engine, &self.http, p2p_node, offer, pin_input, local_port_override).await
    }
    /// Synchronizes with one paired peer via Direct LAN -> Iroh P2P QUIC (Hole Punch + DERP) -> Optional Custom Relay.
    pub async fn sync_with_peer(
        &self, engine: &DeviceSyncEngine, p2p_node: Option<&IrohP2pSyncNode>,
        session_id: Uuid, local_accounts: &[AccountRecord],
    ) -> SamResult<(Vec<AccountRecord>, SyncPeerOutcome)> {
        let res = sync_with_peer_dual_transport(engine, &self.http, p2p_node, session_id, local_accounts).await;
        if let Err(ref err) = res { engine.record_peer_sync_error(session_id, Some(err.message().to_owned())); }
        res
    }
    /// Sends an encrypted control signal (direction change or unpair notice) across LAN -> P2P QUIC/DERP -> Relay.
    pub async fn push_control_signal(
        &self, engine: &DeviceSyncEngine, p2p_node: Option<&IrohP2pSyncNode>,
        session_id: Uuid, unpair_requested: bool,
    ) -> SamResult<String> {
        let (frame, peer, local_device_id) = build_encrypted_control_frame(engine, session_id, unpair_requested)?;
        let lan_url = format!("{}/sam-sync/v1/exchange", peer.lan_endpoint.trim_end_matches('/'));
        if let Ok(resp) = self.http.post(&lan_url).timeout(Duration::from_millis(900)).json(&frame).send().await && resp.status().is_success() {
            if !unpair_requested { engine.record_peer_sync_error(session_id, None); }
            return Ok("lan".to_owned());
        }
        if let (Some(node), Some(peer_iroh_id)) = (p2p_node, peer.iroh_node_id.as_deref())
            && node.exchange_with_peer(peer_iroh_id, &frame).await.is_ok()
        {
            if !unpair_requested { engine.record_peer_sync_error(session_id, None); }
            return Ok("p2p".to_owned());
        }
        if let Some(base) = peer.relay_url.clone().or_else(|| engine.snapshot_config().default_relay_url).filter(|u| !u.trim().is_empty()) {
            let put_url = format!("{}/v1/mailbox/{}/{}", base.trim_end_matches('/'), peer.relay_channel_id, local_device_id);
            if let Ok(r) = self.http.put(&put_url).timeout(Duration::from_secs(5)).json(&frame).send().await && r.status().is_success() {
                if !unpair_requested { engine.record_peer_sync_error(session_id, None); }
                return Ok("relay".to_owned());
            }
        }
        let msg = format!("Peer '{}' offline — change will sync automatically when back online", peer.peer_name);
        if !unpair_requested { engine.record_peer_sync_error(session_id, Some(msg.clone())); }
        Err(SamError::network(msg))
    }

    /// Fast bounded (<=2.5s) best-effort delivery of a pre-encrypted unpair notice over LAN -> P2P -> Relay.
    pub async fn deliver_unpair_frame_bounded(&self, p2p_node: Option<&IrohP2pSyncNode>, prep: &UnpairPreparation) {
        let Some(ref frame) = prep.frame else {
            if let (Some(node), Some(id)) = (p2p_node, prep.iroh_node_id.as_deref()) { node.disconnect_peer(id).await; }
            return;
        };
        let lan_url = format!("{}/sam-sync/v1/exchange", prep.lan_endpoint.trim_end_matches('/'));
        if let Ok(r) = self.http.post(&lan_url).timeout(Duration::from_millis(600)).json(frame).send().await && r.status().is_success() {
            if let (Some(node), Some(id)) = (p2p_node, prep.iroh_node_id.as_deref()) { node.disconnect_peer(id).await; }
            return;
        }
        if let (Some(node), Some(id)) = (p2p_node, prep.iroh_node_id.as_deref()) {
            node.send_unpair_frame_fast(id, frame).await;
            return;
        }
        if let Some(base) = prep.relay_url.as_deref().filter(|u| !u.trim().is_empty()) {
            let put_url = format!("{}/v1/mailbox/{}/{}", base.trim_end_matches('/'), prep.relay_channel_id, prep.local_device_id);
            let _ = self.http.put(&put_url).timeout(Duration::from_secs(2)).json(frame).send().await;
        }
    }
}

fn disconnected_outcome(
    engine: &DeviceSyncEngine, session_id: Uuid, peer_name: String, transport: &str,
    by_name: String, at_utc: chrono::DateTime<Utc>, local_accounts: &[AccountRecord],
) -> (Vec<AccountRecord>, SyncPeerOutcome) {
    let _ = engine.mark_peer_disconnected_by_remote(session_id, by_name.clone(), at_utc);
    let err = format!("Disconnected by '{by_name}' at {}", at_utc.format("%Y-%m-%d %H:%M:%S UTC"));
    (local_accounts.to_vec(), SyncPeerOutcome {
        session_id, peer_name, transport: transport.to_owned(), local_modified: false,
        stats: SyncMergeStats::default(), error: Some(err), peer_disconnected: true,
    })
}

/// Outcome of a single peer synchronization round over LAN, P2P QUIC/DERP, or Custom Relay.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncPeerOutcome {
    /// Target paired session UUID.
    pub session_id: Uuid,
    /// Human-readable peer device name.
    pub peer_name: String,
    /// Transport used (`"lan"`, `"p2p"`, `"relay"`, or `"none"`).
    pub transport: String,
    /// Whether local vault records changed during this round.
    pub local_modified: bool,
    /// Merge statistics for this round.
    pub stats: SyncMergeStats,
    /// Optional error message if sync failed.
    pub error: Option<String>,
    /// True when the remote peer signaled an explicit disconnect (`410` or encrypted unpair frame).
    #[serde(default)]
    pub peer_disconnected: bool,
}

/// Joiner handshake over Direct LAN HTTP with automatic same-LAN P2P QUIC fallback (`SAM_PAIR_ALPN`).
pub async fn join_pairing_over_lan(
    engine: &DeviceSyncEngine,
    http: &reqwest::Client,
    p2p_node: Option<&IrohP2pSyncNode>,
    offer: &DevicePairingOffer,
    pin_input: &str,
    local_port_override: Option<u16>,
) -> SamResult<PairedPeerView> {
    let (joiner_secret, req) = engine.prepare_join_request(offer, pin_input, local_port_override)?;
    let url = format!("{}/sam-sync/v1/pair/accept", offer.lan_endpoint.trim_end_matches('/'));
    let lan_err = match http.post(&url).timeout(Duration::from_millis(2500)).json(&req).send().await {
        Ok(resp) if resp.status().is_success() => {
            let accepted: DevicePairAcceptResponse = resp
                .json()
                .await
                .map_err(|err| SamError::invalid_input(format!("Invalid LAN pairing response: {err}")))?;
            return engine.finalize_join_pairing(offer, &joiner_secret, &accepted);
        }
        Ok(resp) => {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            return Err(SamError::remote_unauthorized(format!("Host rejected LAN pairing ({status}): {body}")));
        }
        Err(err) => err.to_string(),
    };

    // Automatic firewall-proof same-LAN fallback over Iroh P2P QUIC (still strictly enforces same subnet + PIN).
    if let (Some(node), Some(host_iroh)) = (p2p_node, offer.host_iroh_id.as_deref()) {
        let accepted = node.pair_with_host(host_iroh, &req).await?;
        return engine.finalize_join_pairing(offer, &joiner_secret, &accepted);
    }

    Err(SamError::network(format!(
        "Could not reach host on LAN ({url}). Keep SAM open on the host device on the same Wi-Fi: {lan_err}"
    )))
}

/// Synchronizes with one paired peer using a 3-tier waterfall:
/// 1. Direct LAN (800ms fast path for same-network instant sync).
/// 2. `iroh` P2P QUIC MagicSock (UDP Hole Punching + automatic DERP Relay fallback across different networks).
/// 3. Optional self-hosted Blind E2E HTTP Relay fallback.
pub async fn sync_with_peer_dual_transport(
    engine: &DeviceSyncEngine,
    http: &reqwest::Client,
    p2p_node: Option<&IrohP2pSyncNode>,
    session_id: Uuid,
    local_accounts: &[AccountRecord],
) -> SamResult<(Vec<AccountRecord>, SyncPeerOutcome)> {
    let (frame, peer, local_device_id) = build_encrypted_sync_frame(engine, session_id, local_accounts)?;

    // Tier 1: Direct LAN exchange (800ms snappy timeout so off-LAN devices fail over immediately).
    let lan_url = format!("{}/sam-sync/v1/exchange", peer.lan_endpoint.trim_end_matches('/'));
    if let Ok(resp) = http.post(&lan_url).timeout(Duration::from_millis(800)).json(&frame).send().await {
        if resp.status() == reqwest::StatusCode::GONE {
            let body = resp.text().await.unwrap_or_default();
            let (by_name, at_utc) = serde_json::from_str::<PeerUnpairedNoticePayload>(&body)
                .map(|p| (p.disconnected_by, p.disconnected_at_utc))
                .unwrap_or_else(|_| (peer.peer_name.clone(), Utc::now()));
            return Ok(disconnected_outcome(engine, session_id, peer.peer_name, "lan", by_name, at_utc, local_accounts));
        }
        if resp.status().is_success() && let Ok(reply) = resp.json::<EncryptedCompanionFrame>().await {
            let (merged, modified, stats) = apply_peer_reply_frame(engine, &reply, local_accounts, "lan")?;
            return Ok((merged, SyncPeerOutcome {
                session_id, peer_name: peer.peer_name, transport: "lan".to_owned(),
                local_modified: modified, stats, error: None, peer_disconnected: false,
            }));
        }
    }

    // Tier 2: Zero-config Tailscale-style P2P QUIC (UDP Hole Punching + automatic DERP Relay).
    let mut p2p_err_note: Option<String> = None;
    if let (Some(node), Some(peer_iroh_id)) = (p2p_node, peer.iroh_node_id.as_deref()) {
        match node.exchange_with_peer(peer_iroh_id, &frame).await {
            Ok(reply) => {
                let (merged, modified, stats) = apply_peer_reply_frame(engine, &reply, local_accounts, "p2p")?;
                return Ok((merged, SyncPeerOutcome {
                    session_id, peer_name: peer.peer_name, transport: "p2p".to_owned(),
                    local_modified: modified, stats, error: None, peer_disconnected: false,
                }));
            }
            Err(err) => {
                if let Some((by_name, at_utc)) = parse_revoked_quic_reason(err.message()) {
                    node.disconnect_peer(peer_iroh_id).await;
                    return Ok(disconnected_outcome(engine, session_id, peer.peer_name, "p2p", by_name, at_utc, local_accounts));
                }
                p2p_err_note = Some(err.message().to_owned());
            }
        }
    }

    // Tier 3: Optional custom Blind E2E HTTP Relay fallback.
    let relay_base = peer.relay_url.clone().or_else(|| engine.snapshot_config().default_relay_url);
    let Some(base) = relay_base.filter(|u| !u.trim().is_empty()) else {
        let detail = p2p_err_note.unwrap_or_else(|| {
            "Peer has no P2P EndpointId yet — re-pair once on LAN to enable zero-config cross-network P2P".to_owned()
        });
        return Err(SamError::network(format!("Peer '{}' unreachable via LAN/P2P: {detail}", peer.peer_name)));
    };
    let base = base.trim_end_matches('/');
    let put_url = format!("{base}/v1/mailbox/{}/{}", peer.relay_channel_id, local_device_id);
    let put_resp = http
        .put(&put_url)
        .timeout(Duration::from_secs(8))
        .json(&frame)
        .send()
        .await
        .map_err(|err| SamError::network(format!("E2E Relay upload failed: {err}")))?;
    if !put_resp.status().is_success() {
        return Err(SamError::network(format!("E2E Relay rejected encrypted upload (HTTP {})", put_resp.status())));
    }

    let get_url = format!("{base}/v1/mailbox/{}/{}", peer.relay_channel_id, peer.peer_device_id);
    if let Ok(get_resp) = http.get(&get_url).timeout(Duration::from_secs(8)).send().await
        && get_resp.status().is_success()
        && let Ok(peer_frame) = get_resp.json::<EncryptedCompanionFrame>().await
    {
        let (merged, modified, stats) = apply_peer_reply_frame(engine, &peer_frame, local_accounts, "relay")?;
        return Ok((merged, SyncPeerOutcome {
            session_id, peer_name: peer.peer_name, transport: "relay".to_owned(),
            local_modified: modified, stats, error: None, peer_disconnected: false,
        }));
    }

    let _ = engine.mutate_and_persist(|cfg| {
        if let Some(p) = cfg.peers.iter_mut().find(|x| x.session_id == session_id) {
            p.last_sync_utc = Some(Utc::now());
            p.last_sync_transport = Some("relay".to_owned());
        }
        Ok(())
    });
    Ok((local_accounts.to_vec(), SyncPeerOutcome {
        session_id, peer_name: peer.peer_name, transport: "relay".to_owned(),
        local_modified: false,
        stats: SyncMergeStats {
            pushed_to_peer: if matches!(peer.sync_mode, SyncMode::TwoWay | SyncMode::OneWayLocalToPeer) {
                local_accounts.len()
            } else { 0 },
            ..SyncMergeStats::default()
        },
        error: None,
        peer_disconnected: false,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::AccountLoginSource;
    use crate::remote::device_sync_exchange::process_incoming_sync_frame;
    use std::net::{IpAddr, Ipv4Addr};
    use tempfile::tempdir;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[test]
    fn lan_guard_blocks_public_ip_and_allows_private_lan_multi_device_pairing() {
        let dir_host = tempdir().expect("host dir");
        let dir_phone = tempdir().expect("phone dir");
        let dir_laptop = tempdir().expect("laptop dir");

        let host = DeviceSyncEngine::load_or_create(dir_host.path().to_path_buf());
        let phone = DeviceSyncEngine::load_or_create(dir_phone.path().to_path_buf());
        let laptop = DeviceSyncEngine::load_or_create(dir_laptop.path().to_path_buf());
        host.set_local_iroh_id("host_endpoint_id_demo".into());
        phone.set_local_iroh_id("phone_endpoint_id_demo".into());
        host.update_settings(Some("Shiroz-PC".into()), Some(true), Some(30), None).expect("host cfg");
        phone.update_settings(Some("Shiroz-Phone".into()), Some(true), Some(30), None).expect("phone cfg");
        laptop.update_settings(Some("Work-Laptop".into()), Some(true), Some(30), None).expect("laptop cfg");

        let offer1 = host.create_pairing_offer(120, None).expect("offer1");
        let (phone_sec, phone_req) = phone.prepare_join_request(&offer1, &offer1.one_time_pin, None).expect("phone req");
        assert!(host.accept_lan_pairing(IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8)), &phone_req).is_err());

        let offer1b = host.create_pairing_offer(120, None).expect("offer1b");
        let (phone_sec2, phone_req2) = phone.prepare_join_request(&offer1b, &offer1b.one_time_pin, None).expect("req2");
        let resp1 = host.accept_lan_pairing(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 42)), &phone_req2).expect("lan accept 1");
        let view1 = phone.finalize_join_pairing(&offer1b, &phone_sec2, &resp1).expect("finalize 1");
        drop(phone_sec);
        assert!(host.is_paired_iroh_peer("phone_endpoint_id_demo"));
        assert!(host.verify_session_matches_iroh_id(view1.session_id, "phone_endpoint_id_demo"));
        assert!(!host.is_paired_iroh_peer("attacker_unknown_id"));

        let offer2 = host.create_pairing_offer(120, None).expect("offer2");
        let (lap_sec, lap_req) = laptop.prepare_join_request(&offer2, &offer2.one_time_pin, None).expect("lap req");
        let resp2 = host.accept_lan_pairing(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 99)), &lap_req).expect("lan accept 2");
        laptop.finalize_join_pairing(&offer2, &lap_sec, &resp2).expect("finalize 2");
        assert_eq!(host.list_peers().len(), 2);

        host.set_peer_sync_mode(resp2.session_id, SyncMode::OneWayLocalToPeer).expect("mode");
        let pc_acc = vec![AccountRecord::new("pc_main", AccountLoginSource::Cookie)];
        let phone_acc = vec![AccountRecord::new("phone_alt", AccountLoginSource::QuickLogin)];

        let (frame_from_pc, _, _) = build_encrypted_sync_frame(&host, view1.session_id, &pc_acc).expect("frame");
        let (phone_merged, phone_mod, _, reply) =
            process_incoming_sync_frame(&phone, &frame_from_pc, &phone_acc, "p2p").expect("phone rx");
        assert!(phone_mod);
        assert_eq!(phone_merged.len(), 2);

        let (pc_merged, pc_mod, _) = apply_peer_reply_frame(&host, &reply, &pc_acc, "p2p").expect("pc rx");
        assert!(pc_mod);
        assert_eq!(pc_merged.len(), 2);

        let (removed, old_iroh) = host.unpair_peer(view1.session_id).expect("unpair");
        assert!(removed);
        assert_eq!(old_iroh.as_deref(), Some("phone_endpoint_id_demo"));
        assert!(!host.is_paired_iroh_peer("phone_endpoint_id_demo"));
        assert_eq!(host.list_peers().len(), 1);
    }

    #[tokio::test]
    async fn cross_network_e2e_relay_syncs_after_initial_lan_pairing() {
        let relay = MockServer::start().await;
        let dir_a = tempdir().expect("dir_a");
        let dir_b = tempdir().expect("dir_b");
        let dev_a = DeviceSyncEngine::load_or_create(dir_a.path().to_path_buf());
        let dev_b = DeviceSyncEngine::load_or_create(dir_b.path().to_path_buf());
        dev_a.update_settings(Some("PC-A".into()), Some(true), Some(30), Some(relay.uri())).expect("cfg a");
        dev_b.update_settings(Some("Phone-B".into()), Some(true), Some(30), Some(relay.uri())).expect("cfg b");

        let mut offer = dev_a.create_pairing_offer(120, None).expect("offer");
        offer.lan_endpoint = "http://127.0.0.1:1".to_owned();
        let (sec_b, req_b) = dev_b.prepare_join_request(&offer, &offer.one_time_pin, None).expect("req");
        let resp = dev_a.accept_lan_pairing(IpAddr::V4(Ipv4Addr::LOCALHOST), &req_b).expect("accept");
        dev_b.finalize_join_pairing(&offer, &sec_b, &resp).expect("finalize");

        let peer_on_b = dev_b.snapshot_config().peers[0].clone();
        let acc_a = vec![AccountRecord::new("synced_across_nets", AccountLoginSource::UserPass)];
        let (frame_from_a, _, a_id) = build_encrypted_sync_frame(&dev_a, resp.session_id, &acc_a).expect("fa");
        let b_id = dev_b.snapshot_config().identity.device_id;

        Mock::given(method("PUT"))
            .and(path(format!("/v1/mailbox/{}/{}", peer_on_b.relay_channel_id, b_id)))
            .respond_with(ResponseTemplate::new(200))
            .mount(&relay)
            .await;
        Mock::given(method("GET"))
            .and(path(format!("/v1/mailbox/{}/{}", peer_on_b.relay_channel_id, a_id)))
            .respond_with(ResponseTemplate::new(200).set_body_json(&frame_from_a))
            .mount(&relay)
            .await;

        let http = reqwest::Client::new();
        let (merged_b, outcome) =
            sync_with_peer_dual_transport(&dev_b, &http, None, resp.session_id, &[]).await.expect("relay sync");
        assert_eq!(outcome.transport, "relay");
        assert!(outcome.local_modified);
        assert_eq!(merged_b.len(), 1);
        assert_eq!(merged_b[0].username, "synced_across_nets");
    }

    #[tokio::test]
    async fn fast_unpair_records_revocation_and_transitions_reconnecting_peer_via_http_410() {
        let lan_mock = MockServer::start().await;
        let dir_a = tempdir().expect("dir_a");
        let dir_b = tempdir().expect("dir_b");
        let dev_a = DeviceSyncEngine::load_or_create(dir_a.path().to_path_buf());
        let dev_b = DeviceSyncEngine::load_or_create(dir_b.path().to_path_buf());
        dev_a.update_settings(Some("Shiroz-PC".into()), Some(true), Some(30), None).expect("a");
        dev_b.update_settings(Some("Shiroz-iPhone".into()), Some(true), Some(30), None).expect("b");

        let mut offer = dev_a.create_pairing_offer(120, None).expect("offer");
        offer.lan_endpoint = lan_mock.uri();
        let (sec_b, req_b) = dev_b.prepare_join_request(&offer, &offer.one_time_pin, None).expect("req");
        let resp = dev_a.accept_lan_pairing(IpAddr::V4(Ipv4Addr::LOCALHOST), &req_b).expect("accept");
        dev_b.finalize_join_pairing(&offer, &sec_b, &resp).expect("finalize");

        // Device A unpairs instantly (<50ms) while Device B is offline.
        let prep = dev_a.unpair_peer_fast(resp.session_id).expect("unpair").expect("prep");
        assert!(dev_a.list_peers().is_empty());
        assert!(dev_a.find_revoked_by_session(resp.session_id).is_some());
        assert_eq!(dev_a.snapshot_config().recent_disconnects.len(), 1);

        // Device B wakes up later and tries to sync over LAN -> Device A responds HTTP 410 Gone.
        let payload = PeerUnpairedNoticePayload {
            code: "peer_unpaired".to_owned(),
            session_id: prep.notice.session_id,
            disconnected_by: prep.notice.disconnected_by_name.clone(),
            disconnected_at_utc: prep.notice.disconnected_at_utc,
        };
        Mock::given(method("POST"))
            .and(path("/sam-sync/v1/exchange"))
            .respond_with(ResponseTemplate::new(410).set_body_json(&payload))
            .mount(&lan_mock)
            .await;

        let http = reqwest::Client::new();
        let (_, outcome) = sync_with_peer_dual_transport(&dev_b, &http, None, resp.session_id, &[])
            .await
            .expect("410 handled cleanly");
        assert!(outcome.peer_disconnected);

        let peer_b = dev_b.list_peers().into_iter().next().expect("peer stays until confirmed");
        assert_eq!(peer_b.peer_status, crate::remote::PeerConnectionStatus::DisconnectedByPeer);
        assert_eq!(peer_b.disconnected_by_name.as_deref(), Some("Shiroz-PC"));
        assert!(peer_b.disconnected_at_utc.is_some());

        // User on Device B confirms disconnect -> peer removed cleanly.
        let (removed, _) = dev_b.confirm_peer_disconnect(resp.session_id).expect("confirm");
        assert!(removed);
        assert!(dev_b.list_peers().is_empty());
    }
}
