//! Typed Tauri IPC command handlers for Multi-Device E2E Sync.
//!
//! @version 1.0.5
//! Changelog:
//! - 1.0.5 (2026-12-14): Auto-extract PIN from JSON when omitted, trigger immediate two-way union sync on pair, propagate direction changes & unpair signals symmetrically to remote peers, and emit real-time Tauri sync events.
//! - 1.0.4 (2026-12-14): Pass active `IrohP2pSyncNode` to `join_pairing_over_lan` for automatic firewall-proof same-LAN P2P pairing fallback.
//! - 1.0.3 (2026-12-14): Expose live P2P QUIC/DERP status, pass `IrohP2pSyncNode` to `sync_run_now`, and immediately sever active P2P connections on unpair.
//! - 1.0.2 (2026-12-14): Use `sam_core::remote::DeviceSyncClient` instead of direct `reqwest` crate reference.
//! - 1.0.1 (2026-12-14): Split background auto-sync loop and vault bridge into `sync_runtime.rs`.

use crate::commands::sync_runtime::{
    emit_sync_event, ensure_sync_listener_started, run_sync_cycle, trigger_sync_signal,
};
use crate::state::{SamAppState, SamCommandResponse};
use sam_core::diagnostics::AuditLevel;
use sam_core::error::SamError;
use sam_core::remote::{
    DeviceKind, DevicePairingOffer, DeviceSyncClient, PairedPeerView, SyncMode, SyncPeerOutcome,
    detect_lan_ip,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};
use uuid::Uuid;

/// Full multi-device sync status snapshot returned to Settings and Remote Hub views.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceSyncStateDto {
    /// Persistent local device UUID.
    pub device_id: Uuid,
    /// Human-readable local device name shown in sync direction dropdowns.
    pub device_name: String,
    /// Local device class (`desktop` or `mobile`).
    pub device_kind: DeviceKind,
    /// Detected active LAN IPv4 address.
    pub lan_ip: String,
    /// Bound LAN listener port (`7964` or ephemeral fallback).
    pub listen_port: u16,
    /// Whether the LAN pairing & sync HTTP listener is currently running.
    pub listener_running: bool,
    /// Whether the Tailscale-style P2P QUIC (Hole Punch + DERP) cross-network node is online.
    pub p2p_ready: bool,
    /// Short display preview of this device's persistent P2P `EndpointId`.
    pub p2p_endpoint_id: Option<String>,
    /// Global switch controlling automatic background synchronization.
    pub auto_sync_enabled: bool,
    /// Background auto-sync interval in seconds.
    pub sync_interval_secs: u64,
    /// Optional custom Cross-Network E2E Relay URL override.
    pub default_relay_url: Option<String>,
    /// Secret-free projections of all currently paired peer devices.
    pub peers: Vec<PairedPeerView>,
}

async fn build_state_dto(state: &SamAppState) -> DeviceSyncStateDto {
    let cfg = state.device_sync.snapshot_config();
    let srv = state.sync_handles.lan_server.read().await;
    let (listener_running, listen_port) = match srv.as_ref() {
        Some(h) => (true, h.local_addr().port()),
        None => (false, cfg.listen_port),
    };
    let p2p_endpoint_id = state
        .sync_handles
        .p2p_node
        .read()
        .await
        .as_ref()
        .map(|n| n.endpoint_id().to_owned());
    DeviceSyncStateDto {
        device_id: cfg.identity.device_id,
        device_name: cfg.identity.device_name,
        device_kind: cfg.identity.device_kind,
        lan_ip: detect_lan_ip(),
        listen_port,
        listener_running,
        p2p_ready: p2p_endpoint_id.is_some(),
        p2p_endpoint_id,
        auto_sync_enabled: cfg.auto_sync_enabled,
        sync_interval_secs: cfg.sync_interval_secs,
        default_relay_url: cfg.default_relay_url,
        peers: cfg.peers.iter().map(PairedPeerView::from).collect(),
    }
}

/// Returns full Multi-Device Sync settings, local device identity, LAN/P2P status, and paired peers.
#[tauri::command]
pub async fn sync_get_state(
    state: State<'_, SamAppState>,
) -> Result<SamCommandResponse<DeviceSyncStateDto>, ()> {
    Ok(SamCommandResponse::success(build_state_dto(&state).await))
}

/// Updates local device name, auto-sync ON/OFF switch, interval, or optional custom relay URL.
#[tauri::command]
pub async fn sync_update_settings(
    state: State<'_, SamAppState>,
    device_name: Option<String>,
    auto_sync_enabled: Option<bool>,
    sync_interval_secs: Option<u64>,
    default_relay_url: Option<String>,
) -> Result<SamCommandResponse<DeviceSyncStateDto>, ()> {
    if let Err(err) = state
        .device_sync
        .update_settings(device_name, auto_sync_enabled, sync_interval_secs, default_relay_url)
    {
        return Ok(SamCommandResponse::failure(err));
    }
    Ok(SamCommandResponse::success(build_state_dto(&state).await))
}

