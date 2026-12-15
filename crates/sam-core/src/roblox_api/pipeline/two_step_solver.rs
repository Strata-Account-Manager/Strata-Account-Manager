//! Automated TOTP two-step challenge solver with strict non-recursive retry ceiling.
//!
//! Automatically resolves `twostepverification` Authenticator challenges using stored TOTP or
//! static 6-digit codes, while delegating CAPTCHA, Passkey, and Email/SMS prompts to UI modals.
//!
//! @version 1.0.5
//! Changelog:
//! - 1.0.5 (2026-12-15): Forward SessionCookieJar and Origin/Referer headers during 2FA/chef requests, extract Roblox JSON error details, and surface explicit ProofOfWork browser guidance.
//! - 1.0.4 (2026-12-14): Preserve inner_challenge_id, raw_challenge_type, user_id, and remember_device on InteractiveChallengeSignal for interactive multi-method challenge replay.
//! - 1.0.3 (2026-12-14): Compact chef unwrap block to keep module strictly under 300 lines.
//! - 1.0.2 (2026-12-14): Compact interactive signal builder to keep two_step_solver concise.
//! - 1.0.1 (2026-12-14): Unwrap outer chef device-check challenges via /challenge/v1/continue before resolving inner 2FA.
//! - 1.0.0 (2026-12-13): Initial TwoStepAutoSolver enforcing MAX_CHALLENGE_ATTEMPTS = 2 and preserving actionType.

use crate::error::{SamError, SamResult};
use crate::roblox_api::pipeline::{
    ChallengeEnvelopeParser, ChallengeKind, CsrfTokenCache, ParsedChallengeEnvelope,
    SessionCookieJar, TwoStepMediaType, extract_roblox_error_detail,
};
use crate::security::SecretString;
use crate::totp::TotpOrBackupResolver;
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

/// Hard non-recursive upper bound on automatic challenge verification attempts per request.
pub const MAX_CHALLENGE_ATTEMPTS: usize = 2;

/// Signal returned when a challenge requires manual user intervention (CAPTCHA, Passkey, Email/SMS, etc.).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InteractiveChallengeSignal {
    /// Outer challenge identifier from Roblox (`rblx-challenge-id`).
    pub challenge_id: String,
    /// Inner two-step verification challenge ID from decoded metadata.
    pub inner_challenge_id: String,
    /// Raw Roblox challenge type string (e.g. `"twostepverification"`).
    pub raw_challenge_type: String,
    /// Classified challenge kind.
    pub kind: ChallengeKind,
    /// Original Roblox `actionType`.
    pub action_type: String,
    /// Two-step verification channel when applicable.
    pub media_type: TwoStepMediaType,
    /// Optional numeric Roblox user ID extracted from challenge metadata or request.
    pub user_id: Option<u64>,
    /// Whether Roblox requested `rememberDevice` support.
    pub remember_device: bool,
    /// Optional account UUID.
    pub account_id: Option<Uuid>,
    /// English explanation shown in the interactive modal.
    pub reason: String,
}

/// Replay headers attached to the original request after completing challenge continuation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChallengeReplayHeaders {
    /// `rblx-challenge-id` header value.
    pub challenge_id: String,
    /// `rblx-challenge-type` header value.
    pub challenge_type: String,
    /// Base64-encoded `rblx-challenge-metadata` header value.
    pub challenge_metadata_b64: String,
}

/// Outcome produced by [`TwoStepAutoSolver::resolve_challenge`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChallengeResolution {
    /// Challenge was verified and continued; caller may replay original request with these headers.
    ReadyToReplay(ChallengeReplayHeaders),
    /// User interaction is required (CAPTCHA, Passkey, Email/SMS, or missing TOTP secret).
    InteractiveRequired(InteractiveChallengeSignal),
}

#[derive(Debug, Deserialize)]
struct VerifyTokenResponse {
    #[serde(rename = "verificationToken")]
    verification_token: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ChefContinueResponse {
    #[serde(rename = "challengeId", default)]
    challenge_id: Option<String>,
    #[serde(rename = "challengeType", default)]
    challenge_type: Option<String>,
    #[serde(rename = "challengeMetadata", default)]
    challenge_metadata: Option<String>,
}

/// Solves Authenticator 2FA challenges over the caller's proxied `reqwest::Client`.
pub struct TwoStepAutoSolver {
    twostep_base_url: String,
    apis_base_url: String,
}

impl TwoStepAutoSolver {
    /// Creates a solver targeting the provided base URLs (production Roblox or local mock).
    pub fn new(twostep_base_url: impl Into<String>, apis_base_url: impl Into<String>) -> Self {
        Self {
            twostep_base_url: twostep_base_url.into().trim_end_matches('/').to_owned(),
            apis_base_url: apis_base_url.into().trim_end_matches('/').to_owned(),
        }
    }

