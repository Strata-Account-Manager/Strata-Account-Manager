//! DTO and server-side state models for the interactive 2FA Challenge Queue.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-15): Extract PendingChallengeEntry, PendingChallengeDto, and ChallengeReplayResultDto from challenge_commands.rs.

use sam_core::roblox_api::pipeline::{
    ChallengeKind, ChallengeMethodOption, InteractiveChallengeSignal, LiveChallengeSession,
};
use sam_core::tools::ToolOutcome;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;
use uuid::Uuid;

/// Full server-side context held in memory for a pending interactive Roblox challenge.
#[derive(Debug, Clone)]
pub struct PendingChallengeEntry {
    /// Unique queue identifier passed between UI and backend.
    pub pending_id: Uuid,
    /// Target account UUID.
    pub account_id: Uuid,
    /// Account username shown in the verification modal header.
    pub username: String,
    /// Account display name shown alongside username.
    pub display_name: String,
    /// Canonical tool identifier that triggered this challenge.
    pub tool_id: String,
    /// Original JSON tool parameters needed to replay after verification.
    pub tool_params: Value,
    /// Raw challenge signal captured from `RobloxHttpPipeline`.
    pub signal: InteractiveChallengeSignal,
    /// Live keep-alive Roblox HTTP session + 403 cookie jar kept open until verified or dismissed.
    pub live_session: Option<Arc<LiveChallengeSession>>,
    /// Optional fallback Roblox web URL (for browser-only ProofOfWork/CAPTCHA/Passkey/SecurityKey).
    pub fallback_url: Option<String>,
    /// Verified list of methods supported by this specific account.
    pub available_methods: Vec<ChallengeMethodOption>,
}

/// Secret-free DTO serialized to the frontend Interactive Challenge Queue modal.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingChallengeDto {
    /// Unique pending challenge identifier.
    pub pending_id: Uuid,
    /// Target account UUID.
    pub account_id: Uuid,
    /// Account username (`@username`).
    pub username: String,
    /// Account display name (or username fallback).
    pub display_name: String,
    /// Tool ID that requested verification.
    pub tool_id: String,
    /// Human-readable English explanation.
    pub reason: String,
    /// Classified Roblox challenge kind (`two_step_verification`, `proof_of_work`, `captcha`, etc.).
    pub challenge_kind: ChallengeKind,
    /// Roblox `actionType` (e.g., `PasswordChange`, `Generic`).
    pub action_type: String,
    /// True while a live keep-alive HTTP session to Roblox is pinned for this modal.
    pub live_session_connected: bool,
    /// Transport label for the pinned session (`"Direct"` or `"Proxy (...)"`).
    pub live_transport_label: String,
    /// Optional fallback URL for browser-based verification.
    pub fallback_url: Option<String>,
    /// Enabled verification methods returned by Roblox for this account.
    pub available_methods: Vec<ChallengeMethodOption>,
}

impl From<&PendingChallengeEntry> for PendingChallengeDto {
    fn from(entry: &PendingChallengeEntry) -> Self {
        let (live_session_connected, live_transport_label) = match &entry.live_session {
            Some(sess) => (true, sess.transport_label.clone()),
            None => (false, "Direct".to_owned()),
        };
        Self {
            pending_id: entry.pending_id,
            account_id: entry.account_id,
            username: entry.username.clone(),
            display_name: entry.display_name.clone(),
            tool_id: entry.tool_id.clone(),
            reason: entry.signal.reason.clone(),
            challenge_kind: entry.signal.kind.clone(),
            action_type: entry.signal.action_type.clone(),
            live_session_connected,
            live_transport_label,
            fallback_url: entry.fallback_url.clone(),
            available_methods: entry.available_methods.clone(),
        }
    }
}

/// Replay result returned to the frontend after submitting a 2FA verification code.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChallengeReplayResultDto {
    /// Target account UUID whose tool was replayed.
    pub account_id: Uuid,
    /// Target account username.
    pub username: String,
    /// Canonical tool identifier.
    pub tool_id: String,
    /// Updated tool execution outcome after challenge continuation.
    pub outcome: ToolOutcome,
}