/// Generates a one-time same-LAN pairing offer (ensuring the LAN listener is active).
#[tauri::command]
pub async fn sync_create_pairing_offer(
    app: AppHandle,
    state: State<'_, SamAppState>,
    ttl_seconds: Option<i64>,
) -> Result<SamCommandResponse<DevicePairingOffer>, ()> {
    let port = match ensure_sync_listener_started(&app, &state).await {
        Ok(p) => p,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    Ok(SamCommandResponse::from_result(
        state.device_sync.create_pairing_offer(ttl_seconds.unwrap_or(180), Some(port)),
    ))
}

/// Joins another SAM device on the same LAN using its pasted pairing code JSON (auto-extracts PIN if omitted).
#[tauri::command]
pub async fn sync_join_pairing_offer(
    app: AppHandle,
    state: State<'_, SamAppState>,
    offer_json: String,
    pin: Option<String>,
) -> Result<SamCommandResponse<PairedPeerView>, ()> {
    let local_port = ensure_sync_listener_started(&app, &state).await.ok();
    let offer: DevicePairingOffer = match serde_json::from_str(offer_json.trim()) {
        Ok(o) => o,
        Err(err) => {
            return Ok(SamCommandResponse::failure(SamError::invalid_input(format!(
                "Invalid pairing code format: {err}"
            ))));
        }
    };
    let resolved_pin = pin
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| offer.one_time_pin.trim().to_owned());
    let p2p = state.sync_handles.p2p_node.read().await.clone();
    let client = DeviceSyncClient::new();
    match client
        .join_pairing_over_lan(&state.device_sync, p2p.as_deref(), &offer, &resolved_pin, local_port)
        .await
    {
        Ok(peer) => {
            state
                .record_audit(
                    AuditLevel::Info,
                    "device_sync",
                    &format!("Paired on LAN with '{}' ({:?})", peer.peer_name, peer.peer_kind),
                )
                .await;
            emit_sync_event(&app, "paired", &peer.peer_name, None);
            // Immediately trigger Two-Way union merge so both devices receive all accounts right away.
            trigger_sync_signal(app, &state, "paired");
            Ok(SamCommandResponse::success(peer))
        }
        Err(err) => Ok(SamCommandResponse::failure(err)),
    }
}

/// Updates the sync mode symmetrically and immediately signals the remote peer (reporting offline errors cleanly).
#[tauri::command]
pub async fn sync_set_peer_mode(
    app: AppHandle,
    state: State<'_, SamAppState>,
    session_id: Uuid,
    mode: SyncMode,
) -> Result<SamCommandResponse<PairedPeerView>, ()> {
    let view = match state.device_sync.set_peer_sync_mode(session_id, mode) {
        Ok(v) => v,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let p2p = state.sync_handles.p2p_node.read().await.clone();
    let client = DeviceSyncClient::new();
    let push_res = client.push_control_signal(&state.device_sync, p2p.as_deref(), session_id, false).await;
    match push_res {
        Ok(_) => {
            emit_sync_event(&app, "mode_changed", &view.peer_name, None);
            if mode != SyncMode::Paused {
                trigger_sync_signal(app, &state, "mode_changed");
            }
        }
        Err(err) => {
            let msg = err.message().to_owned();
            state.record_audit(AuditLevel::Warn, "device_sync", &msg).await;
            emit_sync_event(&app, "offline_error", &view.peer_name, Some(msg));
        }
    }
    let updated = state.device_sync.list_peers().into_iter().find(|p| p.session_id == session_id).unwrap_or(view);
    Ok(SamCommandResponse::success(updated))
}

/// Triggers an immediate 3-tier sync (Direct LAN -> P2P QUIC/DERP -> Optional Custom Relay).
#[tauri::command]
pub async fn sync_run_now(
    app: AppHandle,
    state: State<'_, SamAppState>,
    session_id: Option<Uuid>,
) -> Result<SamCommandResponse<Vec<SyncPeerOutcome>>, ()> {
    let store = match state.require_vault().await {
        Ok(s) => s,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let p2p = state.sync_handles.p2p_node.read().await.clone();
    let client = DeviceSyncClient::new();
    let res = run_sync_cycle(
        &state.device_sync, &store, &client, p2p.as_deref(), &state.audit_logger, session_id,
    ).await;
    if let Ok(ref outcomes) = res {
        if outcomes.iter().any(|o| o.local_modified) {
            let _ = app.emit("sam://vault-updated", outcomes.len());
        }
        emit_sync_event(&app, "synced", "manual", None);
    }
    Ok(SamCommandResponse::from_result(res))
}

/// Unpairs and revokes a single paired device immediately, notifying the remote peer if online.
#[tauri::command]
pub async fn sync_unpair_device(
    app: AppHandle,
    state: State<'_, SamAppState>,
    session_id: Uuid,
) -> Result<SamCommandResponse<bool>, ()> {
    let p2p = state.sync_handles.p2p_node.read().await.clone();
    let client = DeviceSyncClient::new();
    let _ = client.push_control_signal(&state.device_sync, p2p.as_deref(), session_id, true).await;
    match state.device_sync.unpair_peer(session_id) {
        Ok((removed, old_iroh_id)) => {
            if let (Some(node), Some(id)) = (p2p, old_iroh_id) {
                node.disconnect_peer(&id).await;
            }
            emit_sync_event(&app, "unpaired", "peer", None);
            Ok(SamCommandResponse::success(removed))
        }
        Err(err) => Ok(SamCommandResponse::failure(err)),
    }
}

/// Unpairs and revokes all paired devices immediately, notifying online peers before closing QUIC links.
#[tauri::command]
pub async fn sync_unpair_all(
    app: AppHandle,
    state: State<'_, SamAppState>,
) -> Result<SamCommandResponse<usize>, ()> {
    let p2p = state.sync_handles.p2p_node.read().await.clone();
    let client = DeviceSyncClient::new();
    for peer in state.device_sync.list_peers() {
        let _ = client.push_control_signal(&state.device_sync, p2p.as_deref(), peer.session_id, true).await;
    }
    match state.device_sync.unpair_all() {
        Ok(count) => {
            if let Some(node) = p2p {
                node.disconnect_all_peers().await;
            }
            emit_sync_event(&app, "unpaired", "all", None);
            Ok(SamCommandResponse::success(count))
        }
        Err(err) => Ok(SamCommandResponse::failure(err)),
    }
}
