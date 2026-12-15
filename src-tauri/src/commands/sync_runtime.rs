//! Background auto-sync runtime loop, LAN listener + Iroh P2P QUIC bootstrap, and vault bridge.
//!
//! @version 1.0.7
//! Changelog:
//! - 1.0.7 (2026-12-15): Record background peer sync failures cleanly to audit logs and Live Console without popping intrusive toast alerts.
//! - 1.0.6 (2026-12-15): Refresh PipelineSessionHooks whenever peer sync merges updated accounts so synced HBA P-256 keys sign requests immediately.
//! - 1.0.5 (2026-12-15): Populate peer_disconnected: false on error SyncPeerOutcome fallback.
//! - 1.0.4 (2026-12-15): Reuse shared DeviceSyncClient, skip DisconnectedByPeer peers, emit disconnected_by_peer live events, and apply battery-friendly exponential offline backoff (15s -> 30s -> 60s).
//! - 1.0.3 (2026-12-14): Emit real-time Tauri events (`sam://sync-state-changed`, `sam://vault-updated`) on pairing/sync/offline errors, add `trigger_sync_signal` for instant event-driven pushes, and fast-retry (10s) offline peers until back online.
//! - 1.0.2 (2026-12-14): Add `DeviceSyncRuntimeHandles` hosting both `DeviceSyncServerHandle` and persistent `IrohP2pSyncNode` (Tailscale-style P2P QUIC + DERP) for zero-config cross-network sync.
//! - 1.0.1 (2026-12-14): Use `sam_core::remote::DeviceSyncClient` instead of direct `reqwest` crate reference.
//! - 1.0.0 (2026-12-14): Split TauriVaultSyncBridge, ensure_sync_listener_started, spawn_device_sync_runtime, and run_sync_cycle from `sync_commands.rs`.

use crate::state::SamAppState;
use sam_core::account::AccountRecord;
use sam_core::diagnostics::{AuditLevel, StructuredAuditLogger};
use sam_core::error::{SamError, SamResult};
use sam_core::remote::{
    DeviceSyncClient, DeviceSyncEngine, DeviceSyncServerHandle, IrohP2pSyncNode,
    PeerConnectionStatus, SyncMode, SyncPeerOutcome, SyncVaultBridge,
};
use sam_core::storage::{AtomicVaultStore, VaultRepository};
use serde::Serialize;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::RwLock;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

/// Payload emitted to frontend windows on `"sam://sync-state-changed"`.
#[derive(Debug, Clone, Serialize)]
pub struct SyncEventPayload {
    /// Event category (`paired`, `synced`, `vault_updated`, `mode_changed`, `unpaired`, `offline_error`).
    pub kind: String,
    /// Human-readable detail or peer name.
    pub detail: String,
    /// Optional offline / transport error message to show as a user notification.
    pub error: Option<String>,
}

/// Emits a `"sam://sync-state-changed"` event to all windows without failing on headless/test runtimes.
pub fn emit_sync_event(app: &AppHandle, kind: &str, detail: &str, error: Option<String>) {
    let _ = app.emit(
        "sam://sync-state-changed",
        SyncEventPayload { kind: kind.to_owned(), detail: detail.to_owned(), error },
    );
}

/// Encapsulates live multi-device sync runtime handles (LAN listener, Iroh P2P QUIC node, cancel token).
pub struct DeviceSyncRuntimeHandles {
    /// Active LAN pairing & direct sync HTTP listener.
    pub lan_server: RwLock<Option<DeviceSyncServerHandle>>,
    /// Active persistent Tailscale-style P2P QUIC node (UDP Hole Punching + DERP Relay).
    pub p2p_node: RwLock<Option<Arc<IrohP2pSyncNode>>>,
    /// Cooperative cancellation token for the background auto-sync loop.
    pub cancel: CancellationToken,
}

impl DeviceSyncRuntimeHandles {
    /// Creates an idle handle container initialized before background startup.
    pub fn new() -> Self {
        Self { lan_server: RwLock::new(None), p2p_node: RwLock::new(None), cancel: CancellationToken::new() }
    }
    /// Gracefully stops background auto-sync, the LAN listener, and the Iroh P2P QUIC endpoint.
    pub async fn shutdown(&self) {
        self.cancel.cancel();
        if let Some(p2p) = self.p2p_node.write().await.take() { p2p.shutdown().await; }
        if let Some(srv) = self.lan_server.write().await.take() { srv.shutdown().await; }
    }
}

impl Default for DeviceSyncRuntimeHandles {
    fn default() -> Self { Self::new() }
}

struct TauriVaultSyncBridge {
    app: AppHandle,
    vault: Arc<RwLock<Option<Arc<AtomicVaultStore>>>>,
    audit: Arc<StructuredAuditLogger>,
}

