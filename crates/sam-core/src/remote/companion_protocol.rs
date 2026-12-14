//! End-to-end encrypted wire protocol (`X25519` + `ChaCha20-Poly1305`) for Mobile Companion control.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Initial QrPairingPayload, handshake messages, command frames, and AEAD encryption helpers.

use crate::error::{SamError, SamResult};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Nonce};
use chrono::{DateTime, Utc};
use rand::RngCore;
use rand::rngs::OsRng;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::Zeroizing;

/// QR code payload displayed by the desktop app to pair a mobile companion over LAN/VPN.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QrPairingPayload {
    /// Protocol version (`1`).
    pub version: u8,
    /// Desktop LAN/Tailscale host and port (`192.168.1.10:7964`).
    pub desktop_endpoint: String,
    /// One-time pairing offer identifier.
    pub offer_id: Uuid,
    /// Base64-encoded 32-byte X25519 desktop public key.
    pub desktop_public_key_b64: String,
    /// One-time 6-digit pairing PIN (displayed separately or embedded in QR).
    pub one_time_pin: String,
    /// Expiration timestamp for this pairing offer.
    pub expires_at_utc: DateTime<Utc>,
}

/// Handshake request sent by the mobile companion to complete pairing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingHandshakeRequest {
    /// Pairing offer identifier from the scanned QR code.
    pub offer_id: Uuid,
    /// Human-readable mobile device label (for example, `Pixel 9 Pro`).
    pub device_name: String,
    /// Base64-encoded 32-byte X25519 mobile public key.
    pub mobile_public_key_b64: String,
    /// One-time 6-digit PIN read from the desktop pairing prompt.
    pub one_time_pin: String,
}

/// Handshake acknowledgment returned by the desktop pairing server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingHandshakeResponse {
    /// Assigned session identifier bound into every AEAD frame's AAD.
    pub session_id: Uuid,
    /// Desktop display label.
    pub desktop_label: String,
}

/// Plaintext command sent from a paired mobile companion to desktop `SAM`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CompanionCommand {
    /// Request the current summary list of accounts.
    ListAccounts,
    /// Request launching a specific account into `place_id`.
    LaunchAccount {
        /// Target account identifier.
        account_id: Uuid,
        /// Target Roblox place ID.
        place_id: u64,
        /// Optional JobId.
        job_id: Option<String>,
    },
    /// Query active desktop session count and network guard status.
    GetStatus,
}

/// Plaintext response returned from desktop `SAM` to the mobile companion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CompanionResponse {
    /// Summary list of account usernames and statuses.
    Accounts {
        /// Account labels (`username` + status string).
        items: Vec<(Uuid, String, String)>,
    },
    /// Confirmation that a launch command was accepted.
    LaunchAccepted {
        /// Launched account identifier.
        account_id: Uuid,
        /// Target place identifier.
        place_id: u64,
    },
    /// Desktop runtime status snapshot.
    Status {
        /// Number of running Roblox client sessions.
        running_sessions: usize,
        /// Active desktop platform name.
        platform: String,
    },
    /// Structured error returned inside the encrypted channel.
    Error {
        /// Redacted English diagnostic message.
        message: String,
    },
}

/// Authenticated encrypted wire frame exchanged after pairing completes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EncryptedCompanionFrame {
    /// Paired session identifier (also authenticated as AEAD AAD).
    pub session_id: Uuid,
    /// Monotonic anti-replay sequence number.
    pub sequence: u64,
    /// Base64-encoded 12-byte random nonce.
    pub nonce_b64: String,
    /// Base64-encoded `ChaCha20-Poly1305` ciphertext + 16-byte tag.
    pub ciphertext_b64: String,
}

