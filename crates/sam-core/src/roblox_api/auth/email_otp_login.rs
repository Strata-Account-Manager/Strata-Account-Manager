//! Roblox Email One-Time Code (passwordless email OTP) authentication client with HBA intent binding.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-15): Initial EmailOtpLoginService supporting sendCodeForUser, validateCode, and EmailOtpSessionToken login with ECDSA P-256 HBA binding.

use crate::account::{AccountHealthStatus, AccountLoginSource, AccountRecord};
use crate::error::{ErrorCode, SamError, SamResult};
use crate::region::{ContinueAnywayOnceToken, LoginTouchpoint, RegionLoginGate};
use crate::roblox_api::auth::{AccountHealthEvaluator, AccountHealthReport};
use crate::roblox_api::pipeline::{BoundAuthTokenSigner, PipelineRequest, RobloxHttpPipeline};
use crate::security::HbaKeyPair;
use chrono::Utc;
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// Session metadata returned after requesting an email one-time code from Roblox.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmailOtpChallenge {
    /// Email address the one-time code was dispatched to.
    pub email: String,
    /// Opaque Roblox OTP session token required for code validation and login exchange.
    pub session_token: String,
}

#[derive(Debug, Deserialize)]
struct SendOtpResponse {
    #[serde(rename = "otpSessionToken", default)]
    otp_session_token: String,
}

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
struct RobloxErrEnvelope {
    #[serde(default)]
    errors: Vec<RobloxErrItem>,
}

#[derive(Debug, Deserialize)]
struct RobloxErrItem {
    #[serde(default)]
    code: i32,
    #[serde(default)]
    message: String,
}

/// Executes Roblox's official passwordless Email One-Time Code sign-in workflow.
pub struct EmailOtpLoginService {
    apis_base_url: String,
    auth_base_url: String,
    health_evaluator: AccountHealthEvaluator,
}

impl EmailOtpLoginService {
    /// Constructs a new Email OTP service targeting `apis_base_url`, `auth_base_url`, and `users_base_url`.
    pub fn new(
        apis_base_url: impl Into<String>,
        auth_base_url: impl Into<String>,
        users_base_url: impl Into<String>,
    ) -> Self {
        Self {
            apis_base_url: apis_base_url.into().trim_end_matches('/').to_owned(),
            auth_base_url: auth_base_url.into().trim_end_matches('/').to_owned(),
            health_evaluator: AccountHealthEvaluator::new(users_base_url),
        }
    }

