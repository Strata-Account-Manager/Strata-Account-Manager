//! `PrivacyAndSocialTool`: follow-privacy, friend requests (JSON Content-Type), and unblock-all.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-14): Support live apis/user-blocking-api/v1 endpoints for unblock-everyone with legacy fallback.
//! - 1.0.0 (2026-12-13): Initial PrivacyAndSocialTool with explicit JSON body for friend requests and UnblockEveryone loop.

use crate::account::AccountRecord;
use crate::diagnostics::StructuredAuditLogger;
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::{PipelineRequest, RobloxHttpPipeline};
use crate::tools::{
    CredentialRequirement, ToolCategory, ToolMetadata, ToolOutcome, enforce_credential_requirement,
};
use reqwest::Method;
use serde::Deserialize;
use serde_json::json;

/// Static metadata for `PrivacyAndSocialTool`.
pub const PRIVACY_SOCIAL_META: ToolMetadata = ToolMetadata {
    id: "privacy_and_social",
    name: "Privacy & Social Actions",
    description: "Updates follow-me privacy, sends friend requests, blocks users, or unblocks everyone.",
    category: ToolCategory::SocialAndAvatar,
    supports_batch: true,
    credential_requirement: CredentialRequirement::RequiresCookie,
};

#[derive(Debug, Deserialize)]
struct BlockedUsersResponse {
    #[serde(rename = "blockedUserIds", default)]
    blocked_user_ids: Vec<u64>,
}

/// Executes social and privacy actions through [`RobloxHttpPipeline`].
pub struct PrivacyAndSocialTool {
    accountsettings_base_url: String,
    friends_base_url: String,
    apis_base_url: Option<String>,
}

impl PrivacyAndSocialTool {
    /// Creates a new `PrivacyAndSocialTool` targeting `accountsettings` and `friends` APIs.
    pub fn new(
        accountsettings_base_url: impl Into<String>,
        friends_base_url: impl Into<String>,
    ) -> Self {
        Self {
            accountsettings_base_url: accountsettings_base_url
                .into()
                .trim_end_matches('/')
                .to_owned(),
            friends_base_url: friends_base_url.into().trim_end_matches('/').to_owned(),
            apis_base_url: None,
        }
    }

    /// Configures `apis.roblox.com` for live `user-blocking-api/v1` block/unblock routes.
    pub fn with_apis_url(mut self, apis_base_url: impl Into<String>) -> Self {
        self.apis_base_url = Some(apis_base_url.into().trim_end_matches('/').to_owned());
        self
    }

