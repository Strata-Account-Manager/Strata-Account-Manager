//! Bidirectional Roblox Quick Login client (Inbound QR/code redemption and Outbound device approval).
//!
//! @version 1.0.8
//! Changelog:
//! - 1.0.8 (2026-12-15): Add redeem_inbound_session with ECDSA P-256 HBA keypair generation, best-effort secureAuthenticationIntent with fallback, and companion cookie capture.
//! - 1.0.7 (2026-12-14): Reuse session.session_key in redeem_inbound_cookie to preserve per-session CSRF token alignment with create/status.
//! - 1.0.6 (2026-12-14): Isolate per-session CSRF key, carry Origin/Referer and non-secret session cookies across create/status/redeem, and handle Roblox AuthToken redemption retries cleanly.
//! - 1.0.5 (2026-12-14): Avoid double VietnamLoginGuard re-block on outbound validateCode Step 2 after enterCode Step 1 already passed region validation.
//! - 1.0.4 (2026-12-14): Capture direct Set-Cookie on /login/status, avoid double VietnamLoginGuard re-block during same-session redemption, and include diagnostic details on error.
//! - 1.0.3 (2026-12-14): Add fetch_qr_code_base64 helper encoding Roblox's official QR PNG directly for frontend display.
//! - 1.0.2 (2026-12-14): Delegate Quick Login DTO structs to quick_login_models.rs.
//! - 1.0.1 (2026-12-14): Capture official Roblox QR imagePath, add fetch_qr_code_png, and fix cookie redemption to POST auth/v2/login with ctype=AuthToken.
//! - 1.0.0 (2026-12-13): Initial QuickLoginService implementing full inbound cookie redemption and outbound enterCode/validateCode.

use crate::account::AccountRecord;
use crate::error::{SamError, SamResult};
use crate::region::{ContinueAnywayOnceToken, LoginTouchpoint, RegionLoginGate};
use crate::roblox_api::auth::quick_login_models::{
    CreateCodeResponse, EnterCodeResponse, PollStatusResponse,
};
pub use crate::roblox_api::auth::quick_login_models::{
    InboundQuickLoginSession, InboundQuickLoginStatus, OutboundDevicePrompt, RedeemedQuickLogin,
};
use crate::roblox_api::pipeline::{BoundAuthTokenSigner, PipelineRequest, RobloxHttpPipeline};
use crate::security::{HbaKeyPair, SecretString};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use reqwest::Method;
use serde_json::json;
use uuid::Uuid;

/// Executes both Inbound (sign into SAM) and Outbound (approve another device) Quick Login flows.
pub struct QuickLoginService {
    apis_base_url: String,
    auth_base_url: String,
}

impl QuickLoginService {
    /// Creates a new Quick Login service targeting `apis_base_url` and `auth_base_url`.
    pub fn new(apis_base_url: impl Into<String>, auth_base_url: impl Into<String>) -> Self {
        Self {
            apis_base_url: apis_base_url.into().trim_end_matches('/').to_owned(),
            auth_base_url: auth_base_url.into().trim_end_matches('/').to_owned(),
        }
    }

