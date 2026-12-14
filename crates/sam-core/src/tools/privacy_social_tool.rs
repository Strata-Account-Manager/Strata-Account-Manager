//! `PrivacyAndSocialTool`: follow-privacy, friend requests (JSON Content-Type), and unblock-all.
//!
//! @version 1.0.3
//! Changelog:
//! - 1.0.3 (2026-12-14): Attach RBXEventTrackerV2 cookie for apis.roblox.com/user-blocking-api/v1, parse nested data.blockedUserIds with cursor pagination, and query user-blocking-api first.
//! - 1.0.2 (2026-12-14): Add multi-endpoint fallback (get-detailed-blocked-users, get-blocked-users, user-blocking-api) with Origin/Referer headers and InteractiveChallengeRequired propagation.
//! - 1.0.1 (2026-12-14): Support live apis/user-blocking-api/v1 endpoints for unblock-everyone with legacy fallback.
//! - 1.0.0 (2026-12-13): Initial PrivacyAndSocialTool with explicit JSON body for friend requests and UnblockEveryone loop.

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
struct BlockedUsersData {
    #[serde(rename = "blockedUserIds", default)]
    blocked_user_ids: Vec<u64>,
    #[serde(default)]
    cursor: Option<String>,
}

#[derive(Debug, Deserialize)]
struct BlockedUsersResponse {
    #[serde(default)]
    data: Option<BlockedUsersData>,
    #[serde(rename = "blockedUserIds", default)]
    blocked_user_ids: Vec<u64>,
    #[serde(rename = "blockedUsers", default)]
    blocked_users: Vec<DetailedBlockedUser>,
    #[serde(default)]
    cursor: Option<String>,
}

fn build_blocking_request(method: Method, url: String, account: &AccountRecord, tracker: &str) -> PipelineRequest {
    let mut req = PipelineRequest::new(method, url);
    req.account_id = Some(account.account_id);
    req.security_token = account.security_token.clone();
    req.extra_cookies.push(tracker.to_owned());
    req.extra_headers.push(("Origin".to_owned(), "https://www.roblox.com".to_owned()));
    req.extra_headers.push(("Referer".to_owned(), "https://www.roblox.com/my/account#!/privacy".to_owned()));
    req
}

fn map_privacy_err(err: crate::error::SamError) -> ToolOutcome {
    if err.code() == ErrorCode::InteractiveChallengeRequired {
        ToolOutcome::InteractiveChallengeRequired {
            reason: err.message().to_owned(),
            fallback_url: Some("https://www.roblox.com/my/account#!/privacy".to_owned()),
        }
    } else {
        ToolOutcome::Failed { reason: err.message().to_owned() }
    }
}

fn rbx_event_tracker_cookie(account: &AccountRecord) -> String {
    let bt = account.browser_tracker_id.trim();
    let numeric_bt = if !bt.is_empty() && bt.chars().all(|c| c.is_ascii_digit()) {
        bt
    } else {
        "123456789012"
    };
    format!(
        "RBXEventTrackerV2=CreateDate=1/1/2025 12:00:00 AM&rbxid={}&browserid={numeric_bt}",
        account.user_id.unwrap_or(0)
    )
}

#[derive(Debug, Deserialize)]
struct DetailedBlockedUser {
    #[serde(rename = "userId", alias = "id", default)]
    user_id: u64,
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
            Ok(resp) => ToolOutcome::Failed { reason: format!("Follow-me privacy update returned HTTP {}", resp.status) },
            Err(err) => map_privacy_err(err),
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
            Ok(resp) => ToolOutcome::Failed { reason: format!("Friend request returned HTTP {}", resp.status) },
            Err(err) => map_privacy_err(err),
        }
    }

    /// Lists all blocked user IDs and unblocks each one sequentially through the rate-limited pipeline.
    pub async fn unblock_everyone<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        audit_logger: Option<&StructuredAuditLogger>,
        account: &AccountRecord,
    ) -> ToolOutcome {
        if let Err(popup) = enforce_credential_requirement(&PRIVACY_SOCIAL_META, account, audit_logger) {
            return ToolOutcome::WarningPopup(popup);
        }

        let tracker = rbx_event_tracker_cookie(account);
        let mut blocked_ids: Option<Vec<u64>> = None;
        let mut last_status = 0u16;

        // Primary live endpoint: apis.roblox.com/user-blocking-api/v1 (paginated, requires RBXEventTrackerV2).
        if let Some(apis) = &self.apis_base_url {
            let mut collected: Vec<u64> = Vec::new();
            let mut cursor = String::new();
            let mut api_ok = false;
            for _ in 0..20 {
                let url = format!("{apis}/user-blocking-api/v1/users/get-blocked-users?cursor={cursor}&count=50");
                let req = build_blocking_request(Method::GET, url, account, &tracker);
                match pipeline.execute(&req).await {
                    Ok(r) if r.status == 200 => {
                        let Ok(b) = serde_json::from_str::<BlockedUsersResponse>(&r.body) else { break; };
                        api_ok = true;
                        let next_cur = b.data.as_ref().and_then(|d| d.cursor.clone()).or(b.cursor);
                        for id in b.data.map(|d| d.blocked_user_ids).unwrap_or(b.blocked_user_ids) {
                            if id > 0 && !collected.contains(&id) { collected.push(id); }
                        }
                        match next_cur.filter(|c| !c.trim().is_empty()) {
                            Some(nc) => cursor = nc,
                            None => break,
                        }
                    }
                    Ok(r) => { last_status = r.status; break; }
                    Err(err) => return map_privacy_err(err),
                }
            }
            if api_ok { blocked_ids = Some(collected); }
        }

        // Legacy fallback endpoints on accountsettings.roblox.com
        if blocked_ids.is_none() {
            for url in [
                format!("{}/v1/users/get-blocked-users", self.accountsettings_base_url),
                format!("{}/v1/users/get-detailed-blocked-users", self.accountsettings_base_url),
            ] {
                let req = build_blocking_request(Method::GET, url, account, &tracker);
                match pipeline.execute(&req).await {
                    Ok(r) if r.status == 200 => {
                        if let Ok(b) = serde_json::from_str::<BlockedUsersResponse>(&r.body) {
                            let mut ids = b.blocked_user_ids;
                            for u in b.blocked_users {
                                if u.user_id > 0 && !ids.contains(&u.user_id) { ids.push(u.user_id); }
                            }
                            blocked_ids = Some(ids);
                            break;
                        }
                    }
                    Ok(r) => last_status = r.status,
                    Err(err) => return map_privacy_err(err),
                }
            }
        }
        let Some(blocked_ids) = blocked_ids else {
            return ToolOutcome::Failed { reason: format!("Failed to list blocked users (HTTP {last_status})") };
        };

        let mut unblocked = 0usize;
        let mut failed = 0usize;
        for uid in blocked_ids {
            let mut urls = Vec::new();
            if let Some(apis) = &self.apis_base_url {
                urls.push(format!("{apis}/user-blocking-api/v1/users/{uid}/unblock-user"));
            }
            urls.push(format!("{}/v1/users/{uid}/unblock", self.accountsettings_base_url));
            let mut ok_one = false;
            for u_url in urls {
                let mut req = build_blocking_request(Method::POST, u_url, account, &tracker);
                req.json_body = Some(json!({}));
                if matches!(pipeline.execute(&req).await, Ok(r) if r.status == 200) {
                    ok_one = true;
                    break;
                }
            }
            if ok_one { unblocked += 1; } else { failed += 1; }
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
