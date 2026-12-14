//! Interactive multi-method Roblox two-step verification & challenge continuation service.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-14): Delegate ChallengeMethodOption and configuration models to interactive_challenge_models.rs.
//! - 1.0.0 (2026-12-14): Initial InteractiveChallengeService covering all 7 Roblox verification methods.

use crate::account::AccountRecord;
use crate::error::{SamError, SamResult};
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::interactive_challenge_models::{
    TwoStepConfigResponse, VerifyTokenPayload, browser_fallback_option, build_method_option,
};
pub use crate::roblox_api::pipeline::interactive_challenge_models::ChallengeMethodOption;
use crate::roblox_api::pipeline::{
    ChallengeKind, ChallengeReplayHeaders, InteractiveChallengeSignal, PipelineRequest,
    RobloxHttpPipeline, TwoStepMediaType,
};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use reqwest::Method;
use serde_json::json;

/// Executes interactive 2FA discovery, OTP dispatch, verification, and challenge continuation.
pub struct InteractiveChallengeService {
    twostep_base_url: String,
    apis_base_url: String,
}

impl InteractiveChallengeService {
    /// Creates a service targeting `twostep_base_url` and `apis_base_url`.
    pub fn new(twostep_base_url: impl Into<String>, apis_base_url: impl Into<String>) -> Self {
        Self {
            twostep_base_url: twostep_base_url.into().trim_end_matches('/').to_owned(),
            apis_base_url: apis_base_url.into().trim_end_matches('/').to_owned(),
        }
    }