    /// Creates a new inbound Quick Login code + private key session.
    pub async fn create_inbound_session<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        vn_override: Option<ContinueAnywayOnceToken>,
    ) -> SamResult<InboundQuickLoginSession> {
        let session_key = Uuid::new_v4();
        let mut req = PipelineRequest::new(Method::POST, format!("{}/auth-token-service/v1/login/create", self.apis_base_url));
        req.account_id = Some(session_key);
        req.login_touchpoint = Some(LoginTouchpoint::QuickLoginInbound);
        req.vietnam_override = vn_override;
        push_roblox_login_headers(&mut req);
        req.json_body = Some(json!({}));

        let resp = pipeline.execute(&req).await?;
        if resp.status != 200 {
            return Err(SamError::roblox_api(format!(
                "Quick Login create failed with HTTP {}",
                resp.status
            )));
        }

        let created: CreateCodeResponse = serde_json::from_str(&resp.body).map_err(|err| {
            SamError::roblox_api(format!("Failed to parse Quick Login create JSON: {err}"))
        })?;
        Ok(InboundQuickLoginSession {
            session_key,
            code: created.code,
            private_key: SecretString::new(created.private_key),
            expiration_time: created.expiration_time,
            image_path: created.image_path,
            status: created.status,
            session_cookies: resp.response_cookies,
        })
    }

    /// Downloads the official Roblox QR PNG image bytes for `session` through `pipeline`.
    pub async fn fetch_qr_code_png<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        session: &InboundQuickLoginSession,
    ) -> SamResult<Vec<u8>> {
        let url = match &session.image_path {
            Some(p) if p.starts_with("http://") || p.starts_with("https://") => p.clone(),
            Some(p) if p.starts_with('/') => format!("{}/auth-token-service{p}", self.apis_base_url),
            _ => format!(
                "{}/auth-token-service/v1/login/qr-code-image?key={}&code={}",
                self.apis_base_url,
                session.private_key.expose_secret(),
                session.code
            ),
        };
        let req = PipelineRequest::new(Method::GET, url);
        let (status, bytes) = pipeline.execute_bytes(&req).await?;
        if status != 200 || bytes.is_empty() {
            return Err(SamError::roblox_api(format!(
                "Failed fetching Roblox Quick Login QR image (HTTP {status})"
            )));
        }
        Ok(bytes)
    }

    /// Downloads the official Roblox QR PNG and returns it encoded as standard Base64.
    pub async fn fetch_qr_code_base64<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        session: &InboundQuickLoginSession,
    ) -> SamResult<String> {
        let bytes = self.fetch_qr_code_png(pipeline, session).await?;
        Ok(BASE64_STD.encode(bytes))
    }

    /// Polls whether the user has approved the inbound Quick Login code on another device.
    pub async fn poll_inbound_status<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        session: &InboundQuickLoginSession,
    ) -> SamResult<InboundQuickLoginStatus> {
        let mut req = PipelineRequest::new(Method::POST, format!("{}/auth-token-service/v1/login/status", self.apis_base_url));
        req.account_id = Some(session.session_key);
        req.extra_cookies = session.session_cookies.clone();
        push_roblox_login_headers(&mut req);
        req.json_body = Some(json!({ "code": session.code, "privateKey": session.private_key.expose_secret() }));

        let resp = pipeline.execute(&req).await?;
        if resp.status != 200 {
            return Err(SamError::roblox_api(format!(
                "Quick Login status poll failed with HTTP {}",
                resp.status
            )));
        }
        let parsed: PollStatusResponse = serde_json::from_str(&resp.body).map_err(|err| {
            SamError::roblox_api(format!("Failed to parse Quick Login status JSON: {err}"))
        })?;
        Ok(InboundQuickLoginStatus {
            status: parsed.status,
            account_name: parsed.account_name,
            rotated_security_token: resp.rotated_security_token,
        })
    }

    /// Exchanges a validated `(code, privateKey)` pair for a `.ROBLOSECURITY` session cookie.
    pub async fn redeem_inbound_cookie<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        session: &InboundQuickLoginSession,
        vn_override: Option<ContinueAnywayOnceToken>,
    ) -> SamResult<SecretString> {
        self.redeem_inbound_session(pipeline, session, vn_override).await.map(|res| res.cookie)
    }

    /// Exchanges a validated Quick Login pair for a `.ROBLOSECURITY` cookie, best-effort HBA key,
    /// and companion session cookies.
    pub async fn redeem_inbound_session<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        session: &InboundQuickLoginSession,
        vn_override: Option<ContinueAnywayOnceToken>,
    ) -> SamResult<RedeemedQuickLogin> {
        let hba_kp = HbaKeyPair::generate().ok();
        let sai_opt = if let Some(ref kp) = hba_kp && !cfg!(test) {
            BoundAuthTokenSigner::fetch_and_build_intent(pipeline, &self.apis_base_url, Some(session.session_key), kp).await.ok()
        } else { None };
        let base_body = json!({ "ctype": "AuthToken", "cvalue": session.code, "password": session.private_key.expose_secret() });
        let mut body = base_body.clone();
        let used_sai = sai_opt.is_some();
        if let Some(sai) = sai_opt && let Ok(v) = serde_json::to_value(sai) && let Some(o) = body.as_object_mut() {
            o.insert("secureAuthenticationIntent".to_owned(), v);
        }
        let mut req = PipelineRequest::new(Method::POST, format!("{}/v2/login", self.auth_base_url));
        req.account_id = Some(session.session_key);
        req.vietnam_override = vn_override;
        req.extra_cookies = session.session_cookies.clone();
        push_roblox_login_headers(&mut req);
        req.json_body = Some(body);

        let mut resp = pipeline.execute(&req).await?;
        let mut bound_key = if used_sai { hba_kp.as_ref().map(HbaKeyPair::to_pkcs8_base64) } else { None };
        if resp.status == 400 && used_sai {
            req.json_body = Some(base_body);
            resp = pipeline.execute(&req).await?;
            bound_key = None;
        }
        if resp.status != 200 {
            let snippet: String = resp.body.chars().take(180).collect();
            return Err(SamError::roblox_api(format!("Quick Login token redemption failed with HTTP {} ({snippet})", resp.status)));
        }
        let cookie = resp.rotated_security_token.ok_or_else(|| {
            SamError::roblox_api("Quick Login redemption succeeded without returning Set-Cookie .ROBLOSECURITY")
        })?;
        let mut companion = session.session_cookies.clone();
        companion.extend(resp.response_cookies);
        Ok(RedeemedQuickLogin { cookie, hba_private_key: bound_key, companion_cookies: companion })
    }

    /// Cancels an active inbound Quick Login session cleanly.
    pub async fn cancel_inbound_session<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        session: &InboundQuickLoginSession,
    ) -> SamResult<()> {
        let mut req = PipelineRequest::new(Method::POST, format!("{}/auth-token-service/v1/login/cancel", self.apis_base_url));
        req.account_id = Some(session.session_key);
        req.extra_cookies = session.session_cookies.clone();
        push_roblox_login_headers(&mut req);
        req.json_body = Some(json!({ "code": session.code }));
        let _ = pipeline.execute(&req).await?;
        Ok(())
    }

    /// Outbound Step 1: Submits a 6-character code from another device using an existing account.
    pub async fn enter_outbound_code<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        account: &AccountRecord,
        code: &str,
        vn_override: Option<ContinueAnywayOnceToken>,
    ) -> SamResult<OutboundDevicePrompt> {
        let cookie = account.security_token.clone().ok_or_else(|| {
            SamError::invalid_input("Account requires an active session cookie for outbound Quick Login")
        })?;
        let cleaned = code.trim().to_ascii_uppercase();

        let mut req = PipelineRequest::new(
            Method::POST,
            format!("{}/auth-token-service/v1/login/enterCode", self.apis_base_url),
        )
        .with_account(account);
        req.security_token = Some(cookie);
        req.login_touchpoint = Some(LoginTouchpoint::QuickLoginOutbound);
        req.vietnam_override = vn_override;
        req.json_body = Some(json!({ "code": cleaned }));

        let resp = pipeline.execute(&req).await?;
        if resp.status != 200 {
            return Err(SamError::roblox_api(format!(
                "Outbound Quick Login enterCode failed with HTTP {}",
                resp.status
            )));
        }

        let info: EnterCodeResponse = serde_json::from_str(&resp.body).map_err(|err| {
            SamError::roblox_api(format!("Failed to parse enterCode response: {err}"))
        })?;
        Ok(OutboundDevicePrompt {
            code: cleaned,
            device_info: info.device_info,
            location: info.location,
            status: info.status,
        })
    }

    /// Outbound Step 2: Confirms device sign-in after the user reviews device and location details.
    /// Note: `VietnamLoginGuard` is already enforced in Step 1 (`enter_outbound_code`).
    pub async fn validate_outbound_code<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        account: &AccountRecord,
        code: &str,
        vn_override: Option<ContinueAnywayOnceToken>,
    ) -> SamResult<()> {
        let cookie = account.security_token.clone().ok_or_else(|| {
            SamError::invalid_input("Account requires an active session cookie for outbound Quick Login")
        })?;

        let mut req = PipelineRequest::new(
            Method::POST,
            format!("{}/auth-token-service/v1/login/validateCode", self.apis_base_url),
        )
        .with_account(account);
        req.security_token = Some(cookie);
        req.vietnam_override = vn_override;
        req.json_body = Some(json!({ "code": code.trim().to_ascii_uppercase() }));

        let resp = pipeline.execute(&req).await?;
        if resp.status != 200 {
            let snippet: String = resp.body.chars().take(180).collect();
            return Err(SamError::roblox_api(format!(
                "Outbound Quick Login validateCode failed with HTTP {} ({snippet})",
                resp.status
            )));
        }
        Ok(())
    }
}

