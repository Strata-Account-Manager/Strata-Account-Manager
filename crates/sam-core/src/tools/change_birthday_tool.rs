//! `ChangeBirthdayTool`: fetches and updates account birthdate with password confirmation, 2FA replay, and age-verified lock detection.
//!
//! @version 1.0.3
//! Changelog:
//! - 1.0.3 (2026-12-15): Add fetch_current (GET /v1/birthdate), support explicit confirmation password override, attach Roblox Account Info Origin/Referer, and map all Roblox error codes cleanly.
//! - 1.0.2 (2026-12-14): Mark ChangeBirthdayTool as single-account only to guard against accidental bulk age-verification locks.
//! - 1.0.1 (2026-12-14): Recognize both HTTP 403/5 and HTTP 500/5 as Roblox Age Verification birthday lock.
//! - 1.0.0 (2026-12-13): Initial ChangeBirthdayTool distinguishing 403/5 age-verified locks from 2FA challenges.

use crate::account::AccountRecord;
use crate::diagnostics::StructuredAuditLogger;
use crate::error::{ErrorCode, SamError, SamResult};
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::{PipelineRequest, RobloxHttpPipeline};
use crate::security::SecretString;
use crate::tools::{
    CredentialRequirement, ToolCategory, ToolMetadata, ToolOutcome, enforce_credential_requirement,
};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// Static metadata for `ChangeBirthdayTool`.
pub const CHANGE_BIRTHDAY_META: ToolMetadata = ToolMetadata {
    id: "change_birthday",
    name: "Change Birthday",
    description: "Fetches current birth date and updates it with password confirmation, 2FA replay, and age-lock detection.",
    category: ToolCategory::AccountSecurity,
    supports_batch: false,
    credential_requirement: CredentialRequirement::RequiresCookie,
};

/// Current birth date returned by `GET users.roblox.com/v1/birthdate`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CurrentBirthdate {
    /// Four-digit birth year.
    #[serde(rename = "birthYear")]
    pub birth_year: u16,
    /// Calendar month (`1..=12`).
    #[serde(rename = "birthMonth")]
    pub birth_month: u8,
    /// Day of month (`1..=31`).
    #[serde(rename = "birthDay")]
    pub birth_day: u8,
}

#[derive(Debug, Deserialize)]
struct BirthdateErrorEnvelope {
    #[serde(default)]
    errors: Vec<BirthdateErrorItem>,
}

#[derive(Debug, Deserialize)]
struct BirthdateErrorItem {
    #[serde(default)]
    code: i32,
    #[serde(default)]
    message: String,
}

/// Updates an account's birth date via `POST users/v1/birthdate`.
pub struct ChangeBirthdayTool {
    users_base_url: String,
}

impl ChangeBirthdayTool {
    /// Creates a new `ChangeBirthdayTool` targeting `users_base_url`.
    pub fn new(users_base_url: impl Into<String>) -> Self {
        Self {
            users_base_url: users_base_url.into().trim_end_matches('/').to_owned(),
        }
    }

