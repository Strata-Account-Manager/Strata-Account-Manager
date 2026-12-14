//! Desktop-side Mobile Companion QR pairing and end-to-end encrypted command processor.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Initial MobileCompanionPairingServer with one-time PIN verification, replay protection, and E2E command dispatch.

use crate::error::{SamError, SamResult};
use crate::remote::companion_protocol::{
    CompanionCommand, CompanionResponse, EncryptedCompanionFrame, PairingHandshakeRequest,
    PairingHandshakeResponse, QrPairingPayload, decrypt_companion_frame,
    derive_companion_session_key, encrypt_companion_frame,
};
use crate::security::SecretString;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use chrono::{DateTime, Duration, Utc};
use rand::Rng;
use rand::rngs::OsRng;
use std::collections::HashMap;
use std::sync::Mutex;
use uuid::Uuid;
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::Zeroizing;

struct PendingOffer {
    desktop_secret: StaticSecret,
    one_time_pin: SecretString,
    expires_at_utc: DateTime<Utc>,
}

struct PairedSession {
    device_name: String,
    session_key: Zeroizing<[u8; 32]>,
    last_rx_sequence: u64,
    next_tx_sequence: u64,
}

/// Manages QR pairing offers and end-to-end encrypted sessions for mobile companions.
pub struct MobileCompanionPairingServer {
    desktop_label: String,
    desktop_endpoint: String,
    pending_offers: Mutex<HashMap<Uuid, PendingOffer>>,
    paired_sessions: Mutex<HashMap<Uuid, PairedSession>>,
}

impl MobileCompanionPairingServer {
    /// Creates a new desktop pairing server advertising `desktop_endpoint`.
    pub fn new(desktop_label: impl Into<String>, desktop_endpoint: impl Into<String>) -> Self {
        Self {
            desktop_label: desktop_label.into(),
            desktop_endpoint: desktop_endpoint.into(),
            pending_offers: Mutex::new(HashMap::new()),
            paired_sessions: Mutex::new(HashMap::new()),
        }
    }

    /// Generates a new one-time QR pairing payload valid for `ttl_seconds`.
    pub fn create_pairing_offer(&self, ttl_seconds: i64) -> SamResult<QrPairingPayload> {
        let offer_id = Uuid::new_v4();
        let desktop_secret = StaticSecret::random_from_rng(OsRng);
        let desktop_public = PublicKey::from(&desktop_secret);
        let pin_num: u32 = OsRng.gen_range(100_000..1_000_000);
        let pin_str = format!("{pin_num:06}");
        let expires_at_utc = Utc::now() + Duration::seconds(ttl_seconds.clamp(30, 600));

        let mut offers = self
            .pending_offers
            .lock()
            .map_err(|_| SamError::internal("Pending offers lock poisoned"))?;
        offers.insert(
            offer_id,
            PendingOffer {
                desktop_secret,
                one_time_pin: SecretString::new(pin_str.clone()),
                expires_at_utc,
            },
        );

        Ok(QrPairingPayload {
            version: 1,
            desktop_endpoint: self.desktop_endpoint.clone(),
            offer_id,
            desktop_public_key_b64: STANDARD.encode(desktop_public.as_bytes()),
            one_time_pin: pin_str,
            expires_at_utc,
        })
    }

    /// Completes a mobile pairing handshake, consuming the one-time offer atomically.
    pub fn accept_handshake(
        &self,
        req: &PairingHandshakeRequest,
    ) -> SamResult<PairingHandshakeResponse> {
        let offer = {
            let mut offers = self
                .pending_offers
                .lock()
                .map_err(|_| SamError::internal("Pending offers lock poisoned"))?;
            offers.remove(&req.offer_id).ok_or_else(|| {
                SamError::remote_unauthorized("Pairing offer is unknown or already consumed")
            })?
        };

        if Utc::now() > offer.expires_at_utc {
            return Err(SamError::remote_unauthorized("Pairing offer has expired"));
        }

        if !offer.one_time_pin.constant_time_eq_str(req.one_time_pin.trim()) {
            return Err(SamError::remote_unauthorized("Invalid one-time pairing PIN"));
        }

        let session_id = Uuid::new_v4();
        let session_key = derive_companion_session_key(
            &offer.desktop_secret,
            &req.mobile_public_key_b64,
            session_id,
        )?;

        let mut sessions = self
            .paired_sessions
            .lock()
            .map_err(|_| SamError::internal("Paired sessions lock poisoned"))?;
        sessions.insert(
            session_id,
            PairedSession {
                device_name: req.device_name.clone(),
                session_key,
                last_rx_sequence: 0,
                next_tx_sequence: 1,
            },
        );

        Ok(PairingHandshakeResponse {
            session_id,
            desktop_label: self.desktop_label.clone(),
        })
    }

    /// Lists currently paired mobile devices as `(session_id, device_name)`.
    pub fn list_paired_devices(&self) -> Vec<(Uuid, String)> {
        self.paired_sessions
            .lock()
            .map(|map| {
                map.iter()
                    .map(|(id, sess)| (*id, sess.device_name.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Revokes a paired mobile device immediately.
    pub fn revoke_device(&self, session_id: Uuid) -> bool {
        self.paired_sessions
            .lock()
            .map(|mut map| map.remove(&session_id).is_some())
            .unwrap_or(false)
    }

    /// Decrypts an incoming command frame (enforcing monotonic anti-replay sequence), invokes `handler`,
    /// and encrypts the resulting `CompanionResponse`.
    pub fn handle_encrypted_frame<F>(
        &self,
        frame: &EncryptedCompanionFrame,
        handler: F,
    ) -> SamResult<EncryptedCompanionFrame>
    where
        F: FnOnce(CompanionCommand) -> CompanionResponse,
    {
        let mut sessions = self
            .paired_sessions
            .lock()
            .map_err(|_| SamError::internal("Paired sessions lock poisoned"))?;
        let session = sessions.get_mut(&frame.session_id).ok_or_else(|| {
            SamError::remote_unauthorized("Unknown or revoked mobile companion session")
        })?;

        if frame.sequence <= session.last_rx_sequence {
            return Err(SamError::remote_unauthorized(
                "Rejected replayed or out-of-order companion frame sequence",
            ));
        }

        let cmd: CompanionCommand = decrypt_companion_frame(&session.session_key, frame)?;
        session.last_rx_sequence = frame.sequence;

        let response = handler(cmd);
        let tx_seq = session.next_tx_sequence;
        session.next_tx_sequence = session.next_tx_sequence.saturating_add(1);
        encrypt_companion_frame(&session.session_key, frame.session_id, tx_seq, &response)
    }
}
