//! `AddOrChangeMailTool`: updates account email with seamless 2FA challenge replay and error mapping.
//!
//! @version 1.0.3
//! Changelog:
//! - 1.0.3 (2026-12-15): Add execute_with_password accepting optional current-password override, attach Origin/Referer headers, and extract exact Roblox error details.
//! - 1.0.2 (2026-12-14): Mark AddOrChangeMailTool as single-account only since email binding requires unique per-account verification.
//! - 1.0.1 (2026-12-14): Include isAdsAccount=false in email payload and align official Roblox email error code descriptions.
//! - 1.0.0 (2026-12-13): Initial AddOrChangeMailTool mapping Roblox email API error codes and replaying 2FA via RobloxHttpPipeline.

use crate::account::AccountRecord;
use crate::diagnostics::StructuredAuditLogger;
use crate::error::ErrorCode;
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::{
    PipelineRequest, RobloxHttpPipeline, extract_roblox_error_detail,
};
use crate::security::SecretString;
use crate::storage::VaultRepository;
use crate::tools::{
    CredentialRequirement, ToolCategory, ToolMetadata, ToolOutcome, enforce_credential_requirement,
};
use reqwest::Method;
use serde::Deserialize;
use serde_json::json;

/// Static metadata for `AddOrChangeMailTool`.
pub const ADD_MAIL_META: ToolMetadata = ToolMetadata {
    id: "add_or_change_mail",
    name: "Add or Change Email",
    description: "Links or changes the account email address with automatic CSRF and 2FA challenge replay.",
    category: ToolCategory::AccountSecurity,
    supports_batch: false,
    credential_requirement: CredentialRequirement::RequiresCookie,
};

#[derive(Debug, Deserialize)]
struct RobloxErrorsEnvelope {
    #[serde(default)]
    errors: Vec<RobloxApiErrorItem>,
}

#[derive(Debug, Deserialize)]
struct RobloxApiErrorItem {
    #[serde(default)]
    code: i32,
    #[serde(default)]
    message: String,
}

/// Adds or replaces an account's email address through [`RobloxHttpPipeline`].
pub struct AddOrChangeMailTool {
    accountsettings_base_url: String,
}

impl AddOrChangeMailTool {
    /// Creates a new `AddOrChangeMailTool` targeting `accountsettings_base_url`.
    pub fn new(accountsettings_base_url: impl Into<String>) -> Self {
        Self {
            accountsettings_base_url: accountsettings_base_url
                .into()
                .trim_end_matches('/')
                .to_owned(),
        }
    }

    /// Submits `POST /v1/email` with full CSRF and 2FA replay handled by `pipeline`.
    pub async fn execute<R: RegionLoginGate, V: VaultRepository>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        vault: Option<&V>,
        audit_logger: Option<&StructuredAuditLogger>,
        account: &mut AccountRecord,
        new_email: &str,
        skip_verification_email: bool,
    ) -> ToolOutcome {
        self.execute_with_password(
            pipeline,
            vault,
            audit_logger,
            account,
            new_email,
            skip_verification_email,
            None,
        )
        .await
    }

    /// Submits `POST /v1/email` with optional `current_password_override` when replacing an existing email.
    #[allow(clippy::too_many_arguments)]
    pub async fn execute_with_password<R: RegionLoginGate, V: VaultRepository>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        vault: Option<&V>,
        audit_logger: Option<&StructuredAuditLogger>,
        account: &mut AccountRecord,
        new_email: &str,
        skip_verification_email: bool,
        current_password_override: Option<&SecretString>,
    ) -> ToolOutcome {
        if let Err(popup) = enforce_credential_requirement(&ADD_MAIL_META, account, audit_logger) {
            return ToolOutcome::WarningPopup(popup);
        }

        let trimmed = new_email.trim();
        if trimmed.is_empty() || !trimmed.contains('@') {
            return ToolOutcome::Failed {
                reason: "Target email address is empty or malformed".to_owned(),
            };
        }

        let mut payload = json!({
            "emailAddress": trimmed,
            "skipVerificationEmail": skip_verification_email,
            "isAdsAccount": false,
        });
        let effective_pw = current_password_override
            .filter(|p| !p.is_empty())
            .or_else(|| account.password.as_ref().filter(|p| !p.is_empty()));
        if let Some(pw) = effective_pw {
            payload["password"] = serde_json::Value::String(pw.expose_secret().to_owned());
        }

        let mut req = PipelineRequest::new(
            Method::POST,
            format!("{}/v1/email", self.accountsettings_base_url),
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
            return ToolOutcome::Failed {
                reason: map_email_error(resp.status, &resp.body),
            };
        }

        account.email_masked = Some(trimmed.to_owned());
        account.email_verified = Some(false);
        if let Some(store) = vault
            && let Err(err) = store.upsert_atomic(account.clone()).await
        {
            return ToolOutcome::Failed {
                reason: format!("Updated email on Roblox but failed saving vault: {}", err.message()),
            };
        }

        ToolOutcome::Success {
            summary: format!("Email updated to '{trimmed}' (verification email dispatched)"),
            data: Some(json!({ "email": trimmed })),
        }
    }
}

