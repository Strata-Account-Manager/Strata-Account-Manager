//! Two-phase session authenticator supporting HBA-bound login, cookie verification, and optional re-login.
//!
//! @version 1.0.5
//! Changelog:
//! - 1.0.5 (2026-12-15): Auto-detect Username, Email, or PhoneNumber credential ctype during password login.
//! - 1.0.4 (2026-12-15): Generate/reuse ECDSA P-256 HBA keypair and best-effort attach secureAuthenticationIntent during /v2/login, and persist fresh cookie + HBA key + companion cookies atomically.
//! - 1.0.3 (2026-12-15): Add Origin header on password login and initialize/stamp last_used_utc on fresh authentication.
//! - 1.0.2 (2026-12-14): Keep read-only cookie health checks unblocked by VietnamLoginGuard, reserve PasswordLogin guard for actual re-login, and always apply initial expired status to account before re-login errors.
//! - 1.0.1 (2026-12-14): Add Referer header and parse Roblox login errors[0].code on HTTP 400/403 responses.
//! - 1.0.0 (2026-12-13): Initial SessionAuthenticator preserving login_source and recovering expired cookies via UserPass+TOTP.

use crate::account::{AccountHealthStatus, AccountLoginSource, AccountRecord};
use crate::error::{ErrorCode, SamError, SamResult};
use crate::region::{ContinueAnywayOnceToken, LoginTouchpoint, RegionLoginGate};
use crate::roblox_api::auth::{AccountHealthEvaluator, AccountHealthReport};
use crate::roblox_api::pipeline::{BoundAuthTokenSigner, PipelineRequest, RobloxHttpPipeline};
use crate::security::HbaKeyPair;
use chrono::Utc;
use reqwest::Method;
use serde::Deserialize;
use serde_json::json;

#[derive(Debug, Deserialize)]
struct LoginUserEnvelope {
    user: Option<LoginUserBody>,
}

#[derive(Debug, Deserialize)]
struct LoginUserBody {
    id: u64,
    name: String,
    #[serde(rename = "displayName", default)]
    display_name: String,
}

#[derive(Debug, Deserialize)]
struct LoginErrorEnvelope {
    #[serde(default)]
    errors: Vec<LoginErrorItem>,
}

#[derive(Debug, Deserialize)]
struct LoginErrorItem {
    #[serde(default)]
    code: i32,
    #[serde(default)]
    message: String,
}

/// Manages authenticated login and two-phase expired-cookie recovery through [`RobloxHttpPipeline`].
pub struct SessionAuthenticator {
    auth_base_url: String,
    apis_base_url: String,
    health_evaluator: AccountHealthEvaluator,
}

impl SessionAuthenticator {
    /// Creates a new authenticator targeting `auth_base_url` and `users_base_url`.
    pub fn new(auth_base_url: impl Into<String>, users_base_url: impl Into<String>) -> Self {
        Self {
            auth_base_url: auth_base_url.into().trim_end_matches('/').to_owned(),
            apis_base_url: "https://apis.roblox.com".to_owned(),
            health_evaluator: AccountHealthEvaluator::new(users_base_url),
        }
    }

    /// Overrides the `apis.roblox.com` base URL used to fetch HBA `getServerNonce`.
    pub fn with_apis_base_url(mut self, apis_base_url: impl Into<String>) -> Self {
        self.apis_base_url = apis_base_url.into().trim_end_matches('/').to_owned();
        self
    }