    /// Attempts to solve `envelope` automatically; returns [`ChallengeResolution::InteractiveRequired`]
    /// for CAPTCHA, Passkey, Email/SMS, or missing TOTP credentials.
    #[allow(clippy::too_many_arguments)]
    pub async fn resolve_challenge(
        &self,
        client: &reqwest::Client,
        csrf_cache: &CsrfTokenCache,
        cookie_jar: &SessionCookieJar,
        account_id: Option<Uuid>,
        fallback_user_id: Option<u64>,
        security_token: Option<&SecretString>,
        totp_secret: Option<&SecretString>,
        envelope: &ParsedChallengeEnvelope,
    ) -> SamResult<ChallengeResolution> {
        // Unwrap outer `chef` device-check challenges via /challenge/v1/continue first.
        let mut active_envelope = envelope.clone();
        if active_envelope.raw_challenge_type.eq_ignore_ascii_case("chef")
            && active_envelope.kind != ChallengeKind::TwoStepVerification
        {
            let chef_body = json!({
                "challengeId": active_envelope.challenge_id,
                "challengeType": "chef",
                "challengeMetadata": "{}",
            });
            let url = format!("{}/challenge/v1/continue", self.apis_base_url);
            if let Ok(resp) = send_with_csrf(
                client,
                csrf_cache,
                cookie_jar,
                account_id,
                security_token,
                &url,
                &chef_body,
            )
            .await
                && resp.status().is_success()
                && let Ok(unwrapped) = resp.json::<ChefContinueResponse>().await
                && let (Some(inner_type), Some(inner_meta)) = (unwrapped.challenge_type, unwrapped.challenge_metadata)
            {
                let inner_id = unwrapped.challenge_id.unwrap_or_else(|| active_envelope.challenge_id.clone());
                let meta_b64 = BASE64_STD.encode(inner_meta.as_bytes());
                if let Ok(parsed) = ChallengeEnvelopeParser::parse(&inner_id, &inner_type, &meta_b64) {
                    active_envelope = parsed;
                }
            }
        }
        let envelope = &active_envelope;

        if envelope.kind != ChallengeKind::TwoStepVerification {
            let reason = match envelope.kind {
                ChallengeKind::ProofOfWork => "Roblox requested browser proof-of-work verification ('proofofwork'). Click Open Browser to sign in natively and auto-capture the cookie.".to_owned(),
                ChallengeKind::Captcha => "Roblox requested CAPTCHA verification. Click Open Browser to complete it and auto-capture the cookie.".to_owned(),
                _ => format!("Interactive browser verification is required for challenge type '{}'", envelope.raw_challenge_type),
            };
            return Ok(interactive_signal(envelope, account_id, fallback_user_id, reason));
        }
        if envelope.media_type != TwoStepMediaType::Authenticator {
            return Ok(interactive_signal(
                envelope,
                account_id,
                fallback_user_id,
                format!("Manual verification is required for {}", envelope.media_type.display_label()),
            ));
        }
        let Some(secret) = totp_secret else {
            return Ok(interactive_signal(
                envelope,
                account_id,
                fallback_user_id,
                "Authenticator 2FA challenge received but account has no saved TOTP secret".to_owned(),
            ));
        };

        let user_id = envelope.user_id.or(fallback_user_id).ok_or_else(|| {
            SamError::roblox_api("Missing Roblox userId required for two-step verification")
        })?;

        let resolved_code = TotpOrBackupResolver::resolve(secret)?;
        let verify_url = format!(
            "{}/v1/users/{user_id}/challenges/authenticator/verify",
            self.twostep_base_url
        );
        let verify_body = json!({
            "challengeId": envelope.inner_challenge_id,
            "actionType": envelope.action_type,
            "code": resolved_code.code,
        });

        let verify_resp = send_with_csrf(
            client,
            csrf_cache,
            cookie_jar,
            account_id,
            security_token,
            &verify_url,
            &verify_body,
        )
        .await?;
        let verify_status = verify_resp.status();
        let verify_text = verify_resp
            .text()
            .await
            .map_err(|err| SamError::network(format!("Failed reading 2FA verify body: {err}")))?;
        if !verify_status.is_success() {
            let detail = extract_roblox_error_detail(&verify_text)
                .map(|d| format!(" — {d}"))
                .unwrap_or_default();
            return Err(SamError::roblox_api(format!(
                "Two-step authenticator verification rejected (HTTP {}){detail}",
                verify_status.as_u16()
            )));
        }

        let parsed_verify: VerifyTokenResponse = serde_json::from_str(&verify_text).map_err(|err| {
            SamError::roblox_api(format!("Failed to parse 2FA verify response: {err}"))
        })?;
        let verification_token = parsed_verify.verification_token.ok_or_else(|| {
            SamError::roblox_api("2FA verify response did not contain verificationToken")
        })?;

        let continue_meta = json!({
            "verificationToken": verification_token,
            "rememberDevice": envelope.remember_device,
            "challengeId": envelope.inner_challenge_id,
            "actionType": envelope.action_type,
        });
        let continue_meta_str = serde_json::to_string(&continue_meta)
            .map_err(|err| SamError::internal(format!("Failed to serialize challenge metadata: {err}")))?;

        let continue_url = format!("{}/challenge/v1/continue", self.apis_base_url);
        let continue_body = json!({
            "challengeId": envelope.challenge_id,
            "challengeType": envelope.raw_challenge_type,
            "challengeMetadata": continue_meta_str,
        });

        let continue_resp = send_with_csrf(
            client,
            csrf_cache,
            cookie_jar,
            account_id,
            security_token,
            &continue_url,
            &continue_body,
        )
        .await?;
        let cont_status = continue_resp.status();
        if !cont_status.is_success() {
            let cont_text = continue_resp.text().await.unwrap_or_default();
            let detail = extract_roblox_error_detail(&cont_text)
                .map(|d| format!(" — {d}"))
                .unwrap_or_default();
            return Err(SamError::roblox_api(format!(
                "Challenge continuation endpoint rejected (HTTP {}){detail}",
                cont_status.as_u16()
            )));
        }

        Ok(ChallengeResolution::ReadyToReplay(ChallengeReplayHeaders {
            challenge_id: envelope.challenge_id.clone(),
            challenge_type: envelope.raw_challenge_type.clone(),
            challenge_metadata_b64: BASE64_STD.encode(continue_meta_str.as_bytes()),
        }))
    }
}

async fn send_with_csrf(
    client: &reqwest::Client,
    csrf_cache: &CsrfTokenCache,
    cookie_jar: &SessionCookieJar,
    account_id: Option<Uuid>,
    security_token: Option<&SecretString>,
    url: &str,
    body: &serde_json::Value,
) -> SamResult<reqwest::Response> {
    for attempt in 0..2 {
        let mut req = client
            .post(url)
            .header(reqwest::header::ORIGIN, "https://www.roblox.com")
            .header(reqwest::header::REFERER, "https://www.roblox.com/")
            .header(reqwest::header::ACCEPT, "application/json")
            .json(body);
        let mut cookie_parts = Vec::new();
        if let Some(cookie) = security_token {
            cookie_parts.push(format!(".ROBLOSECURITY={}", cookie.expose_secret()));
        }
        cookie_parts.extend(cookie_jar.to_pairs());
        if !cookie_parts.is_empty() {
            req = req.header(reqwest::header::COOKIE, cookie_parts.join("; "));
        }
        if let Some(csrf) = csrf_cache.get(account_id) {
            req = req.header("x-csrf-token", csrf);
        }

        let resp = req
            .send()
            .await
            .map_err(|err| SamError::network(format!("Challenge HTTP request failed: {err}")))?;
        cookie_jar.absorb_headers(resp.headers());

        if resp.status().as_u16() == 403
            && attempt == 0
            && let Some(new_csrf) = resp
                .headers()
                .get("x-csrf-token")
                .and_then(|v| v.to_str().ok())
        {
            csrf_cache.set(account_id, new_csrf);
            continue;
        }
        return Ok(resp);
    }

    Err(SamError::roblox_api("Challenge verification exhausted CSRF retry attempts"))
}

fn interactive_signal(
    envelope: &ParsedChallengeEnvelope,
    account_id: Option<Uuid>,
    fallback_user_id: Option<u64>,
    reason: String,
) -> ChallengeResolution {
    ChallengeResolution::InteractiveRequired(InteractiveChallengeSignal {
        challenge_id: envelope.challenge_id.clone(),
        inner_challenge_id: envelope.inner_challenge_id.clone(),
        raw_challenge_type: envelope.raw_challenge_type.clone(),
        kind: envelope.kind.clone(),
        action_type: envelope.action_type.clone(),
        media_type: envelope.media_type,
        user_id: envelope.user_id.or(fallback_user_id),
        remember_device: envelope.remember_device,
        account_id,
        reason,
    })
}
