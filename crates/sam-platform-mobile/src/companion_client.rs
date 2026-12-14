//! End-to-end encrypted Mobile Companion client (`X25519` + `ChaCha20-Poly1305`) for controlling desktop `SAM`.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Initial MobileCompanionClient with QR pairing handshake and encrypted command framing.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use rand::rngs::OsRng;
use sam_core::error::{SamError, SamResult};
use sam_core::remote::{
    CompanionCommand, CompanionResponse, EncryptedCompanionFrame, PairingHandshakeRequest,
    PairingHandshakeResponse, QrPairingPayload, decrypt_companion_frame,
    derive_companion_session_key, encrypt_companion_frame,
};
use std::sync::atomic::{AtomicU64, Ordering};
use uuid::Uuid;
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::Zeroizing;

/// Unpaired handshake state holding the mobile ephemeral X25519 secret until the server replies.
pub struct PendingMobileHandshake {
    mobile_secret: StaticSecret,
    desktop_public_key_b64: String,
    desktop_endpoint: String,
    request: PairingHandshakeRequest,
}

impl PendingMobileHandshake {
    /// Returns the handshake request payload to transmit to the desktop pairing endpoint.
    pub fn request(&self) -> &PairingHandshakeRequest {
        &self.request
    }

    /// Finalizes pairing after receiving `response` from `MobileCompanionPairingServer`.
    pub fn finish(self, response: &PairingHandshakeResponse) -> SamResult<MobileCompanionClient> {
        let session_key = derive_companion_session_key(
            &self.mobile_secret,
            &self.desktop_public_key_b64,
            response.session_id,
        )?;
        Ok(MobileCompanionClient {
            session_id: response.session_id,
            desktop_endpoint: self.desktop_endpoint,
            desktop_label: response.desktop_label.clone(),
            session_key,
            next_tx_sequence: AtomicU64::new(1),
            last_rx_sequence: AtomicU64::new(0),
        })
    }
}

/// Active paired mobile companion client communicating over end-to-end encrypted frames.
pub struct MobileCompanionClient {
    session_id: Uuid,
    desktop_endpoint: String,
    desktop_label: String,
    session_key: Zeroizing<[u8; 32]>,
    next_tx_sequence: AtomicU64,
    last_rx_sequence: AtomicU64,
}

impl MobileCompanionClient {
    /// Initiates a QR pairing handshake using a scanned `QrPairingPayload`.
    pub fn begin_pairing(
        qr: &QrPairingPayload,
        device_name: impl Into<String>,
    ) -> PendingMobileHandshake {
        let mobile_secret = StaticSecret::random_from_rng(OsRng);
        let mobile_public = PublicKey::from(&mobile_secret);
        let request = PairingHandshakeRequest {
            offer_id: qr.offer_id,
            device_name: device_name.into(),
            mobile_public_key_b64: STANDARD.encode(mobile_public.as_bytes()),
            one_time_pin: qr.one_time_pin.clone(),
        };
        PendingMobileHandshake {
            mobile_secret,
            desktop_public_key_b64: qr.desktop_public_key_b64.clone(),
            desktop_endpoint: qr.desktop_endpoint.clone(),
            request,
        }
    }

    /// Returns the paired session identifier.
    pub const fn session_id(&self) -> Uuid {
        self.session_id
    }

    /// Returns the paired desktop endpoint address.
    pub fn desktop_endpoint(&self) -> &str {
        &self.desktop_endpoint
    }

    /// Returns the paired desktop human-readable label.
    pub fn desktop_label(&self) -> &str {
        &self.desktop_label
    }

    /// Encrypts a `CompanionCommand` with a strictly increasing sequence number.
    pub fn encrypt_command(&self, command: &CompanionCommand) -> SamResult<EncryptedCompanionFrame> {
        let seq = self.next_tx_sequence.fetch_add(1, Ordering::SeqCst);
        encrypt_companion_frame(&self.session_key, self.session_id, seq, command)
    }

    /// Decrypts and validates a `CompanionResponse` frame returned by the desktop server.
    pub fn decrypt_response(&self, frame: &EncryptedCompanionFrame) -> SamResult<CompanionResponse> {
        if frame.session_id != self.session_id {
            return Err(SamError::remote_unauthorized(
                "Companion response session_id mismatch",
            ));
        }
        let prev = self.last_rx_sequence.load(Ordering::SeqCst);
        if frame.sequence <= prev {
            return Err(SamError::remote_unauthorized(
                "Rejected replayed companion response frame",
            ));
        }
        let response: CompanionResponse = decrypt_companion_frame(&self.session_key, frame)?;
        self.last_rx_sequence.store(frame.sequence, Ordering::SeqCst);
        Ok(response)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_core::remote::MobileCompanionPairingServer;

    #[test]
    fn pairs_with_desktop_server_executes_encrypted_launch_and_blocks_replay()
    -> Result<(), Box<dyn std::error::Error>> {
        let server = MobileCompanionPairingServer::new("Shiroz-PC", "192.168.1.25:7964");
        let qr = server.create_pairing_offer(120)?;

        let pending = MobileCompanionClient::begin_pairing(&qr, "Pixel 9 Pro");
        let handshake_ack = server.accept_handshake(pending.request())?;
        let client = pending.finish(&handshake_ack)?;

        assert_eq!(client.desktop_label(), "Shiroz-PC");
        assert_eq!(server.list_paired_devices().len(), 1);

        // Encrypt LaunchAccount command on Mobile -> decrypt & dispatch on Desktop -> decrypt reply on Mobile.
        let target_acc = Uuid::new_v4();
        let req_frame = client.encrypt_command(&CompanionCommand::LaunchAccount {
            account_id: target_acc,
            place_id: 2753915549,
            job_id: None,
        })?;
        // Ciphertext must not contain plaintext place_id string.
        assert!(!req_frame.ciphertext_b64.contains("2753915549"));

        let resp_frame = server.handle_encrypted_frame(&req_frame, |cmd| match cmd {
            CompanionCommand::LaunchAccount {
                account_id,
                place_id,
                ..
            } => CompanionResponse::LaunchAccepted {
                account_id,
                place_id,
            },
            _ => CompanionResponse::Error {
                message: "Unexpected command".to_owned(),
            },
        })?;

        let decoded = client.decrypt_response(&resp_frame)?;
        assert_eq!(
            decoded,
            CompanionResponse::LaunchAccepted {
                account_id: target_acc,
                place_id: 2753915549,
            }
        );

        // Replaying the exact same encrypted request frame MUST be rejected!
        let replay = server.handle_encrypted_frame(&req_frame, |_| CompanionResponse::Status {
            running_sessions: 0,
            platform: "windows".to_owned(),
        });
        assert!(replay.is_err());

        // Second fresh command (GetStatus) succeeds with sequence 2.
        let status_frame = client.encrypt_command(&CompanionCommand::GetStatus)?;
        let status_resp_frame = server.handle_encrypted_frame(&status_frame, |_| {
            CompanionResponse::Status {
                running_sessions: 3,
                platform: "windows".to_owned(),
            }
        })?;
        let status_decoded = client.decrypt_response(&status_resp_frame)?;
        assert_eq!(
            status_decoded,
            CompanionResponse::Status {
                running_sessions: 3,
                platform: "windows".to_owned(),
            }
        );
        Ok(())
    }
}