/// Derives a 32-byte symmetric session key from X25519 ECDH + BLAKE3 domain separation.
pub fn derive_companion_session_key(
    local_secret: &StaticSecret,
    remote_public_b64: &str,
    session_id: Uuid,
) -> SamResult<Zeroizing<[u8; 32]>> {
    let raw_pub = STANDARD
        .decode(remote_public_b64.trim())
        .map_err(|err| SamError::crypto(format!("Invalid Base64 X25519 public key: {err}")))?;
    let pub_arr: [u8; 32] = raw_pub
        .try_into()
        .map_err(|_| SamError::crypto("X25519 public key must be exactly 32 bytes"))?;
    let shared = local_secret.diffie_hellman(&PublicKey::from(pub_arr));

    let mut hasher = blake3::Hasher::new();
    hasher.update(b"SAM-COMPANION-E2E-V1");
    hasher.update(session_id.as_bytes());
    hasher.update(shared.as_bytes());
    let derived = *hasher.finalize().as_bytes();
    Ok(Zeroizing::new(derived))
}

/// Encrypts any JSON-serializable message into an `EncryptedCompanionFrame`.
pub fn encrypt_companion_frame<T: Serialize>(
    session_key: &[u8; 32],
    session_id: Uuid,
    sequence: u64,
    payload: &T,
) -> SamResult<EncryptedCompanionFrame> {
    let plaintext = serde_json::to_vec(payload)
        .map_err(|err| SamError::internal(format!("Failed serializing companion payload: {err}")))?;
    let cipher = ChaCha20Poly1305::new_from_slice(session_key)
        .map_err(|err| SamError::crypto(format!("Failed initializing ChaCha20Poly1305: {err}")))?;
    let mut nonce_bytes = [0u8; 12];
    OsRng.fill_bytes(&mut nonce_bytes);
    let aad = build_frame_aad(session_id, sequence);

    let ciphertext = cipher
        .encrypt(
            Nonce::from_slice(&nonce_bytes),
            Payload {
                msg: &plaintext,
                aad: &aad,
            },
        )
        .map_err(|_| SamError::crypto("Failed encrypting companion frame"))?;

    Ok(EncryptedCompanionFrame {
        session_id,
        sequence,
        nonce_b64: STANDARD.encode(nonce_bytes),
        ciphertext_b64: STANDARD.encode(ciphertext),
    })
}

/// Decrypts and authenticates an `EncryptedCompanionFrame` into `T`.
pub fn decrypt_companion_frame<T: for<'de> Deserialize<'de>>(
    session_key: &[u8; 32],
    frame: &EncryptedCompanionFrame,
) -> SamResult<T> {
    let nonce_vec = STANDARD
        .decode(&frame.nonce_b64)
        .map_err(|err| SamError::crypto(format!("Invalid companion nonce Base64: {err}")))?;
    if nonce_vec.len() != 12 {
        return Err(SamError::crypto("Companion AEAD nonce must be 12 bytes"));
    }
    let ciphertext = STANDARD
        .decode(&frame.ciphertext_b64)
        .map_err(|err| SamError::crypto(format!("Invalid companion ciphertext Base64: {err}")))?;
    let cipher = ChaCha20Poly1305::new_from_slice(session_key)
        .map_err(|err| SamError::crypto(format!("Failed initializing ChaCha20Poly1305: {err}")))?;
    let aad = build_frame_aad(frame.session_id, frame.sequence);

    let plaintext = cipher
        .decrypt(
            Nonce::from_slice(&nonce_vec),
            Payload {
                msg: &ciphertext,
                aad: &aad,
            },
        )
        .map_err(|_| {
            SamError::remote_unauthorized(
                "Companion frame authentication failed (invalid key, sequence, or tampered payload)",
            )
        })?;

    serde_json::from_slice(&plaintext)
        .map_err(|err| SamError::invalid_input(format!("Invalid decrypted companion JSON: {err}")))
}

fn build_frame_aad(session_id: Uuid, sequence: u64) -> [u8; 24] {
    let mut aad = [0u8; 24];
    aad[..16].copy_from_slice(session_id.as_bytes());
    aad[16..24].copy_from_slice(&sequence.to_le_bytes());
    aad
}