fn map_email_error(status: u16, body: &str) -> String {
    let parsed_code = serde_json::from_str::<RobloxErrorsEnvelope>(body)
        .ok()
        .and_then(|e| e.errors.into_iter().next());

    match (status, parsed_code.as_ref().map(|e| e.code)) {
        (400, Some(8)) => "Incorrect current password supplied for email change (400/8)".to_owned(),
        (400, Some(9)) => "Invalid email address format rejected by Roblox (400/9)".to_owned(),
        (403, Some(2)) => "Email updates are currently disabled on this account (403/2)".to_owned(),
        (403, Some(3)) => "Too many accounts are already associated with this email address (403/3)".to_owned(),
        (409, Some(4)) => "This email address is already set as the account's current email (409/4)".to_owned(),
        (429, Some(6)) => "Too many email change attempts; wait before retrying (429/6)".to_owned(),
        (429, Some(7)) => "Verification email flood limit reached (429/7)".to_owned(),
        _ => match parsed_code {
            Some(err) if !err.message.is_empty() => {
                format!("Email change rejected (HTTP {status}/{}): {}", err.code, err.message)
            }
            _ => match extract_roblox_error_detail(body) {
                Some(detail) => format!("Email change rejected (HTTP {status}): {detail}"),
                None => format!("Email change rejected with HTTP {status}"),
            },
        },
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
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD as BASE64_STD;
    use std::sync::Arc;
    use wiremock::matchers::{header_exists, method, path};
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
    async fn changes_email_seamlessly_across_2fa_totp_challenge()
    -> Result<(), Box<dyn std::error::Error>> {
        let server = MockServer::start().await;
        let meta_b64 = BASE64_STD.encode(
            r#"{"userId":"555","challengeId":"mail-2fa","actionType":"EmailChange","mediaType":"Authenticator"}"#,
        );

        Mock::given(method("POST"))
            .and(path("/v1/email"))
            .respond_with(
                ResponseTemplate::new(403)
                    .insert_header("rblx-challenge-id", "outer-mail")
                    .insert_header("rblx-challenge-type", "twostepverification")
                    .insert_header("rblx-challenge-metadata", meta_b64.as_str()),
            )
            .up_to_n_times(1)
            .with_priority(2)
            .mount(&server)
            .await;

        Mock::given(method("POST"))
            .and(path("/v1/users/555/challenges/authenticator/verify"))
            .respond_with(
                ResponseTemplate::new(200).set_body_string(r#"{"verificationToken":"vtok-mail"}"#),
            )
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/challenge/v1/continue"))
            .respond_with(ResponseTemplate::new(200).set_body_string("{}"))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/v1/email"))
            .and(header_exists("rblx-challenge-id"))
            .respond_with(ResponseTemplate::new(200).set_body_string("{}"))
            .with_priority(1)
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
        let mut acc = AccountRecord::new("mail_user", AccountLoginSource::UserPass);
        acc.user_id = Some(555);
        acc.security_token = Some(SecretString::new("cookie-valid"));
        acc.password = Some(SecretString::new("Pass123!"));
        acc.totp_secret = Some(SecretString::new("123456"));

        let tool = AddOrChangeMailTool::new(server.uri());
        let outcome = tool
            .execute::<AllowAll, crate::storage::AtomicVaultStore>(
                &pipeline,
                None,
                None,
                &mut acc,
                "new@example.com",
                false,
            )
            .await;
        assert!(outcome.is_success());
        assert_eq!(acc.email_masked.as_deref(), Some("new@example.com"));
        Ok(())
    }
}