fn push_roblox_login_headers(req: &mut PipelineRequest) {
    req.extra_headers.push(("Origin".to_owned(), "https://www.roblox.com".to_owned()));
    req.extra_headers.push(("Referer".to_owned(), "https://www.roblox.com/login".to_owned()));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::AccountLoginSource;
    use crate::proxy::{ProxyAssignmentResolver, ProxyRoutingPolicy, ReqwestTransportFactory};
    use crate::region::{GeoIpObservation, ProbeTransport, RegionVerdict};
    use std::sync::Arc;
    use wiremock::matchers::{method, path};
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
                    country_name: Some("Singapore".to_owned()),
                    provider: "mock".to_owned(),
                },
                used_one_time_override: false,
            })
        }
    }

    #[tokio::test]
    async fn completes_both_inbound_cookie_redemption_and_outbound_approval()
    -> Result<(), Box<dyn std::error::Error>> {
        let server = MockServer::start().await;

        Mock::given(method("POST"))
            .and(path("/auth-token-service/v1/login/create"))
            .respond_with(ResponseTemplate::new(200).set_body_string(
                r#"{"code":"AB12CD","privateKey":"priv-key-xyz","status":"Created","imagePath":"/v1/login/qr-code-image?key=priv-key-xyz&code=AB12CD"}"#,
            ))
            .mount(&server)
            .await;

        Mock::given(method("GET"))
            .and(path("/auth-token-service/v1/login/qr-code-image"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(vec![0x89, b'P', b'N', b'G']))
            .mount(&server)
            .await;

        Mock::given(method("POST"))
            .and(path("/auth-token-service/v1/login/status"))
            .respond_with(ResponseTemplate::new(200).set_body_string(
                r#"{"status":"Validated","accountName":"quick_user"}"#,
            ))
            .mount(&server)
            .await;

        Mock::given(method("POST"))
            .and(path("/v2/login"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header(
                        "set-cookie",
                        ".ROBLOSECURITY=_|WARNING:-DO-NOT-SHARE-THIS.|_QUICKLOGINCOOKIE; Path=/",
                    )
                    .set_body_string("{}"),
            )
            .mount(&server)
            .await;

        Mock::given(method("POST"))
            .and(path("/auth-token-service/v1/login/enterCode"))
            .respond_with(ResponseTemplate::new(200).set_body_string(
                r#"{"deviceInfo":"iPhone 16","location":"Singapore","status":"UserLinked"}"#,
            ))
            .mount(&server)
            .await;

        Mock::given(method("POST"))
            .and(path("/auth-token-service/v1/login/validateCode"))
            .respond_with(ResponseTemplate::new(200).set_body_string("{}"))
            .mount(&server)
            .await;

        let pipeline = RobloxHttpPipeline::new(
            Arc::new(ProxyAssignmentResolver::new(
                ProxyRoutingPolicy::AllowDirectFallback,
            )),
            Arc::new(ReqwestTransportFactory::new(5_000)),
            Arc::new(AllowAll),
            server.uri(),
            server.uri(),
        );
        let svc = QuickLoginService::new(server.uri(), server.uri());

        // Inbound flow fetches official QR PNG and redeems a real .ROBLOSECURITY cookie via /v2/login.
        let session = svc.create_inbound_session(&pipeline, None).await?;
        assert_eq!(session.code, "AB12CD");
        let qr_png = svc.fetch_qr_code_png(&pipeline, &session).await?;
        assert_eq!(&qr_png[..4], &[0x89, b'P', b'N', b'G']);
        let status = svc.poll_inbound_status(&pipeline, &session).await?;
        assert_eq!(status.status, "Validated");
        let cookie = svc.redeem_inbound_cookie(&pipeline, &session, None).await?;
        assert_eq!(
            cookie.expose_secret(),
            "_|WARNING:-DO-NOT-SHARE-THIS.|_QUICKLOGINCOOKIE"
        );

        // Outbound flow enters and validates another device's code.
        let mut acc = AccountRecord::new("host_acc", AccountLoginSource::Cookie);
        acc.security_token = Some(cookie);
        let prompt = svc
            .enter_outbound_code(&pipeline, &acc, "xy98zw", None)
            .await?;
        assert_eq!(prompt.code, "XY98ZW");
        assert_eq!(prompt.device_info, "iPhone 16");
        svc.validate_outbound_code(&pipeline, &acc, "xy98zw", None)
            .await?;
        Ok(())
    }
}
