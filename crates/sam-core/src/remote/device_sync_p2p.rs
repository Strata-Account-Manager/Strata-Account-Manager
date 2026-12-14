//! Tailscale-style P2P QUIC MagicSock + UDP Hole Punching + DERP Relay transport powered by `iroh`.
//!
//! Security & performance design:
//! - Persistent Ed25519 identity isolated in `SAMData/device_sync_node.key` (zeroized in memory).
//! - TLS 1.3 (`ring`) mutual authentication via cryptographic `EndpointId`.
//! - Strict peer allowlist gate: rejects any unknown or unpaired `EndpointId` before opening a stream.
//! - Double-layer E2E: application payloads remain encrypted with the pairing `ChaCha20-Poly1305` key.
//! - Warm QUIC connection pool + Zstd frame compression + hard 8 MiB anti-DoS frame cap.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-14): Align module doc with `tls-ring` TLS 1.3 transport feature.
//! - 1.0.0 (2026-12-14): Initial IrohP2pSyncNode with strict EndpointId allowlist, warm QUIC pooling, Zstd compression, and live P2P sync test.

use crate::error::{SamError, SamResult};
use crate::remote::companion_protocol::EncryptedCompanionFrame;
use crate::remote::device_sync_engine::DeviceSyncEngine;
use crate::remote::device_sync_exchange::process_incoming_sync_frame;
use crate::remote::device_sync_server::SyncVaultBridge;
use iroh::endpoint::{Connection, VarInt, presets};
use iroh::{Endpoint, EndpointId, SecretKey};
use rand::RngCore;
use rand::rngs::OsRng;
use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::RwLock;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use zeroize::Zeroizing;

/// Exclusive ALPN protocol identifier negotiated over QUIC TLS 1.3 for SAM Multi-Device Sync.
pub const SAM_SYNC_ALPN: &[u8] = b"sam/device-sync/2";

/// Hard upper bound on any single compressed or decompressed sync frame (8 MiB) to prevent OOM DoS.
const MAX_SYNC_FRAME_BYTES: usize = 8 * 1024 * 1024;
const P2P_CONNECT_TIMEOUT: Duration = Duration::from_secs(12);
const P2P_STREAM_TIMEOUT: Duration = Duration::from_secs(15);

/// Running persistent `iroh` P2P endpoint with warm QUIC connection pooling and strict peer allowlisting.
pub struct IrohP2pSyncNode {
    endpoint: Endpoint,
    endpoint_id_str: String,
    warm_conns: Arc<RwLock<HashMap<String, Connection>>>,
    cancel: CancellationToken,
    accept_task: JoinHandle<()>,
}

impl IrohP2pSyncNode {
    /// Starts a persistent P2P QUIC node (UDP hole-punching + UPnP portmapping + DERP relay fallback).
    pub async fn start(
        data_dir: &Path,
        engine: Arc<DeviceSyncEngine>,
        vault_bridge: Arc<dyn SyncVaultBridge>,
    ) -> SamResult<Self> {
        let secret_key = load_or_create_node_key(data_dir)?;
        let endpoint = Endpoint::builder(presets::N0)
            .secret_key(secret_key)
            .alpns(vec![SAM_SYNC_ALPN.to_vec()])
            .bind()
            .await
            .map_err(|err| SamError::network(format!("Failed starting P2P QUIC sync node: {err}")))?;

        let endpoint_id_str = endpoint.id().to_string();
        engine.set_local_iroh_id(endpoint_id_str.clone());

        let warm_conns: Arc<RwLock<HashMap<String, Connection>>> = Arc::new(RwLock::new(HashMap::new()));
        let cancel = CancellationToken::new();
        let accept_task = spawn_accept_loop(
            endpoint.clone(),
            engine,
            vault_bridge,
            Arc::clone(&warm_conns),
            cancel.clone(),
        );
        Ok(Self { endpoint, endpoint_id_str, warm_conns, cancel, accept_task })
    }

    /// Returns this device's persistent public `EndpointId` (safe to share during LAN pairing).
    pub fn endpoint_id(&self) -> &str {
        &self.endpoint_id_str
    }

