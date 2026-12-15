//! `SignOutOtherSessionsTool`: invalidates all other sessions and persists the re-issued cookie.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-15): Add Origin/Referer headers, fallback to www.roblox.com/authentication/signoutfromallsessionsandreauthenticate, extract Roblox error details, and update last_used_utc on rotation.
//! - 1.0.1 (2026-12-14): Propagate InteractiveChallengeRequired with Roblox security fallback URL.
//! - 1.0.0 (2026-12-13): Initial SignOutOtherSessionsTool capturing rotated .ROBLOSECURITY into VaultRepository.

use crate::account::AccountRecord;
use crate::diagnostics::StructuredAuditLogger;
use crate::error::ErrorCode;
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::{
    PipelineRequest, RobloxHttpPipeline, extract_roblox_error_detail,
};
use crate::storage::VaultRepository;
use crate::tools::{
    CredentialRequirement, ToolCategory, ToolMetadata, ToolOutcome, enforce_credential_requirement,
};
use chrono::Utc;
use reqwest::Method;
use serde_json::json;

/// Static metadata for `SignOutOtherSessionsTool`.
pub const SIGNOUT_OTHER_SESSIONS_META: ToolMetadata = ToolMetadata {
    id: "signout_other_sessions",
    name: "Sign Out Other Sessions",
    description: "Invalidates all other active Roblox sessions and updates the vault with the refreshed cookie.",
    category: ToolCategory::AccountSecurity,
    supports_batch: true,
    credential_requirement: CredentialRequirement::RequiresCookie,
};

/// Signs out all other sessions and re-authenticates the active session cookie.
pub struct SignOutOtherSessionsTool {
    auth_base_url: String,
}

impl SignOutOtherSessionsTool {
    /// Creates a new `SignOutOtherSessionsTool` targeting `auth_base_url`.
    pub fn new(auth_base_url: impl Into<String>) -> Self {
        Self {
            auth_base_url: auth_base_url.into().trim_end_matches('/').to_owned(),
        }
    }

    /// Calls `POST /v1/logoutfromallsessionsandreauthenticate` and updates `account.security_token`.
    pub async fn execute<R: RegionLoginGate, V: VaultRepository>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        vault: Option<&V>,
        audit_logger: Option<&StructuredAuditLogger>,
        account: &mut AccountRecord,
    ) -> ToolOutcome {
        if let Err(popup) =
            enforce_credential_requirement(&SIGNOUT_OTHER_SESSIONS_META, account, audit_logger)
        {
            return ToolOutcome::WarningPopup(popup);
        }

        let mut req = PipelineRequest::new(
            Method::POST,
            format!(
                "{}/v1/logoutfromallsessionsandreauthenticate",
                self.auth_base_url
            ),
        );
        req.account_id = Some(account.account_id);
        req.user_id = account.user_id;
        req.security_token = account.security_token.clone();
        req.totp_secret = account.totp_secret.clone();
        req.extra_headers
            .push(("Origin".to_owned(), "https://www.roblox.com".to_owned()));
        req.extra_headers.push((
            "Referer".to_owned(),
            "https://www.roblox.com/my/account#!/security".to_owned(),
        ));
        req.json_body = Some(json!({}));

        let mut resp = match pipeline.execute(&req).await {
            Ok(r) => r,
            Err(err) if err.code() == ErrorCode::InteractiveChallengeRequired => {
                return ToolOutcome::InteractiveChallengeRequired {
                    reason: err.message().to_owned(),
                    fallback_url: Some("https://www.roblox.com/my/account#!/security".to_owned()),
                };
            }
            Err(err) => {
                return ToolOutcome::Failed {
                    reason: err.message().to_owned(),
                };
            }
        };

        // Fallback to Roblox web endpoint if auth.roblox.com route returns 404/405/410.
        if matches!(resp.status, 404 | 405 | 410) && self.auth_base_url.contains("roblox.com") {
            let mut www_req = PipelineRequest::new(
                Method::POST,
                "https://www.roblox.com/authentication/signoutfromallsessionsandreauthenticate",
            );
            www_req.account_id = Some(account.account_id);
            www_req.user_id = account.user_id;
            www_req.security_token = account.security_token.clone();
            www_req.totp_secret = account.totp_secret.clone();
            www_req
                .extra_headers
                .push(("Origin".to_owned(), "https://www.roblox.com".to_owned()));
            www_req
                .extra_headers
                .push(("Referer".to_owned(), "https://www.roblox.com/".to_owned()));
            www_req.raw_body = Some(("application/x-www-form-urlencoded".to_owned(), Vec::new()));
            if let Ok(fallback_resp) = pipeline.execute(&www_req).await {
                resp = fallback_resp;
            }
        }

        if resp.status != 200 {
            let detail = extract_roblox_error_detail(&resp.body)
                .map(|d| format!(" — {d}"))
                .unwrap_or_default();
            return ToolOutcome::Failed {
                reason: format!("Sign-out other sessions returned HTTP {}{detail}", resp.status),
            };
        }

        let cookie_rotated = resp.rotated_security_token.is_some();
        if let Some(fresh_cookie) = resp.rotated_security_token {
            account.security_token = Some(fresh_cookie);
            account.last_used_utc = Some(Utc::now());
        }

        if let Some(store) = vault
            && let Err(err) = store.upsert_atomic(account.clone()).await
        {
            return ToolOutcome::Failed {
                reason: format!("Signed out sessions but failed saving vault: {}", err.message()),
            };
        }

        ToolOutcome::Success {
            summary: format!("Signed out all other sessions (cookie rotated: {cookie_rotated})"),
            data: Some(json!({ "cookie_rotated": cookie_rotated })),
        }
    }
}