    /// Queries Roblox for all enabled verification methods on `account` for `signal`.
    pub async fn fetch_available_methods<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        account: &AccountRecord,
        signal: &InteractiveChallengeSignal,
    ) -> Vec<ChallengeMethodOption> {
        if matches!(
            signal.kind,
            ChallengeKind::Captcha | ChallengeKind::Passkey | ChallengeKind::SecurityKey
        ) {
            return vec![browser_fallback_option(&signal.kind, signal.media_type)];
        }

        let mut options = Vec::new();
        if let Some(uid) = signal.user_id.or(account.user_id) {
            let mut req = PipelineRequest::new(
                Method::GET,
                format!("{}/v1/users/{uid}/configuration", self.twostep_base_url),
            );
            req.account_id = Some(account.account_id);
            req.user_id = Some(uid);
            req.security_token = account.security_token.clone();

            if let Ok(resp) = pipeline.execute(&req).await
                && resp.status == 200
                && let Ok(cfg) = serde_json::from_str::<TwoStepConfigResponse>(&resp.body)
            {
                let primary = TwoStepMediaType::from_roblox_str(&cfg.primary_media_type);
                for item in cfg.methods {
                    if !item.enabled {
                        continue;
                    }
                    let mt = TwoStepMediaType::from_roblox_str(&item.media_type);
                    if mt != TwoStepMediaType::Unknown
                        && !options.iter().any(|o: &ChallengeMethodOption| o.media_type == mt)
                    {
                        options.push(build_method_option(mt, mt == primary));
                    }
                }
            }
        }

        if options.is_empty() {
            let fallback_mt = if signal.media_type == TwoStepMediaType::Unknown {
                TwoStepMediaType::Authenticator
            } else {
                signal.media_type
            };
            options.push(build_method_option(fallback_mt, true));
        } else if signal.media_type != TwoStepMediaType::Unknown
            && !options.iter().any(|o| o.media_type == signal.media_type)
        {
            options.push(build_method_option(signal.media_type, false));
        }

        options.sort_by_key(|o| (!o.is_primary, o.requires_browser));
        options
    }

    /// Triggers Roblox to deliver a verification code or trusted-device prompt for `media_type`.
    pub async fn send_challenge_code<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        account: &AccountRecord,
        signal: &InteractiveChallengeSignal,
        media_type: TwoStepMediaType,
    ) -> SamResult<String> {
        let uid = signal.user_id.or(account.user_id).ok_or_else(|| {
            SamError::invalid_input("Missing Roblox userId required to send verification code")
        })?;
        let segment = match media_type {
            TwoStepMediaType::Email => "email/send-code",
            TwoStepMediaType::Sms => "sms/send-code",
            TwoStepMediaType::CrossDevice => "cross-device/retry",
            other => {
                return Err(SamError::invalid_input(format!(
                    "{} does not require sending a code",
                    other.display_label()
                )));
            }
        };

        let mut req = PipelineRequest::new(
            Method::POST,
            format!("{}/v1/users/{uid}/challenges/{segment}", self.twostep_base_url),
        );
        req.account_id = Some(account.account_id);
        req.user_id = Some(uid);
        req.security_token = account.security_token.clone();
        req.json_body = Some(json!({
            "challengeId": signal.inner_challenge_id,
            "actionType": signal.action_type,
        }));

        let resp = pipeline.execute(&req).await?;
        if !(200..300).contains(&resp.status) {
            return Err(SamError::roblox_api(format!(
                "Failed sending {} code (HTTP {})",
                media_type.display_label(),
                resp.status
            )));
        }
        Ok(format!("Verification prompt sent via {}", media_type.display_label()))
    }

    /// Verifies user-provided `code` (or Cross-Device approval) and completes `/challenge/v1/continue`.
    pub async fn verify_and_continue<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        account: &AccountRecord,
        signal: &InteractiveChallengeSignal,
        media_type: TwoStepMediaType,
        code: &str,
    ) -> SamResult<ChallengeReplayHeaders> {
        let uid = signal.user_id.or(account.user_id).ok_or_else(|| {
            SamError::invalid_input("Missing Roblox userId required to verify challenge")
        })?;
        let trimmed = code.trim();
        let (segment, body) = match media_type {
            TwoStepMediaType::Authenticator | TwoStepMediaType::Email | TwoStepMediaType::Sms
            | TwoStepMediaType::RecoveryCode => {
                if trimmed.is_empty() {
                    return Err(SamError::invalid_input(format!(
                        "Enter a valid {}",
                        media_type.display_label()
                    )));
                }
                let seg = match media_type {
                    TwoStepMediaType::Authenticator => "authenticator/verify",
                    TwoStepMediaType::Email => "email/verify",
                    TwoStepMediaType::Sms => "sms/verify",
                    _ => "recovery-codes/verify",
                };
                (
                    seg,
                    json!({
                        "challengeId": signal.inner_challenge_id,
                        "actionType": signal.action_type,
                        "code": trimmed,
                    }),
                )
            }
            TwoStepMediaType::CrossDevice => (
                "cross-device/verify",
                json!({
                    "challengeId": signal.inner_challenge_id,
                    "actionType": signal.action_type,
                }),
            ),
            TwoStepMediaType::Passkey | TwoStepMediaType::SecurityKey => {
                return Err(SamError::invalid_input(
                    "Passkey and Security Key verification require completing WebAuthn in Open Browser",
                ));
            }
            TwoStepMediaType::Unknown => {
                return Err(SamError::invalid_input("Unsupported verification method selected"));
            }
        };

        let mut verify_req = PipelineRequest::new(
            Method::POST,
            format!("{}/v1/users/{uid}/challenges/{segment}", self.twostep_base_url),
        );
        verify_req.account_id = Some(account.account_id);
        verify_req.user_id = Some(uid);
        verify_req.security_token = account.security_token.clone();
        verify_req.json_body = Some(body);

        let verify_resp = pipeline.execute(&verify_req).await?;
        if !(200..300).contains(&verify_resp.status) {
            return Err(SamError::roblox_api(format!(
                "{} verification rejected (HTTP {})",
                media_type.display_label(),
                verify_resp.status
            )));
        }
        let parsed: VerifyTokenPayload = serde_json::from_str(&verify_resp.body).map_err(|err| {
            SamError::roblox_api(format!("Invalid 2FA verification response JSON: {err}"))
        })?;
        let verification_token = parsed.verification_token.ok_or_else(|| {
            SamError::roblox_api("Verification succeeded without returning verificationToken")
        })?;

        let continue_meta = json!({
            "verificationToken": verification_token,
            "rememberDevice": signal.remember_device,
            "challengeId": signal.inner_challenge_id,
            "actionType": signal.action_type,
        });
        let continue_meta_str = serde_json::to_string(&continue_meta).map_err(|err| {
            SamError::internal(format!("Failed serializing challenge metadata: {err}"))
        })?;

        let mut cont_req = PipelineRequest::new(
            Method::POST,
            format!("{}/challenge/v1/continue", self.apis_base_url),
        );
        cont_req.account_id = Some(account.account_id);
        cont_req.user_id = Some(uid);
        cont_req.security_token = account.security_token.clone();
        cont_req.json_body = Some(json!({
            "challengeId": signal.challenge_id,
            "challengeType": signal.raw_challenge_type,
            "challengeMetadata": continue_meta_str,
        }));

        let cont_resp = pipeline.execute(&cont_req).await?;
        if !(200..300).contains(&cont_resp.status) {
            return Err(SamError::roblox_api(format!(
                "Challenge continuation rejected (HTTP {})",
                cont_resp.status
            )));
        }

        Ok(ChallengeReplayHeaders {
            challenge_id: signal.challenge_id.clone(),
            challenge_type: signal.raw_challenge_type.clone(),
            challenge_metadata_b64: BASE64_STD.encode(continue_meta_str.as_bytes()),
        })
    }
}