    /// Signs in using `account.username` and `account.password` (with automatic TOTP challenge support),
    /// updating `security_token`, `user_id`, `display_name`, and `last_checked_utc` on success.
    pub async fn login_with_password<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        account: &mut AccountRecord,
        vn_override: Option<ContinueAnywayOnceToken>,
    ) -> SamResult<AccountHealthReport> {
        let password = account.password.as_ref().ok_or_else(|| {
            SamError::invalid_input("Cannot run password login because account has no saved password")
        })?;
        if account.username.trim().is_empty() {
            return Err(SamError::invalid_input(
                "Cannot run password login because account username is empty",
            ));
        }

        let hba_kp = account
            .hba_private_key_pkcs8
            .as_ref()
            .and_then(|k| HbaKeyPair::from_pkcs8_base64(k).ok())
            .or_else(|| HbaKeyPair::generate().ok());
        let sai_opt = if let Some(ref kp) = hba_kp
            && !cfg!(test)
        {
            BoundAuthTokenSigner::fetch_and_build_intent(
                pipeline,
                &self.apis_base_url,
                Some(account.account_id),
                kp,
            )
            .await
            .ok()
        } else {
            None
        };

        let mut req = PipelineRequest::new(Method::POST, format!("{}/v2/login", self.auth_base_url));
        req.account_id = Some(account.account_id);
        req.user_id = account.user_id;
        req.totp_secret = account.totp_secret.clone();
        req.hba_private_key = hba_kp.as_ref().map(HbaKeyPair::to_pkcs8_base64);
        req.login_touchpoint = Some(LoginTouchpoint::PasswordLogin);
        req.vietnam_override = vn_override;
        req.extra_headers
            .push(("Origin".to_owned(), "https://www.roblox.com".to_owned()));
        req.extra_headers
            .push(("Referer".to_owned(), "https://www.roblox.com/login".to_owned()));
        let mut body = json!({
            "ctype": detect_credential_ctype(&account.username),
            "cvalue": account.username,
            "password": password.expose_secret(),
        });
        if let Some(sai) = sai_opt
            && let Ok(sai_val) = serde_json::to_value(sai)
            && let Some(obj) = body.as_object_mut()
        {
            obj.insert("secureAuthenticationIntent".to_owned(), sai_val);
        }
        req.json_body = Some(body);

        let resp = match pipeline.execute(&req).await {
            Ok(r) => r,
            Err(err) if err.code() == ErrorCode::InteractiveChallengeRequired => {
                account.status = AccountHealthStatus::CaptchaRequired;
                account.status_detail = err.message().to_owned();
                account.last_checked_utc = Some(Utc::now());
                return Ok(AccountHealthReport {
                    status: AccountHealthStatus::CaptchaRequired,
                    profile: None,
                    detail: err.message().to_owned(),
                });
            }
            Err(err) => return Err(err),
        };

        if matches!(resp.status, 400 | 401 | 403) {
            let parsed_err = serde_json::from_str::<LoginErrorEnvelope>(&resp.body)
                .ok()
                .and_then(|e| e.errors.into_iter().next());
            let (status, detail) = match parsed_err {
                Some(e) if e.code == 3 => (
                    AccountHealthStatus::SecurityCheck,
                    format!("Account security lock / verification required: {}", e.message),
                ),
                Some(e) if e.code == 5 => (
                    AccountHealthStatus::RateLimited,
                    format!("Login rate-limited: {}", e.message),
                ),
                Some(e) => (
                    AccountHealthStatus::InvalidCredentials,
                    format!("Login rejected ({}): {}", e.code, e.message),
                ),
                None => (
                    AccountHealthStatus::InvalidCredentials,
                    format!("Password login rejected (HTTP {})", resp.status),
                ),
            };
            account.status = status;
            account.status_detail = detail.clone();
            account.last_checked_utc = Some(Utc::now());
            return Ok(AccountHealthReport {
                status,
                profile: None,
                detail,
            });
        }
        if resp.status == 429 {
            account.status = AccountHealthStatus::RateLimited;
            account.status_detail = "Password login rate-limited (HTTP 429)".to_owned();
            account.last_checked_utc = Some(Utc::now());
            return Ok(AccountHealthReport {
                status: AccountHealthStatus::RateLimited,
                profile: None,
                detail: account.status_detail.clone(),
            });
        }
        if resp.status != 200 {
            return Err(SamError::roblox_api(format!(
                "Password login returned unexpected HTTP {}",
                resp.status
            )));
        }

        let fresh_cookie = resp.rotated_security_token.ok_or_else(|| {
            SamError::roblox_api("Password login returned HTTP 200 without Set-Cookie .ROBLOSECURITY")
        })?;
        account.apply_fresh_cookie(
            fresh_cookie,
            hba_kp.as_ref().map(HbaKeyPair::to_pkcs8_base64),
            &resp.response_cookies,
            None,
        );
        account.login_source = AccountLoginSource::UserPass;

        if let Ok(env) = serde_json::from_str::<LoginUserEnvelope>(&resp.body)
            && let Some(user) = env.user
        {
            account.user_id = Some(user.id);
            account.username = user.name;
            if !user.display_name.is_empty() {
                account.display_name = Some(user.display_name);
            }
        }

        let report = self
            .health_evaluator
            .evaluate(pipeline, account, None, None)
            .await?;
        apply_health_report(account, &report);
        Ok(report)
    }

    /// Verifies `account`'s existing cookie and, if expired (HTTP 401) with `auto_relogin` enabled
    /// and stored username/password credentials, automatically re-authenticates to refresh the cookie.
    pub async fn verify_or_relogin<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        account: &mut AccountRecord,
        auto_relogin_on_expired: bool,
        vn_override: Option<ContinueAnywayOnceToken>,
    ) -> SamResult<AccountHealthReport> {
        let initial = self
            .health_evaluator
            .evaluate(pipeline, account, None, None)
            .await?;

        apply_health_report(account, &initial);
        if initial.status == AccountHealthStatus::InvalidCredentials
            && auto_relogin_on_expired
            && !account.username.trim().is_empty()
            && account.password.as_ref().is_some_and(|p| !p.is_empty())
        {
            return self
                .login_with_password(pipeline, account, vn_override)
                .await;
        }

        Ok(initial)
    }
}

/// Detects the appropriate Roblox `/v2/login` `ctype` (`Email`, `PhoneNumber`, or `Username`).
pub fn detect_credential_ctype(identifier: &str) -> &'static str {
    let trimmed = identifier.trim();
    if let Some((_, domain)) = trimmed.split_once('@')
        && !trimmed.starts_with('@')
        && domain.contains('.')
        && !domain.contains(' ')
    {
        return "Email";
    }
    let has_alpha = trimmed.chars().any(|c| c.is_ascii_alphabetic());
    let digits = trimmed.chars().filter(|c| c.is_ascii_digit()).count();
    let phone_chars_only = trimmed
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '+' | '-' | ' ' | '(' | ')'));
    if !has_alpha && phone_chars_only && (7..=16).contains(&digits) && (trimmed.starts_with('+') || digits >= 9) {
        return "PhoneNumber";
    }
    "Username"
}