    /// Sends an encrypted sync frame over a warm (or freshly hole-punched/DERP) QUIC stream
    /// and returns the peer's encrypted reply frame.
    pub async fn exchange_with_peer(
        &self,
        peer_iroh_id: &str,
        frame: &EncryptedCompanionFrame,
    ) -> SamResult<EncryptedCompanionFrame> {
        let encoded = encode_compressed_frame(frame)?;
        // Fast path: reuse warm QUIC connection if still healthy (0 handshake latency).
        let cached = self.warm_conns.read().await.get(peer_iroh_id).cloned();
        if let Some(conn) = cached
            && conn.close_reason().is_none()
            && let Ok(reply) = run_bi_exchange(&conn, &encoded).await
        {
            return Ok(reply);
        }

        // Fresh dial: QUIC + STUN UDP Hole Punching + automatic DERP Relay fallback.
        let target_id = EndpointId::from_str(peer_iroh_id.trim())
            .map_err(|err| SamError::invalid_input(format!("Invalid peer P2P EndpointId: {err}")))?;
        let conn = tokio::time::timeout(
            P2P_CONNECT_TIMEOUT,
            self.endpoint.connect(target_id, SAM_SYNC_ALPN),
        )
        .await
        .map_err(|_| SamError::network("P2P QUIC connect timed out (peer offline or unreachable)"))?
        .map_err(|err| SamError::network(format!("P2P QUIC dial failed: {err}")))?;

        let reply = run_bi_exchange(&conn, &encoded).await?;
        self.warm_conns.write().await.insert(peer_iroh_id.to_owned(), conn);
        Ok(reply)
    }

    /// Immediately closes and evicts any warm QUIC connection for an unpaired peer.
    pub async fn disconnect_peer(&self, peer_iroh_id: &str) {
        if let Some(conn) = self.warm_conns.write().await.remove(peer_iroh_id) {
            conn.close(VarInt::from_u32(403), b"unpaired");
        }
    }

    /// Immediately closes all active warm QUIC connections (called on Unpair All).
    pub async fn disconnect_all_peers(&self) {
        let drained: Vec<Connection> = self.warm_conns.write().await.drain().map(|(_, c)| c).collect();
        for conn in drained {
            conn.close(VarInt::from_u32(403), b"unpaired_all");
        }
    }

    /// Gracefully shuts down the P2P QUIC endpoint and accept loop.
    pub async fn shutdown(&self) {
        self.cancel.cancel();
        self.disconnect_all_peers().await;
        self.endpoint.close().await;
        self.accept_task.abort();
    }
}

fn spawn_accept_loop(
    endpoint: Endpoint,
    engine: Arc<DeviceSyncEngine>,
    vault_bridge: Arc<dyn SyncVaultBridge>,
    warm_conns: Arc<RwLock<HashMap<String, Connection>>>,
    cancel: CancellationToken,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            let incoming = tokio::select! {
                _ = cancel.cancelled() => break,
                inc = endpoint.accept() => match inc {
                    Some(i) => i,
                    None => break,
                }
            };
            let eng = Arc::clone(&engine);
            let bridge = Arc::clone(&vault_bridge);
            let cache = Arc::clone(&warm_conns);
            tokio::spawn(async move {
                let Ok(conn) = incoming.await else { return };
                let remote_id = conn.remote_id().to_string();
                // Strict allowlist gate: reject unknown or unpaired EndpointIds before accepting any stream.
                if !eng.is_paired_iroh_peer(&remote_id) {
                    conn.close(VarInt::from_u32(403), b"unpaired_peer");
                    return;
                }
                cache.write().await.insert(remote_id.clone(), conn.clone());
                handle_peer_connection(conn, remote_id, eng, bridge).await;
            });
        }
    })
}

async fn handle_peer_connection(
    conn: Connection,
    remote_id: String,
    engine: Arc<DeviceSyncEngine>,
    vault_bridge: Arc<dyn SyncVaultBridge>,
) {
    while let Ok((mut send, mut recv)) = conn.accept_bi().await {
        if !engine.is_paired_iroh_peer(&remote_id) {
            conn.close(VarInt::from_u32(403), b"unpaired_peer");
            return;
        }
        let Ok(Ok(raw)) = tokio::time::timeout(P2P_STREAM_TIMEOUT, recv.read_to_end(MAX_SYNC_FRAME_BYTES)).await else {
            break;
        };
        let Ok(frame) = decode_compressed_frame(&raw) else { continue };
        if !engine.verify_session_matches_iroh_id(frame.session_id, &remote_id) {
            conn.close(VarInt::from_u32(403), b"session_peer_mismatch");
            return;
        }
        let Ok(local_accounts) = vault_bridge.load_accounts().await else { continue };
        let Ok((merged, modified, _stats, reply)) =
            process_incoming_sync_frame(&engine, &frame, &local_accounts, "p2p")
        else {
            continue;
        };
        if modified && vault_bridge.save_accounts(merged).await.is_err() {
            continue;
        }
        if let Ok(reply_bytes) = encode_compressed_frame(&reply) {
            let _ = send.write_all(&reply_bytes).await;
            let _ = send.finish();
        }
    }
}

