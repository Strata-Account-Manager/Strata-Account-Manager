//! Local loopback HTTP API server and end-to-end encrypted Mobile Companion pairing server.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Re-export LocalLoopbackApiServer, LoopbackApiConfig, and MobileCompanionPairingServer.

mod companion_protocol;
mod companion_server;
mod loopback_api;
mod loopback_config;

pub use companion_protocol::{
    CompanionCommand, CompanionResponse, EncryptedCompanionFrame, PairingHandshakeRequest,
    PairingHandshakeResponse, QrPairingPayload, decrypt_companion_frame,
    derive_companion_session_key, encrypt_companion_frame,
};
pub use companion_server::MobileCompanionPairingServer;
pub use loopback_api::{
    LocalLoopbackApiServer, LoopbackAccountSummary, LoopbackApiState, LoopbackLaunchRequest,
    UpdateDescriptionRequest,
};
pub use loopback_config::{LoopbackApiConfig, LoopbackApiPermissions, LoopbackRequestGuard};