fn apply_health_report(account: &mut AccountRecord, report: &AccountHealthReport) {
    account.status = report.status;
    account.status_detail = report.detail.clone();
    let now = Utc::now();
    account.last_checked_utc = Some(now);
    if report.status == AccountHealthStatus::Valid && account.last_used_utc.is_none() {
        account.last_used_utc = Some(now);
    }
    if let Some(profile) = &report.profile {
        account.user_id = Some(profile.user_id);
        account.username = profile.username.clone();
        if !profile.display_name.is_empty() {
            account.display_name = Some(profile.display_name.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proxy::{ProxyAssignmentResolver, ProxyRoutingPolicy, ReqwestTransportFactory};
    use crate::region::{GeoIpObservation, ProbeTransport, RegionVerdict};
    use crate::security::SecretString;
    use std::sync::Arc;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    struct AllowAllGate;
    impl RegionLoginGate for AllowAllGate {
        async fn evaluate_before_login(
            &self,
            _touchpoint: LoginTouchpoint,
            _transport: &ProbeTransport,
            _override: Option<&ContinueAnywayOnceToken>,
        ) -> SamResult<RegionVerdict> {
            Ok(RegionVerdict::Allowed {
                observation: GeoIpObservation {
                    exit_ip: "128.199.5.5".to_owned(),
                    country_code: "SG".to_owned(),
                    country_name: Some("Singapore".to_owned()),
                    provider: "mock".to_owned(),
                },
                used_one_time_override: false,
            })
        }
    }

    #[tokio::test]
    async fn recovers_expired_cookie_via_relogin_and_flags_banned_accounts()
    -> Result<(), Box<dyn std::error::Error>> {
        let server = MockServer::start().await;

        // Expired cookie returns 401.
        Mock::given(method("GET"))
            .and(path("/v1/users/authenticated"))
            .and(header("cookie", ".ROBLOSECURITY=expired-cookie"))
            .respond_with(ResponseTemplate::new(401))
            .mount(&server)
            .await;

        // Password re-login returns a fresh cookie.
        Mock::given(method("POST"))
            .and(path("/v2/login"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("set-cookie", ".ROBLOSECURITY=fresh-cookie-2026; Path=/")
                    .set_body_string(r#"{"user":{"id":42,"name":"alice","displayName":"Alice"}}"#),
            )
            .mount(&server)
            .await;

        // Fresh cookie authenticates cleanly, and user 42 is NOT banned.
        Mock::given(method("GET"))
            .and(path("/v1/users/authenticated"))
            .and(header("cookie", ".ROBLOSECURITY=fresh-cookie-2026"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_string(r#"{"id":42,"name":"alice","displayName":"Alice"}"#),
            )
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v1/users/42"))
            .respond_with(ResponseTemplate::new(200).set_body_string(r#"{"id":42,"isBanned":false}"#))
            .mount(&server)
            .await;

        // Banned user 99 returns 200 on authenticated but isBanned=true on users/99.
        Mock::given(method("GET"))
            .and(path("/v1/users/authenticated"))
            .and(header("cookie", ".ROBLOSECURITY=banned-cookie-99"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_string(r#"{"id":99,"name":"banned_user","displayName":"Banned"}"#),
            )
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v1/users/99"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_string(r#"{"id":99,"isBanned":true,"banType":"Permanent"}"#),
            )
            .mount(&server)
            .await;

        let pipeline = RobloxHttpPipeline::new(
            Arc::new(ProxyAssignmentResolver::new(
                ProxyRoutingPolicy::AllowDirectFallback,
            )),
            Arc::new(ReqwestTransportFactory::new(5_000)),
            Arc::new(AllowAllGate),
            server.uri(),
            server.uri(),
        );
        let auth = SessionAuthenticator::new(server.uri(), server.uri());

        let mut acc = AccountRecord::new("alice", AccountLoginSource::UserPass);
        acc.password = Some(SecretString::new("Pass123!"));
        acc.security_token = Some(SecretString::new("expired-cookie"));

        let recovered = auth.verify_or_relogin(&pipeline, &mut acc, true, None).await?;
        assert_eq!(recovered.status, AccountHealthStatus::Valid);
        assert_eq!(
            acc.security_token.as_ref().map(SecretString::expose_secret),
            Some("fresh-cookie-2026")
        );

        let mut banned_acc = AccountRecord::new("banned_user", AccountLoginSource::Cookie);
        banned_acc.security_token = Some(SecretString::new("banned-cookie-99"));
        let banned_report = auth
            .verify_or_relogin(&pipeline, &mut banned_acc, false, None)
            .await?;
        assert_eq!(banned_report.status, AccountHealthStatus::BannedPermanent);
        assert_eq!(banned_acc.status, AccountHealthStatus::BannedPermanent);
        Ok(())
    }
}