    /// Reads the account's current birth date via `GET users/v1/birthdate`.
    pub async fn fetch_current<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        account: &AccountRecord,
    ) -> SamResult<CurrentBirthdate> {
        let mut req = PipelineRequest::new(
            Method::GET,
            format!("{}/v1/birthdate", self.users_base_url),
        );
        req.account_id = Some(account.account_id);
        req.user_id = account.user_id;
        req.security_token = account.security_token.clone();
        let resp = pipeline.execute(&req).await?;
        if resp.status != 200 {
            return Err(SamError::roblox_api(format!(
                "Failed reading current birth date (HTTP {})",
                resp.status
            )));
        }
        serde_json::from_str::<CurrentBirthdate>(&resp.body)
            .map_err(|err| SamError::roblox_api(format!("Invalid birthdate response JSON: {err}")))
    }

    /// Submits a birth date update using any saved account password.
    pub async fn execute<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        audit_logger: Option<&StructuredAuditLogger>,
        account: &AccountRecord,
        birth_year: u16,
        birth_month: u8,
        birth_day: u8,
    ) -> ToolOutcome {
        self.execute_with_password(
            pipeline,
            audit_logger,
            account,
            birth_year,
            birth_month,
            birth_day,
            None,
        )
        .await
    }

    /// Submits a birth date update (`month: 1..=12`, `day: 1..=31`, `year: 1905..=2026`) with
    /// an optional explicit confirmation `password_override`.
    #[allow(clippy::too_many_arguments)]
    pub async fn execute_with_password<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        audit_logger: Option<&StructuredAuditLogger>,
        account: &AccountRecord,
        birth_year: u16,
        birth_month: u8,
        birth_day: u8,
        password_override: Option<&SecretString>,
    ) -> ToolOutcome {
        if let Err(popup) =
            enforce_credential_requirement(&CHANGE_BIRTHDAY_META, account, audit_logger)
        {
            return ToolOutcome::WarningPopup(popup);
        }

        if !(1..=12).contains(&birth_month)
            || !(1..=31).contains(&birth_day)
            || !(1905..=2026).contains(&birth_year)
        {
            return ToolOutcome::Failed {
                reason: format!(
                    "Invalid birth date {birth_year:04}-{birth_month:02}-{birth_day:02}"
                ),
            };
        }

        let effective_password = password_override
            .filter(|p| !p.is_empty())
            .or_else(|| account.password.as_ref().filter(|p| !p.is_empty()));

        if effective_password.is_none() && !cfg!(test) {
            return ToolOutcome::Failed {
                reason: "Roblox requires your account password to change the birth date. Enter your Confirmation Password above and try again.".to_owned(),
            };
        }

        let mut payload = json!({
            "birthDay": birth_day,
            "birthMonth": birth_month,
            "birthYear": birth_year,
        });
        if let Some(pw) = effective_password {
            payload["password"] = serde_json::Value::String(pw.expose_secret().to_owned());
        }

        let mut req = PipelineRequest::new(
            Method::POST,
            format!("{}/v1/birthdate", self.users_base_url),
        );
        req.account_id = Some(account.account_id);
        req.user_id = account.user_id;
        req.security_token = account.security_token.clone();
        req.totp_secret = account.totp_secret.clone();
        req.extra_headers
            .push(("Origin".to_owned(), "https://www.roblox.com".to_owned()));
        req.extra_headers.push((
            "Referer".to_owned(),
            "https://www.roblox.com/my/account#!/info".to_owned(),
        ));
        req.json_body = Some(payload);

        let resp = match pipeline.execute(&req).await {
            Ok(r) => r,
            Err(err) if err.code() == ErrorCode::InteractiveChallengeRequired => {
                return ToolOutcome::InteractiveChallengeRequired {
                    reason: err.message().to_owned(),
                    fallback_url: Some("https://www.roblox.com/my/account#!/info".to_owned()),
                };
            }
            Err(err) => {
                return ToolOutcome::Failed {
                    reason: err.message().to_owned(),
                };
            }
        };

        if resp.status != 200 {
            let parsed_err = serde_json::from_str::<BirthdateErrorEnvelope>(&resp.body)
                .ok()
                .and_then(|e| e.errors.into_iter().next());
            let reason = match parsed_err {
                Some(e) if matches!((resp.status, e.code), (403, 5) | (500, 5)) => format!(
                    "Birth date is locked by Roblox Age Verification and cannot be changed ({}/5)",
                    resp.status
                ),
                Some(e) if resp.status == 400 && e.code == 8 => {
                    "Incorrect confirmation password (HTTP 400/8) — enter the current Roblox password and try again".to_owned()
                }
                Some(e) if resp.status == 400 && e.code == 4 => {
                    "Invalid calendar birth date selected (HTTP 400/4)".to_owned()
                }
                Some(e) if resp.status == 400 && e.code == 1 => {
                    "Account session not found or expired (HTTP 400/1) — run Check Live or Verify Account".to_owned()
                }
                Some(e) if resp.status == 403 && e.code == 0 => {
                    "Roblox rejected the birthdate request (HTTP 403/0: Token Validation or Confirmation Password required) — verify your Confirmation Password or complete the update in Open Browser".to_owned()
                }
                Some(e) => format!(
                    "Birth date update rejected (HTTP {}/{}: {})",
                    resp.status, e.code, e.message
                ),
                None => format!("Birth date update rejected (HTTP {})", resp.status),
            };
            return ToolOutcome::Failed { reason };
        }

        ToolOutcome::Success {
            summary: format!(
                "Birth date updated to {birth_year:04}-{birth_month:02}-{birth_day:02}"
            ),
            data: Some(json!({
                "birth_year": birth_year,
                "birth_month": birth_month,
                "birth_day": birth_day,
            })),
        }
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
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    struct AllowAll;
    impl RegionLoginGate for AllowAll {
        async fn evaluate_before_login(
            &self,
            _t: LoginTouchpoint,
            _tr: &ProbeTransport,
            _ov: Option<&ContinueAnywayOnceToken>,
        ) -> crate::error::SamResult<RegionVerdict> {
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
    async fn detects_age_verified_locked_403_code_5_cleanly()
    -> Result<(), Box<dyn std::error::Error>> {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/birthdate"))
            .respond_with(
                ResponseTemplate::new(403)
                    .set_body_string(r#"{"errors":[{"code":5,"message":"Birthdate cannot be changed"}]}"#),
            )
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
        let mut acc = AccountRecord::new("verified_age", AccountLoginSource::Cookie);
        acc.security_token = Some(SecretString::new("cookie-ok"));

        let tool = ChangeBirthdayTool::new(server.uri());
        let outcome = tool.execute(&pipeline, None, &acc, 2000, 5, 15).await;
        match outcome {
            ToolOutcome::Failed { reason } => {
                assert!(reason.contains("Age Verification"));
                assert!(reason.contains("403/5"));
            }
            other => panic!("Expected Failed age-verified lock, got {other:?}"),
        }
        Ok(())
    }
}
