//! Local loopback HTTP API server, Mobile Companion pairing, and Multi-Device E2E Sync.
//!
//! @version 1.0.8
//! Changelog:
//! - 1.0.8 (2026-12-15): Re-export record_freshness from device_sync_merge for Debug Lab round-trip invariants.
//! - 1.0.7 (2026-12-15): Export device_sync_revocation, PeerConnectionStatus, PeerUnpairedNoticePayload, RevokedPeerNotice, and UnpairPreparation.
//! - 1.0.6 (2026-12-14): Re-export `SAM_PAIR_ALPN`, `extract_lan_ip`, and `is_same_lan_subnet`.
//! - 1.0.5 (2026-12-14): Wire and re-export `device_sync_p2p` (`IrohP2pSyncNode`, `SAM_SYNC_ALPN`) for Tailscale-style P2P QUIC + DERP cross-network sync.
//! - 1.0.4 (2026-12-14): Re-export `DeviceSyncClient` from `device_sync_transport`.
//! - 1.0.3 (2026-12-14): Wire and re-export `device_sync_transport` module.
//! - 1.0.2 (2026-12-14): Wire and re-export `device_sync_lan` module.
//! - 1.0.1 (2026-12-14): Re-export DeviceSyncEngine, VaultSyncMerger, dual-transport LAN/E2E-Relay sync exchange, and DeviceSyncServerHandle.
//! - 1.0.0 (2026-12-13): Re-export LocalLoopbackApiServer, LoopbackApiConfig, and MobileCompanionPairingServer.

mod companion_protocol;
mod companion_server;
mod device_sync_engine;
mod device_sync_exchange;
mod device_sync_lan;
mod device_sync_merge;
mod device_sync_models;
mod device_sync_p2p;
mod device_sync_revocation;
mod device_sync_server;
mod device_sync_transport;
mod loopback_api;
mod loopback_config;

pub use companion_protocol::{
    CompanionCommand, CompanionResponse, EncryptedCompanionFrame, PairingHandshakeRequest,
    PairingHandshakeResponse, QrPairingPayload, decrypt_companion_frame,
    derive_companion_session_key, encrypt_companion_frame,
};
pub use companion_server::MobileCompanionPairingServer;
pub use device_sync_engine::DeviceSyncEngine;
pub use device_sync_exchange::{
    apply_peer_reply_frame, build_encrypted_sync_frame, process_incoming_sync_frame,
};
pub use device_sync_lan::{
    DevicePairAcceptRequest, DevicePairAcceptResponse, DevicePairingOffer, detect_lan_ip,
    extract_lan_ip, is_lan_endpoint, is_lan_ip, is_same_lan_subnet,
};
pub use device_sync_merge::{SyncMergeStats, VaultSyncMergeResult, VaultSyncMerger, record_freshness};
pub use device_sync_models::{
    DeviceIdentity, DeviceKind, DeviceSyncConfig, PairedPeerRecord, PairedPeerView,
    PeerConnectionStatus, PeerUnpairedNoticePayload, RevokedPeerNotice, SyncMode,
    VaultSyncSnapshot,
};
pub use device_sync_p2p::{IrohP2pSyncNode, SAM_PAIR_ALPN, SAM_SYNC_ALPN};
pub use device_sync_revocation::{
    UnpairPreparation, encode_revoked_quic_reason, parse_revoked_quic_reason,
};
pub use device_sync_server::{DeviceSyncServerHandle, SyncVaultBridge};
pub use device_sync_transport::{
    DeviceSyncClient, SyncPeerOutcome, join_pairing_over_lan, sync_with_peer_dual_transport,
};
pub use loopback_api::{
    LocalLoopbackApiServer, LoopbackAccountSummary, LoopbackApiState, LoopbackLaunchRequest,
    UpdateDescriptionRequest,
};
pub use loopback_config::{LoopbackApiConfig, LoopbackApiPermissions, LoopbackRequestGuard};