async fn run_bi_exchange(conn: &Connection, encoded_req: &[u8]) -> SamResult<EncryptedCompanionFrame> {
    let (mut send, mut recv) = tokio::time::timeout(P2P_STREAM_TIMEOUT, conn.open_bi())
        .await
        .map_err(|_| SamError::network("Timed out opening P2P QUIC stream"))?
        .map_err(|err| SamError::network(format!("Failed opening P2P QUIC stream: {err}")))?;
    send.write_all(encoded_req)
        .await
        .map_err(|err| SamError::network(format!("Failed writing P2P sync frame: {err}")))?;
    send.finish()
        .map_err(|err| SamError::network(format!("Failed finishing P2P send stream: {err}")))?;
    let reply_raw = tokio::time::timeout(P2P_STREAM_TIMEOUT, recv.read_to_end(MAX_SYNC_FRAME_BYTES))
        .await
        .map_err(|_| SamError::network("Timed out waiting for P2P peer reply"))?
        .map_err(|err| SamError::network(format!("Failed reading P2P peer reply: {err}")))?;
    decode_compressed_frame(&reply_raw)
}

fn encode_compressed_frame(frame: &EncryptedCompanionFrame) -> SamResult<Vec<u8>> {
    let json = serde_json::to_vec(frame)
        .map_err(|err| SamError::internal(format!("Failed serializing sync frame: {err}")))?;
    zstd::bulk::compress(&json, 3)
        .map_err(|err| SamError::internal(format!("Failed compressing sync frame: {err}")))
}

fn decode_compressed_frame(compressed: &[u8]) -> SamResult<EncryptedCompanionFrame> {
    let plain = zstd::bulk::decompress(compressed, MAX_SYNC_FRAME_BYTES)
        .map_err(|err| SamError::invalid_input(format!("Invalid compressed P2P sync frame: {err}")))?;
    serde_json::from_slice(&plain)
        .map_err(|err| SamError::invalid_input(format!("Invalid P2P sync frame JSON: {err}")))
}

fn load_or_create_node_key(data_dir: &Path) -> SamResult<SecretKey> {
    let key_path = data_dir.join("device_sync_node.key");
    if key_path.is_file()
        && let Ok(bytes) = std::fs::read(&key_path)
        && bytes.len() == 32
    {
        let mut arr = Zeroizing::new([0u8; 32]);
        arr.copy_from_slice(&bytes);
        return Ok(SecretKey::from_bytes(&arr));
    }
    std::fs::create_dir_all(data_dir)?;
    let mut raw = Zeroizing::new([0u8; 32]);
    OsRng.fill_bytes(raw.as_mut());
    let tmp = key_path.with_extension("key.tmp");
    let mut file = std::fs::File::create(&tmp)?;
    file.write_all(raw.as_ref())?;
    file.sync_all()?;
    drop(file);
    if key_path.exists() {
        std::fs::remove_file(&key_path)?;
    }
    std::fs::rename(&tmp, &key_path)?;
    Ok(SecretKey::from_bytes(&raw))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;
    use uuid::Uuid;

    #[test]
    fn persists_node_identity_key_and_roundtrips_zstd_sync_frame() {
        let dir = tempdir().expect("temp dir");
        let k1 = load_or_create_node_key(dir.path()).expect("create key");
        let k2 = load_or_create_node_key(dir.path()).expect("reload key");
        assert_eq!(k1.public(), k2.public());

        let sample = EncryptedCompanionFrame {
            session_id: Uuid::new_v4(),
            sequence: 7,
            nonce_b64: "AAAAAAAAAAAAAAAA".to_owned(),
            ciphertext_b64: "QUJDREVGR0hJSktMTU5PUFFSU1RVVldYWVo=".repeat(40),
        };
        let compressed = encode_compressed_frame(&sample).expect("compress");
        assert!(compressed.len() < sample.ciphertext_b64.len());
        let decoded = decode_compressed_frame(&compressed).expect("decompress");
        assert_eq!(decoded, sample);
    }
}
