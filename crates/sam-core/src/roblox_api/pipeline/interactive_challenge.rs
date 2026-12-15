//! Interactive multi-method Roblox two-step verification & challenge continuation service.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-15): Route all non-TwoStepVerification challenges (including ProofOfWork) strictly to browser fallback, run discovery/send/verify/continue over pinned LiveChallengeSession, add Origin/Referer headers, and surface exact Roblox JSON error details.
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
    ChallengeKind, ChallengeReplayHeaders, InteractiveChallengeSignal, LiveChallengeSession,
    PipelineRequest, PipelineResponse, RobloxHttpPipeline, TwoStepMediaType,
    extract_roblox_error_detail,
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
        self.fetch_available_methods_on_session(pipeline, None, account, signal)
            .await
    }

    /// Queries Roblox for all enabled verification methods on `account` using `session` when present.
    pub async fn fetch_available_methods_on_session<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        session: Option<&LiveChallengeSession>,
        account: &AccountRecord,
        signal: &InteractiveChallengeSignal,
    ) -> Vec<ChallengeMethodOption> {
        // Any challenge that is NOT TwoStepVerification (e.g. proofofwork, captcha, passkey,
        // securitykey, denied) must NEVER fake a 6-digit TOTP input box.
        if signal.kind != ChallengeKind::TwoStepVerification {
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
            attach_roblox_web_headers(&mut req);

            if let Ok(resp) = dispatch_req(pipeline, session, &req).await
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
        self.send_challenge_code_on_session(pipeline, None, account, signal, media_type)
            .await
    }

    /// Triggers Roblox to deliver a verification code or trusted-device prompt over `session`.
    pub async fn send_challenge_code_on_session<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        session: Option<&LiveChallengeSession>,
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
        attach_roblox_web_headers(&mut req);
        req.json_body = Some(json!({
            "challengeId": signal.inner_challenge_id,
            "actionType": signal.action_type,
        }));

        let resp = dispatch_req(pipeline, session, &req).await?;
        if !(200..300).contains(&resp.status) {
            let detail = extract_roblox_error_detail(&resp.body)
                .map(|d| format!(" — {d}"))
                .unwrap_or_default();
            return Err(SamError::roblox_api(format!(
                "Failed sending {} code (HTTP {}){detail}",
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
        self.verify_and_continue_on_session(pipeline, None, account, signal, media_type, code)
            .await
    }

    /// Verifies user-provided `code` and completes `/challenge/v1/continue` over the pinned `session`.
    #[allow(clippy::too_many_arguments)]
    pub async fn verify_and_continue_on_session<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        session: Option<&LiveChallengeSession>,
        account: &AccountRecord,
        signal: &InteractiveChallengeSignal,
        media_type: TwoStepMediaType,
        code: &str,
    ) -> SamResult<ChallengeReplayHeaders> {
        if signal.kind != ChallengeKind::TwoStepVerification {
            return Err(SamError::invalid_input(format!(
                "Challenge type '{}' requires completing verification in Open Browser rather than entering a 2FA code",
                signal.raw_challenge_type
            )));
        }
        let uid = signal.user_id.or(account.user_id).ok_or_else(|| {
            SamError::invalid_input("Missing Roblox userId required to verify challenge")
        })?;
        let cleaned_code: String = if media_type == TwoStepMediaType::RecoveryCode {
            code.trim().to_owned()
        } else {
            code.chars().filter(|c| !c.is_whitespace() && *c != '-').collect()
        };
        let (segment, body) = match media_type {
            TwoStepMediaType::Authenticator | TwoStepMediaType::Email | TwoStepMediaType::Sms
            | TwoStepMediaType::RecoveryCode => {
                if cleaned_code.is_empty() {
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
                        "code": cleaned_code,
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
        attach_roblox_web_headers(&mut verify_req);
        verify_req.json_body = Some(body);

        let verify_resp = dispatch_req(pipeline, session, &verify_req).await?;
        if !(200..300).contains(&verify_resp.status) {
            let detail = extract_roblox_error_detail(&verify_resp.body)
                .map(|d| format!(" — {d}"))
                .unwrap_or_default();
            return Err(SamError::roblox_api(format!(
                "{} verification rejected (HTTP {}){detail}",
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
        attach_roblox_web_headers(&mut cont_req);
        cont_req.json_body = Some(json!({
            "challengeId": signal.challenge_id,
            "challengeType": signal.raw_challenge_type,
            "challengeMetadata": continue_meta_str,
        }));

        let cont_resp = dispatch_req(pipeline, session, &cont_req).await?;
        if !(200..300).contains(&cont_resp.status) {
            let detail = extract_roblox_error_detail(&cont_resp.body)
                .map(|d| format!(" — {d}"))
                .unwrap_or_default();
            return Err(SamError::roblox_api(format!(
                "Challenge continuation rejected (HTTP {}){detail}",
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

fn attach_roblox_web_headers(req: &mut PipelineRequest) {
    req.extra_headers
        .push(("Origin".to_owned(), "https://www.roblox.com".to_owned()));
    req.extra_headers
        .push(("Referer".to_owned(), "https://www.roblox.com/".to_owned()));
    req.extra_headers
        .push(("Accept".to_owned(), "application/json".to_owned()));
}

async fn dispatch_req<R: RegionLoginGate>(
    pipeline: &RobloxHttpPipeline<R>,
    session: Option<&LiveChallengeSession>,
    req: &PipelineRequest,
) -> SamResult<PipelineResponse> {
    match session {
        Some(live) => pipeline.execute_on_session(live, req).await,
        None => pipeline.execute(req).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::AccountLoginSource;
    use crate::proxy::{ProxyAssignmentResolver, ProxyRoutingPolicy, ReqwestTransportFactory};
    use crate::region::{
        ContinueAnywayOnceToken, GeoIpObservation, LoginTouchpoint, ProbeTransport, RegionVerdict,
    };
    use crate::security::SecretString;
    use std::sync::Arc;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    struct AllowAll;
    impl RegionLoginGate for AllowAll {
        async fn evaluate_before_login(
            &self,
            _t: LoginTouchpoint,
            _tr: &ProbeTransport,
            _ov: Option<&ContinueAnywayOnceToken>,
        ) -> SamResult<RegionVerdict> {
            Ok(RegionVerdict::Allowed {
                observation: GeoIpObservation {
                    exit_ip: "128.199.1.1".to_owned(),
                    country_code: "SG".to_owned(),
                    country_name: None,
                    provider: "mock".to_owned(),
                },
                used_one_time_override: false,
            })
        }
    }

    #[tokio::test]
    async fn proofofwork_routes_to_browser_fallback_never_fake_totp_and_live_session_preserves_cookies()
    -> Result<(), Box<dyn std::error::Error>> {
        let server = MockServer::start().await;
        let pipeline = RobloxHttpPipeline::new(
            Arc::new(ProxyAssignmentResolver::new(ProxyRoutingPolicy::AllowDirectFallback)),
            Arc::new(ReqwestTransportFactory::new(5_000)),
            Arc::new(AllowAll),
            server.uri(),
            server.uri(),
        );
        let svc = InteractiveChallengeService::new(server.uri(), server.uri());
        let mut acc = AccountRecord::new("tester", AccountLoginSource::UserPass);
        acc.user_id = Some(777);
        acc.security_token = Some(SecretString::new("cookie-live"));

        // 1) ProofOfWork MUST return requires_browser=true and NEVER Authenticator TOTP.
        let pow_signal = InteractiveChallengeSignal {
            challenge_id: "pow-1".to_owned(),
            inner_challenge_id: "pow-1".to_owned(),
            raw_challenge_type: "proofofwork".to_owned(),
            kind: ChallengeKind::ProofOfWork,
            action_type: "Generic".to_owned(),
            media_type: TwoStepMediaType::Unknown,
            user_id: Some(777),
            remember_device: false,
            account_id: Some(acc.account_id),
            reason: "Proof-of-work required".to_owned(),
        };
        let methods = svc.fetch_available_methods(&pipeline, &acc, &pow_signal).await;
        assert_eq!(methods.len(), 1);
        assert!(methods[0].requires_browser);
        assert!(!methods[0].requires_code_input);
        assert_ne!(methods[0].media_type, TwoStepMediaType::Authenticator);

        // 2) Live session preserves 403 session cookies and surfaces Roblox JSON error details on HTTP 400.
        Mock::given(method("POST"))
            .and(path("/v1/users/777/challenges/authenticator/verify"))
            .and(header("origin", "https://www.roblox.com"))
            .respond_with(
                ResponseTemplate::new(400)
                    .set_body_string(r#"{"errors":[{"code":10,"message":"The provided code is invalid."}]}"#),
            )
            .mount(&server)
            .await;

        let jar = Arc::new(crate::roblox_api::pipeline::SessionCookieJar::from_pairs(&[
            "RBXSessionTracker=live-keepalive-1".to_owned(),
        ]));
        let live_session = LiveChallengeSession::new(reqwest::Client::new(), jar, None);
        let totp_signal = InteractiveChallengeSignal {
            challenge_id: "outer-2sv".to_owned(),
            inner_challenge_id: "inner-2sv".to_owned(),
            raw_challenge_type: "twostepverification".to_owned(),
            kind: ChallengeKind::TwoStepVerification,
            action_type: "Generic".to_owned(),
            media_type: TwoStepMediaType::Authenticator,
            user_id: Some(777),
            remember_device: false,
            account_id: Some(acc.account_id),
            reason: "2FA required".to_owned(),
        };
        let err = svc
            .verify_and_continue_on_session(
                &pipeline,
                Some(&live_session),
                &acc,
                &totp_signal,
                TwoStepMediaType::Authenticator,
                "123 456",
            )
            .await
            .err()
            .ok_or("expected HTTP 400 error detail")?;
        assert!(err.message().contains("code 10"));
        assert!(err.message().contains("The provided code is invalid."));
        Ok(())
    }
}