impl SyncVaultBridge for TauriVaultSyncBridge {
    fn load_accounts(&self) -> Pin<Box<dyn Future<Output = SamResult<Vec<AccountRecord>>> + Send + '_>> {
        Box::pin(async move {
            let store = self.vault.read().await.clone()
                .ok_or_else(|| SamError::vault_locked("Vault is locked on host device"))?;
            store.list().await
        })
    }

    fn save_accounts(&self, accounts: Vec<AccountRecord>) -> Pin<Box<dyn Future<Output = SamResult<()>> + Send + '_>> {
        Box::pin(async move {
            let store = self.vault.read().await.clone()
                .ok_or_else(|| SamError::vault_locked("Vault is locked on host device"))?;
            let count = accounts.len();
            if let Some(st) = self.app.try_state::<SamAppState>() { st.pipeline.session_hooks().sync_from_accounts(&accounts); }
            store.replace_all_atomic(accounts, true).await?;
            let _ = self.audit.log(AuditLevel::Info, "device_sync", &format!("Applied incoming peer sync ({count} account(s) in vault)"), None);
            let _ = self.app.emit("sam://vault-updated", count);
            Ok(())
        })
    }

    fn on_sync_event(&self, event_kind: &str, detail: &str) {
        emit_sync_event(&self.app, event_kind, detail, None);
        if event_kind == "vault_updated" {
            let _ = self.app.emit("sam://vault-updated", 1usize);
        }
    }
}

/// Starts the LAN sync listener (if not already running) and returns its bound TCP port.
pub async fn ensure_sync_listener_started(app: &AppHandle, state: &SamAppState) -> SamResult<u16> {
    let mut guard = state.sync_handles.lan_server.write().await;
    if let Some(existing) = guard.as_ref() {
        return Ok(existing.local_addr().port());
    }
    let cfg = state.device_sync.snapshot_config();
    let bridge = Arc::new(TauriVaultSyncBridge {
        app: app.clone(),
        vault: Arc::clone(&state.vault),
        audit: Arc::clone(&state.audit_logger),
    });
    let handle = match DeviceSyncServerHandle::start(Arc::clone(&state.device_sync), Arc::clone(&bridge) as Arc<dyn SyncVaultBridge>, cfg.listen_port).await {
        Ok(h) => h,
        Err(_) => DeviceSyncServerHandle::start(Arc::clone(&state.device_sync), bridge, 0).await?,
    };
    let bound_port = handle.local_addr().port();
    *guard = Some(handle);
    Ok(bound_port)
}

/// Triggers an immediate non-blocking push to all active paired peers after pairing, account mutations, or import/export.
pub fn trigger_sync_signal(app: AppHandle, state: &SamAppState, reason: &'static str) {
    let cfg = state.device_sync.snapshot_config();
    if !cfg.auto_sync_enabled || cfg.peers.is_empty() {
        return;
    }
    let engine = Arc::clone(&state.device_sync);
    let client = Arc::clone(&state.sync_client);
    let vault = Arc::clone(&state.vault);
    let handles = Arc::clone(&state.sync_handles);
    let audit = Arc::clone(&state.audit_logger);
    tauri::async_runtime::spawn(async move {
        let Some(store) = vault.read().await.clone() else { return };
        let p2p = handles.p2p_node.read().await.clone();
        if let Ok(outcomes) = run_sync_cycle(&engine, &store, &client, p2p.as_deref(), &audit, None).await {
            if outcomes.iter().any(|o| o.local_modified) {
                let _ = app.emit("sam://vault-updated", outcomes.len());
            }
            if let Some(disc) = outcomes.iter().find(|o| o.peer_disconnected) {
                emit_sync_event(&app, "disconnected_by_peer", &disc.peer_name, disc.error.clone());
            } else if let Some(failed) = outcomes.iter().find(|o| o.error.is_some()) {
                let err_msg = failed.error.clone().unwrap_or_else(|| "Peer offline".to_owned());
                let _ = audit.log(AuditLevel::Warn, "device_sync", &format!("Sync signal ({reason}) failed for '{}': {err_msg}", failed.peer_name), None);
                emit_sync_event(&app, "offline_error", &failed.peer_name, Some(format!("Sync error ({}): {err_msg}", failed.peer_name)));
            } else if !outcomes.is_empty() {
                emit_sync_event(&app, "synced", reason, None);
            }
        }
    });
}

