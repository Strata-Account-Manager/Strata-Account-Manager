//! `ChangeBirthdayTool`: updates account birthdate with 2FA replay and age-verified lock detection.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-14): Mark ChangeBirthdayTool as single-account only to guard against accidental bulk age-verification locks.
//! - 1.0.1 (2026-12-14): Recognize both HTTP 403/5 and HTTP 500/5 as Roblox Age Verification birthday lock.
//! - 1.0.0 (2026-12-13): Initial ChangeBirthdayTool distinguishing 403/5 age-verified locks from 2FA challenges.

use crate::account::AccountRecord;
use crate::diagnostics::StructuredAuditLogger;
use crate::error::ErrorCode;
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::{PipelineRequest, RobloxHttpPipeline};
use crate::tools::{
    CredentialRequirement, ToolCategory, ToolMetadata, ToolOutcome, enforce_credential_requirement,
};
use reqwest::Method;
use serde::Deserialize;
use serde_json::json;

/// Static metadata for `ChangeBirthdayTool`.
pub const CHANGE_BIRTHDAY_META: ToolMetadata = ToolMetadata {
    id: "change_birthday",
    name: "Change Birthday",
    description: "Updates the account birth date with automatic 2FA challenge replay and age-verification lock detection.",
    category: ToolCategory::AccountSecurity,
    supports_batch: false,
    credential_requirement: CredentialRequirement::RequiresCookie,
};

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

    /// Submits a birth date update (`month: 1..=12`, `day: 1..=31`, `year: 1920..=2020`).
    pub async fn execute<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        audit_logger: Option<&StructuredAuditLogger>,
        account: &AccountRecord,
        birth_year: u16,
        birth_month: u8,
        birth_day: u8,
    ) -> ToolOutcome {
        if let Err(popup) =
            enforce_credential_requirement(&CHANGE_BIRTHDAY_META, account, audit_logger)
        {
            return ToolOutcome::WarningPopup(popup);
        }

        if !(1..=12).contains(&birth_month)
            || !(1..=31).contains(&birth_day)
            || !(1920..=2024).contains(&birth_year)
        {
            return ToolOutcome::Failed {
                reason: format!(
                    "Invalid birth date {birth_year:04}-{birth_month:02}-{birth_day:02}"
                ),
            };
        }

        let mut payload = json!({
            "birthDay": birth_day,
            "birthMonth": birth_month,
            "birthYear": birth_year,
        });
        if let Some(pw) = account.password.as_ref().filter(|p| !p.is_empty()) {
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

        if matches!(resp.status, 403 | 500)
            && let Ok(env) = serde_json::from_str::<BirthdateErrorEnvelope>(&resp.body)
            && let Some(first) = env.errors.first()
            && first.code == 5
        {
            return ToolOutcome::Failed {
                reason: format!(
                    "Birth date is locked by Roblox Age Verification and cannot be changed ({}/5)",
                    resp.status
                ),
            };
        }

        if resp.status != 200 {
            let detail = serde_json::from_str::<BirthdateErrorEnvelope>(&resp.body)
                .ok()
                .and_then(|e| e.errors.into_iter().next())
                .map(|e| format!("HTTP {}/{}: {}", resp.status, e.code, e.message))
                .unwrap_or_else(|| format!("HTTP {}", resp.status));
            return ToolOutcome::Failed {
                reason: format!("Birth date update rejected ({detail})"),
            };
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
