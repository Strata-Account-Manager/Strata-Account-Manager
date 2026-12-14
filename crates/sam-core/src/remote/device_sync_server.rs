//! Lightweight LAN HTTP listener for same-network device pairing and direct E2E vault sync.
//!
//! @version 1.0.3
//! Changelog:
//! - 1.0.3 (2026-12-15): Return structured HTTP 410 Gone (PeerUnpairedNoticePayload) for revoked session IDs and emit disconnected_by_peer live event when an incoming unpair frame is processed.
//! - 1.0.2 (2026-12-14): Add `on_sync_event` notification callback on `SyncVaultBridge` so Host UI updates live on incoming pairing, mode changes, unpair, and vault merges.
//! - 1.0.1 (2026-12-14): Import LAN pairing DTOs from `device_sync_lan.rs`.
//! - 1.0.0 (2026-12-14): Initial DeviceSyncServerHandle enforcing ConnectInfo LAN-only pairing and ChaCha20-Poly1305 vault sync exchange.

use crate::account::AccountRecord;
use crate::error::{SamError, SamResult};
use crate::remote::companion_protocol::EncryptedCompanionFrame;
use crate::remote::device_sync_engine::DeviceSyncEngine;
use crate::remote::device_sync_exchange::process_incoming_sync_frame;
use crate::remote::device_sync_lan::{DevicePairAcceptRequest, DevicePairAcceptResponse};
use crate::remote::device_sync_models::{PeerConnectionStatus, PeerUnpairedNoticePayload};
use axum::extract::{ConnectInfo, State};
use axum::http::StatusCode;
use axum::routing::post;
use axum::{Json, Router};
use std::future::Future;
use std::net::{Ipv4Addr, SocketAddr};
use std::pin::Pin;
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

/// Async bridge allowing the LAN sync listener to read and persist the unlocked vault without coupling `sam-core` to Tauri.
pub trait SyncVaultBridge: Send + Sync + 'static {
    /// Loads current accounts from the unlocked vault.
    fn load_accounts(&self) -> Pin<Box<dyn Future<Output = SamResult<Vec<AccountRecord>>> + Send + '_>>;

    /// Atomically persists merged accounts into the unlocked vault.
    fn save_accounts(
        &self,
        accounts: Vec<AccountRecord>,
    ) -> Pin<Box<dyn Future<Output = SamResult<()>> + Send + '_>>;

    /// Optional real-time notification hook emitted to the frontend whenever pairing or incoming sync updates state.
    fn on_sync_event(&self, _event_kind: &str, _detail: &str) {}
}

#[derive(Clone)]
struct SyncServerState {
    engine: Arc<DeviceSyncEngine>,
    vault_bridge: Arc<dyn SyncVaultBridge>,
}

/// Running handle for the LAN device pairing & direct sync HTTP listener.
pub struct DeviceSyncServerHandle {
    addr: SocketAddr,
    cancel: CancellationToken,
    task: JoinHandle<()>,
}

impl DeviceSyncServerHandle {
    /// Starts the LAN sync listener on `0.0.0.0:<port>` (or port `0` for ephemeral testing).
    pub async fn start(
        engine: Arc<DeviceSyncEngine>,
        vault_bridge: Arc<dyn SyncVaultBridge>,
        port: u16,
    ) -> SamResult<Self> {
        let bind_addr = SocketAddr::from((Ipv4Addr::UNSPECIFIED, port));
        let listener = TcpListener::bind(bind_addr).await.map_err(|err| {
            SamError::network(format!("Failed starting LAN Device Sync listener on port {port}: {err}"))
        })?;
        let addr = listener.local_addr()?;
        let cancel = CancellationToken::new();
        let shutdown = cancel.clone();

        let router = Router::new()
            .route("/sam-sync/v1/pair/accept", post(handle_pair_accept))
            .route("/sam-sync/v1/exchange", post(handle_exchange))
            .with_state(SyncServerState {
                engine,
                vault_bridge,
            });

        let task = tokio::spawn(async move {
            let _ = axum::serve(
                listener,
                router.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .with_graceful_shutdown(async move {
                shutdown.cancelled().await;
            })
            .await;
        });

        Ok(Self { addr, cancel, task })
    }

    /// Returns the bound local socket address.
    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    /// Gracefully shuts down the LAN sync listener.
    pub async fn shutdown(self) {
        self.cancel.cancel();
        let _ = self.task.await;
    }
}

async fn handle_pair_accept(
    ConnectInfo(remote_addr): ConnectInfo<SocketAddr>,
    State(state): State<SyncServerState>,
    Json(req): Json<DevicePairAcceptRequest>,
) -> Result<Json<DevicePairAcceptResponse>, (StatusCode, String)> {
    let resp = state
        .engine
        .accept_lan_pairing(remote_addr.ip(), &req)
        .map_err(|err| (StatusCode::UNAUTHORIZED, err.message().to_owned()))?;
    state
        .vault_bridge
        .on_sync_event("paired", req.joiner_name.trim());
    Ok(Json(resp))
}

async fn handle_exchange(
    State(state): State<SyncServerState>,
    Json(frame): Json<EncryptedCompanionFrame>,
) -> Result<Json<EncryptedCompanionFrame>, (StatusCode, String)> {
    // Authenticated 128-bit session_id check: inform revoked peer immediately with HTTP 410 Gone
    // (works even if the host vault is currently locked).
    if let Some(revoked) = state.engine.find_revoked_by_session(frame.session_id) {
        let payload = PeerUnpairedNoticePayload {
            code: "peer_unpaired".to_owned(),
            session_id: revoked.session_id,
            disconnected_by: revoked.disconnected_by_name,
            disconnected_at_utc: revoked.disconnected_at_utc,
        };
        let body = serde_json::to_string(&payload).unwrap_or_else(|_| "peer_unpaired".to_owned());
        return Err((StatusCode::GONE, body));
    }
    let local_accounts = state
        .vault_bridge
        .load_accounts()
        .await
        .map_err(|err| (StatusCode::SERVICE_UNAVAILABLE, err.message().to_owned()))?;
    let (merged, modified, _stats, reply) =
        process_incoming_sync_frame(&state.engine, &frame, &local_accounts, "lan")
            .map_err(|err| (StatusCode::UNAUTHORIZED, err.message().to_owned()))?;
    if let Some(peer) = state
        .engine
        .list_peers()
        .into_iter()
        .find(|p| p.session_id == frame.session_id && p.peer_status == PeerConnectionStatus::DisconnectedByPeer)
    {
        let who = peer.disconnected_by_name.unwrap_or(peer.peer_name);
        state.vault_bridge.on_sync_event("disconnected_by_peer", &who);
        return Ok(Json(reply));
    }
    if modified {
        state
            .vault_bridge
            .save_accounts(merged)
            .await
            .map_err(|err| (StatusCode::INTERNAL_SERVER_ERROR, err.message().to_owned()))?;
        state.vault_bridge.on_sync_event("vault_updated", "lan");
    } else {
        state.vault_bridge.on_sync_event("synced", "lan");
    }
    Ok(Json(reply))
}