/// Spawns the LAN sync listener, persistent Iroh P2P QUIC node, and background auto-sync loop on startup.
pub fn spawn_device_sync_runtime(app: AppHandle, state: &SamAppState) {
    let data_dir = state.data_dir.clone();
    let engine = Arc::clone(&state.device_sync);
    let client = Arc::clone(&state.sync_client);
    let vault = Arc::clone(&state.vault);
    let handles = Arc::clone(&state.sync_handles);
    let audit = Arc::clone(&state.audit_logger);

    tauri::async_runtime::spawn(async move {
        let cfg = engine.snapshot_config();
        let bridge: Arc<dyn SyncVaultBridge> = Arc::new(TauriVaultSyncBridge {
            app: app.clone(),
            vault: Arc::clone(&vault),
            audit: Arc::clone(&audit),
        });

        let lan_started = match DeviceSyncServerHandle::start(Arc::clone(&engine), Arc::clone(&bridge), cfg.listen_port).await {
            Ok(h) => Some(h),
            Err(_) => DeviceSyncServerHandle::start(Arc::clone(&engine), Arc::clone(&bridge), 0).await.ok(),
        };
        if let Some(handle) = lan_started {
            *handles.lan_server.write().await = Some(handle);
        }

        match IrohP2pSyncNode::start(&data_dir, Arc::clone(&engine), Arc::clone(&bridge)).await {
            Ok(node) => {
                let _ = audit.log(AuditLevel::Info, "device_sync", "Started P2P QUIC MagicSock + DERP cross-network sync node", None);
                *handles.p2p_node.write().await = Some(Arc::new(node));
                emit_sync_event(&app, "p2p_ready", "ready", None);
            }
            Err(err) => {
                let _ = audit.log(AuditLevel::Warn, "device_sync", &format!("P2P QUIC node unavailable: {}", err.message()), None);
            }
        }

        let mut offline_streak: u32 = 0;
        loop {
            let snap = engine.snapshot_config();
            let active_peers: Vec<_> = snap.peers.iter()
                .filter(|p| p.sync_mode != SyncMode::Paused && p.peer_status == PeerConnectionStatus::Active)
                .collect();
            let has_offline_retry = active_peers.iter().any(|p| p.last_sync_error.is_some());
            let base = snap.sync_interval_secs.clamp(10, 3600);
            let sleep_secs = if has_offline_retry {
                match offline_streak { 0 => 15, 1 => 30, _ => 60.max(base) }
            } else { offline_streak = 0; base };
            tokio::select! {
                _ = handles.cancel.cancelled() => break,
                _ = tokio::time::sleep(Duration::from_secs(sleep_secs)) => {}
            }
            let latest = engine.snapshot_config();
            if !latest.auto_sync_enabled || latest.peers.is_empty() { continue; }
            let Some(store) = vault.read().await.clone() else { continue };
            let p2p = handles.p2p_node.read().await.clone();
            if let Ok(outcomes) = run_sync_cycle(&engine, &store, &client, p2p.as_deref(), &audit, None).await {
                if outcomes.iter().any(|o| o.local_modified) {
                    let _ = app.emit("sam://vault-updated", outcomes.len());
                }
                if let Some(disc) = outcomes.iter().find(|o| o.peer_disconnected) {
                    emit_sync_event(&app, "disconnected_by_peer", &disc.peer_name, disc.error.clone());
                } else if let Some(failed) = outcomes.iter().find(|o| o.error.is_some()) {
                    if offline_streak == 0 || offline_streak.is_multiple_of(5) {
                        let msg = failed.error.as_deref().unwrap_or("Peer unreachable");
                        let _ = audit.log(AuditLevel::Warn, "device_sync", &format!("Background sync failed for '{}': {msg}", failed.peer_name), None);
                    }
                    offline_streak = offline_streak.saturating_add(1);
                } else if !outcomes.is_empty() {
                    offline_streak = 0;
                    emit_sync_event(&app, "synced", "background", None);
                }
            }
        }
    });
}

/// Runs one synchronization pass across one specific peer or all non-paused paired peers.
pub async fn run_sync_cycle(
    engine: &DeviceSyncEngine,
    store: &AtomicVaultStore,
    client: &DeviceSyncClient,
    p2p_node: Option<&IrohP2pSyncNode>,
    audit: &StructuredAuditLogger,
    target_session_id: Option<Uuid>,
) -> SamResult<Vec<SyncPeerOutcome>> {
    let cfg = engine.snapshot_config();
    let targets: Vec<(Uuid, String)> = cfg
        .peers
        .iter()
        .filter(|p| target_session_id.is_none_or(|id| id == p.session_id))
        .filter(|p| p.sync_mode != SyncMode::Paused && p.peer_status == PeerConnectionStatus::Active)
        .map(|p| (p.session_id, p.peer_name.clone()))
        .collect();

    let mut outcomes = Vec::new();
    for (sid, peer_name) in targets {
        let local_accounts = store.list().await?;
        match client.sync_with_peer(engine, p2p_node, sid, &local_accounts).await {
            Ok((merged, outcome)) => {
                if outcome.local_modified {
                    store.replace_all_atomic(merged, true).await?;
                }
                let _ = audit.log(
                    AuditLevel::Info,
                    "device_sync",
                    &format!(
                        "Synced with '{}' via {} (+{} added, ~{} updated, -{} removed, {} pushed)",
                        outcome.peer_name,
                        outcome.transport.to_uppercase(),
                        outcome.stats.added_locally,
                        outcome.stats.updated_locally,
                        outcome.stats.deleted_locally,
                        outcome.stats.pushed_to_peer
                    ),
                    None,
                );
                outcomes.push(outcome);
            }
            Err(err) => {
                outcomes.push(SyncPeerOutcome {
                    session_id: sid,
                    peer_name,
                    transport: "none".to_owned(),
                    local_modified: false,
                    stats: Default::default(),
                    error: Some(err.message().to_owned()),
                    peer_disconnected: false,
                });
            }
        }
    }
    Ok(outcomes)
}