    /// Requests Roblox to dispatch a 6-digit one-time login code to `email`.
    pub async fn send_code<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        email: &str,
        vn_override: Option<ContinueAnywayOnceToken>,
    ) -> SamResult<EmailOtpChallenge> {
        let cleaned = email.trim();
        if !cleaned.contains('@') || cleaned.len() < 5 {
            return Err(SamError::invalid_input(
                "Enter a valid email address linked to your Roblox account",
            ));
        }

        let mut req = PipelineRequest::new(
            Method::POST,
            format!("{}/otp-service/v1/sendCodeForUser", self.apis_base_url),
        );
        req.login_touchpoint = Some(LoginTouchpoint::EmailOtpLogin);
        req.vietnam_override = vn_override;
        req.extra_headers
            .push(("Origin".to_owned(), "https://www.roblox.com".to_owned()));
        req.extra_headers
            .push(("Referer".to_owned(), "https://www.roblox.com/login".to_owned()));
        req.json_body = Some(json!({
            "contactType": "Email",
            "messageVariant": "Default",
            "origin": "login",
            "contactValue": cleaned,
        }));

        let resp = pipeline.execute(&req).await?;
        if !(200..300).contains(&resp.status) {
            return Err(SamError::roblox_api(format_otp_error(
                "Failed sending Email OTP code",
                resp.status,
                &resp.body,
            )));
        }
        let parsed: SendOtpResponse = serde_json::from_str(&resp.body).map_err(|err| {
            SamError::roblox_api(format!("Unexpected Roblox Email OTP response JSON: {err}"))
        })?;
        if parsed.otp_session_token.trim().is_empty() {
            return Err(SamError::roblox_api(
                "Roblox did not return an otpSessionToken. Check the email address or use Isolated Browser.",
            ));
        }
        Ok(EmailOtpChallenge {
            email: cleaned.to_owned(),
            session_token: parsed.otp_session_token,
        })
    }

    /// Validates `code` against `challenge` and exchanges the verified OTP session for a live HBA-bound cookie.
    pub async fn verify_and_login<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        challenge: &EmailOtpChallenge,
        code: &str,
        account: &mut AccountRecord,
        vn_override: Option<ContinueAnywayOnceToken>,
    ) -> SamResult<AccountHealthReport> {
        let cleaned_code: String = code.chars().filter(|c| !c.is_whitespace()).collect();
        if cleaned_code.len() < 4 {
            return Err(SamError::invalid_input(
                "Enter the one-time verification code sent to your email",
            ));
        }

        let mut val_req = PipelineRequest::new(
            Method::POST,
            format!("{}/otp-service/v1/validateCode", self.apis_base_url),
        );
        val_req.account_id = Some(account.account_id);
        val_req.login_touchpoint = Some(LoginTouchpoint::EmailOtpLogin);
        val_req.vietnam_override = vn_override;
        val_req.extra_headers
            .push(("Origin".to_owned(), "https://www.roblox.com".to_owned()));
        val_req.extra_headers
            .push(("Referer".to_owned(), "https://www.roblox.com/login".to_owned()));
        val_req.json_body = Some(json!({
            "contactType": "Email",
            "origin": "login",
            "passCode": cleaned_code,
            "sessionToken": challenge.session_token,
        }));

        let val_resp = pipeline.execute(&val_req).await?;
        if !(200..300).contains(&val_resp.status) {
            return Err(SamError::roblox_api(format_otp_error(
                "Email OTP code verification failed",
                val_resp.status,
                &val_resp.body,
            )));
        }

        let hba_kp = HbaKeyPair::generate().ok();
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

        let mut login_req = PipelineRequest::new(Method::POST, format!("{}/v2/login", self.auth_base_url));
        login_req.account_id = Some(account.account_id);
        login_req.hba_private_key = hba_kp.as_ref().map(HbaKeyPair::to_pkcs8_base64);
        login_req.extra_headers
            .push(("Origin".to_owned(), "https://www.roblox.com".to_owned()));
        login_req.extra_headers
            .push(("Referer".to_owned(), "https://www.roblox.com/login".to_owned()));
        let mut body = json!({
            "ctype": "EmailOtpSessionToken",
            "cvalue": challenge.email,
            "password": challenge.session_token,
        });
        if let Some(sai) = sai_opt
            && let Ok(sai_val) = serde_json::to_value(sai)
            && let Some(obj) = body.as_object_mut()
        {
            obj.insert("secureAuthenticationIntent".to_owned(), sai_val);
        }
        login_req.json_body = Some(body);

        let resp = match pipeline.execute(&login_req).await {
            Ok(r) => r,
            Err(err) if err.code() == ErrorCode::InteractiveChallengeRequired => {
                return Err(SamError::interactive_challenge(format!(
                    "Roblox requested browser verification for Email OTP login: {}",
                    err.message()
                )));
            }
            Err(err) => return Err(err),
        };
        if resp.status != 200 {
            return Err(SamError::roblox_api(format_otp_error(
                "Email OTP login exchange rejected",
                resp.status,
                &resp.body,
            )));
        }

        let fresh_cookie = resp.rotated_security_token.ok_or_else(|| {
            SamError::roblox_api("Email OTP login succeeded without returning a session token")
        })?;
        account.apply_fresh_cookie(
            fresh_cookie,
            hba_kp.as_ref().map(HbaKeyPair::to_pkcs8_base64),
            &resp.response_cookies,
            None,
        );
        account.login_source = AccountLoginSource::EmailOneTimeCode;

        if let Ok(env) = serde_json::from_str::<LoginUserEnvelope>(&resp.body)
            && let Some(user) = env.user
        {
            account.user_id = Some(user.id);
            account.username = user.name;
            if !user.display_name.is_empty() {
                account.display_name = Some(user.display_name);
            }
        }

        let report = self.health_evaluator.evaluate(pipeline, account, None, None).await?;
        account.status = report.status;
        account.status_detail = report.detail.clone();
        let now = Utc::now();
        account.last_checked_utc = Some(now);
        if report.status == AccountHealthStatus::Valid {
            account.last_used_utc = Some(now);
        }
        if let Some(profile) = &report.profile {
            account.user_id = Some(profile.user_id);
            account.username = profile.username.clone();
            if !profile.display_name.is_empty() {
                account.display_name = Some(profile.display_name.clone());
            }
        }
        Ok(report)
    }
}

fn format_otp_error(prefix: &str, status: u16, body: &str) -> String {
    if let Ok(env) = serde_json::from_str::<RobloxErrEnvelope>(body)
        && let Some(first) = env.errors.into_iter().next()
        && !first.message.trim().is_empty()
    {
        return format!("{prefix} (HTTP {status}/{}): {}", first.code, first.message.trim());
    }
    format!("{prefix} (HTTP {status})")
}