    /// Updates `follow-me-privacy` (`"AllUsers"`, `"Followers"`, `"Following"`, `"Friends"`, `"NoOne"`).
    pub async fn set_follow_privacy<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        audit_logger: Option<&StructuredAuditLogger>,
        account: &AccountRecord,
        privacy_value: &str,
    ) -> ToolOutcome {
        if let Err(popup) =
            enforce_credential_requirement(&PRIVACY_SOCIAL_META, account, audit_logger)
        {
            return ToolOutcome::WarningPopup(popup);
        }

        let mut req = PipelineRequest::new(
            Method::POST,
            format!("{}/v1/follow-me-privacy", self.accountsettings_base_url),
        );
        req.account_id = Some(account.account_id);
        req.user_id = account.user_id;
        req.security_token = account.security_token.clone();
        req.totp_secret = account.totp_secret.clone();
        req.json_body = Some(json!({ "followMePrivacy": privacy_value }));

        match pipeline.execute(&req).await {
            Ok(resp) if resp.status == 200 => ToolOutcome::Success {
                summary: format!("Follow-me privacy set to '{privacy_value}'"),
                data: Some(json!({ "follow_me_privacy": privacy_value })),
            },
            Ok(resp) => ToolOutcome::Failed {
                reason: format!("Follow-me privacy update returned HTTP {}", resp.status),
            },
            Err(err) => ToolOutcome::Failed {
                reason: err.message().to_owned(),
            },
        }
    }

    /// Sends a friend request to `target_user_id` with an explicit JSON payload (`Content-Type: application/json`)
    /// so Roblox never rejects the POST with `415 Unsupported Media Type`.
    pub async fn send_friend_request<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        audit_logger: Option<&StructuredAuditLogger>,
        account: &AccountRecord,
        target_user_id: u64,
    ) -> ToolOutcome {
        if let Err(popup) =
            enforce_credential_requirement(&PRIVACY_SOCIAL_META, account, audit_logger)
        {
            return ToolOutcome::WarningPopup(popup);
        }

        let mut req = PipelineRequest::new(
            Method::POST,
            format!(
                "{}/v1/users/{target_user_id}/request-friendship",
                self.friends_base_url
            ),
        );
        req.account_id = Some(account.account_id);
        req.user_id = account.user_id;
        req.security_token = account.security_token.clone();
        req.totp_secret = account.totp_secret.clone();
        req.json_body = Some(json!({ "friendshipOriginSourceType": "UserProfile" }));

        match pipeline.execute(&req).await {
            Ok(resp) if resp.status == 200 => ToolOutcome::Success {
                summary: format!("Sent friend request to user {target_user_id}"),
                data: Some(json!({ "target_user_id": target_user_id })),
            },
            Ok(resp) => ToolOutcome::Failed {
                reason: format!("Friend request returned HTTP {}", resp.status),
            },
            Err(err) => ToolOutcome::Failed {
                reason: err.message().to_owned(),
            },
        }
    }

    /// Lists all blocked user IDs and unblocks each one sequentially through the rate-limited pipeline.
    pub async fn unblock_everyone<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        audit_logger: Option<&StructuredAuditLogger>,
        account: &AccountRecord,
    ) -> ToolOutcome {
        if let Err(popup) =
            enforce_credential_requirement(&PRIVACY_SOCIAL_META, account, audit_logger)
        {
            return ToolOutcome::WarningPopup(popup);
        }

        let (list_url, unblock_prefix, unblock_suffix) = match &self.apis_base_url {
            Some(apis) => (
                format!("{apis}/user-blocking-api/v1/users/get-blocked-users"),
                format!("{apis}/user-blocking-api/v1/users"),
                "unblock-user",
            ),
            None => (
                format!("{}/v1/users/get-blocked-users", self.accountsettings_base_url),
                format!("{}/v1/users", self.accountsettings_base_url),
                "unblock",
            ),
        };

        let mut list_req = PipelineRequest::new(Method::GET, list_url);
        list_req.account_id = Some(account.account_id);
        list_req.security_token = account.security_token.clone();

        let list_resp = match pipeline.execute(&list_req).await {
            Ok(r) if r.status == 200 => r,
            Ok(r) => {
                return ToolOutcome::Failed {
                    reason: format!("Failed to list blocked users (HTTP {})", r.status),
                };
            }
            Err(err) => {
                return ToolOutcome::Failed {
                    reason: err.message().to_owned(),
                };
            }
        };

        let blocked: BlockedUsersResponse = match serde_json::from_str(&list_resp.body) {
            Ok(b) => b,
            Err(err) => {
                return ToolOutcome::Failed {
                    reason: format!("Invalid blocked users JSON: {err}"),
                };
            }
        };

        let mut unblocked = 0usize;
        let mut failed = 0usize;
        for uid in blocked.blocked_user_ids {
            let mut unblock_req = PipelineRequest::new(
                Method::POST,
                format!("{unblock_prefix}/{uid}/{unblock_suffix}"),
            );
            unblock_req.account_id = Some(account.account_id);
            unblock_req.security_token = account.security_token.clone();
            unblock_req.json_body = Some(json!({}));

            match pipeline.execute(&unblock_req).await {
                Ok(r) if r.status == 200 => unblocked += 1,
                _ => failed += 1,
            }
        }

        ToolOutcome::Success {
            summary: format!("Unblocked {unblocked} user(s) ({failed} failed)"),
            data: Some(json!({ "unblocked": unblocked, "failed": failed })),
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
    use wiremock::matchers::{header, method, path};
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
    async fn sends_friend_request_with_json_content_type_and_unblocks_everyone()
    -> Result<(), Box<dyn std::error::Error>> {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/users/888/request-friendship"))
            .and(header("content-type", "application/json"))
            .respond_with(ResponseTemplate::new(200).set_body_string(r#"{"success":true}"#))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v1/users/get-blocked-users"))
            .respond_with(
                ResponseTemplate::new(200).set_body_string(r#"{"blockedUserIds":[11,22]}"#),
            )
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/v1/users/11/unblock"))
            .respond_with(ResponseTemplate::new(200).set_body_string("{}"))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/v1/users/22/unblock"))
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
        let mut acc = AccountRecord::new("social_user", AccountLoginSource::Cookie);
        acc.security_token = Some(SecretString::new("cookie-social"));

        let tool = PrivacyAndSocialTool::new(server.uri(), server.uri());
        assert!(
            tool.send_friend_request(&pipeline, None, &acc, 888)
                .await
                .is_success()
        );
        let unblocked = tool.unblock_everyone(&pipeline, None, &acc).await;
        assert!(unblocked.is_success());
        Ok(())
    }
}
