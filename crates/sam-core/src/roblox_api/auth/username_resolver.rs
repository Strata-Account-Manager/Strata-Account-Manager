//! Resolves Roblox usernames or numeric user IDs via `users.roblox.com` through `RobloxHttpPipeline`.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-14): Fetch account creation date (`created_utc`) and `is_banned` flag from GET /v1/users/{id}, and add multi-delimiter batch query parser.
//! - 1.0.0 (2026-12-14): Initial UsernameResolver accepting either numeric userId or Roblox username string.

use crate::error::{SamError, SamResult};
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::{PipelineRequest, RobloxHttpPipeline};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashSet;
use uuid::Uuid;

/// Normalized Roblox identity returned by [`UsernameResolver::resolve`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedRobloxUser {
    /// Numeric Roblox user ID.
    pub user_id: u64,
    /// Canonical Roblox username (if resolved).
    pub username: String,
    /// Roblox display name (if resolved).
    pub display_name: String,
    /// ISO-8601 account creation timestamp returned by Roblox (`created`).
    pub created_utc: Option<String>,
    /// True when Roblox public user profile reports `isBanned: true`.
    pub is_banned: bool,
}

#[derive(Debug, Deserialize)]
struct UsernamesLookupResponse {
    #[serde(default)]
    data: Vec<UsernameLookupEntry>,
}

#[derive(Debug, Deserialize)]
struct UsernameLookupEntry {
    id: u64,
    #[serde(default)]
    name: String,
    #[serde(rename = "displayName", default)]
    display_name: String,
}

#[derive(Debug, Deserialize)]
struct UserByIdResponse {
    id: u64,
    #[serde(default)]
    name: String,
    #[serde(rename = "displayName", default)]
    display_name: String,
    #[serde(default)]
    created: Option<String>,
    #[serde(rename = "isBanned", default)]
    is_banned: bool,
}

/// Resolves either a numeric User ID or a Roblox username into a [`ResolvedRobloxUser`].
pub struct UsernameResolver {
    users_base_url: String,
}

impl UsernameResolver {
    /// Creates a new `UsernameResolver` targeting `users_base_url`.
    pub fn new(users_base_url: impl Into<String>) -> Self {
        Self {
            users_base_url: users_base_url.into().trim_end_matches('/').to_owned(),
        }
    }

    /// Splits batch user queries delimited by `,`, `;`, `/`, spaces, tabs, or newlines,
    /// trimming optional leading `@` and deduplicating case-insensitively while preserving order.
    pub fn parse_batch_queries(raw_input: &str) -> Vec<String> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for token in raw_input.split(|c: char| c == ',' || c == ';' || c == '/' || c.is_whitespace())
        {
            let cleaned = token.trim().trim_start_matches('@').trim();
            if cleaned.is_empty() {
                continue;
            }
            if seen.insert(cleaned.to_ascii_lowercase()) {
                out.push(cleaned.to_owned());
            }
        }
        out
    }

    /// Resolves `raw_query` (numeric User ID or `@username` / `username`) through `pipeline`
    /// and enriches it with `created_utc` and `is_banned` from `GET /v1/users/{id}`.
    pub async fn resolve<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        raw_query: &str,
        account_id: Option<Uuid>,
    ) -> SamResult<ResolvedRobloxUser> {
        let cleaned = raw_query.trim().trim_start_matches('@').trim();
        if cleaned.is_empty() {
            return Err(SamError::invalid_input(
                "Enter a Roblox username or numeric User ID",
            ));
        }

        if let Ok(uid) = cleaned.parse::<u64>()
            && uid > 0
        {
            if let Some(parsed) = self.fetch_user_by_id(pipeline, uid, account_id).await {
                return Ok(ResolvedRobloxUser {
                    user_id: parsed.id,
                    username: parsed.name,
                    display_name: parsed.display_name,
                    created_utc: parsed.created,
                    is_banned: parsed.is_banned,
                });
            }
            return Ok(ResolvedRobloxUser {
                user_id: uid,
                username: String::new(),
                display_name: String::new(),
                created_utc: None,
                is_banned: false,
            });
        }

        let mut req = PipelineRequest::new(
            Method::POST,
            format!("{}/v1/usernames/users", self.users_base_url),
        );
        req.account_id = account_id;
        req.json_body = Some(json!({
            "usernames": [cleaned],
            "excludeBannedUsers": false,
        }));

        let resp = pipeline.execute(&req).await?;
        if resp.status != 200 {
            return Err(SamError::roblox_api(format!(
                "Username lookup returned HTTP {}",
                resp.status
            )));
        }
        let parsed: UsernamesLookupResponse = serde_json::from_str(&resp.body).map_err(|err| {
            SamError::roblox_api(format!("Invalid username lookup JSON: {err}"))
        })?;
        let Some(first) = parsed.data.into_iter().next() else {
            return Err(SamError::invalid_input(format!(
                "Roblox user '@{cleaned}' was not found"
            )));
        };

        let profile = self.fetch_user_by_id(pipeline, first.id, account_id).await;
        Ok(ResolvedRobloxUser {
            user_id: first.id,
            username: first.name,
            display_name: first.display_name,
            created_utc: profile.as_ref().and_then(|p| p.created.clone()),
            is_banned: profile.is_some_and(|p| p.is_banned),
        })
    }

    async fn fetch_user_by_id<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        uid: u64,
        account_id: Option<Uuid>,
    ) -> Option<UserByIdResponse> {
        let mut req = PipelineRequest::new(
            Method::GET,
            format!("{}/v1/users/{uid}", self.users_base_url),
        );
        req.account_id = account_id;
        let resp = pipeline.execute(&req).await.ok()?;
        if resp.status != 200 {
            return None;
        }
        serde_json::from_str::<UserByIdResponse>(&resp.body).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proxy::{ProxyAssignmentResolver, ProxyRoutingPolicy, ReqwestTransportFactory};
    use crate::region::{
        ContinueAnywayOnceToken, GeoIpObservation, LoginTouchpoint, ProbeTransport, RegionVerdict,
    };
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
                    country_name: None,
                    provider: "mock".to_owned(),
                },
                used_one_time_override: false,
            })
        }
    }

    #[tokio::test]
    async fn resolves_both_username_and_numeric_id() -> Result<(), Box<dyn std::error::Error>> {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/usernames/users"))
            .respond_with(ResponseTemplate::new(200).set_body_string(
                r#"{"data":[{"id":4191951669,"name":"therealshiroz1","displayName":"Shiroz"}]}"#,
            ))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v1/users/4191951669"))
            .respond_with(ResponseTemplate::new(200).set_body_string(
                r#"{"id":4191951669,"name":"therealshiroz1","displayName":"Shiroz","created":"2022-12-23T08:15:00.123Z","isBanned":false}"#,
            ))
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
        let resolver = UsernameResolver::new(server.uri());
        let by_name = resolver.resolve(&pipeline, "@therealshiroz1", None).await?;
        assert_eq!(by_name.user_id, 4191951669);
        assert_eq!(by_name.username, "therealshiroz1");
        assert_eq!(
            by_name.created_utc.as_deref(),
            Some("2022-12-23T08:15:00.123Z")
        );
        assert!(!by_name.is_banned);

        let by_id = resolver.resolve(&pipeline, "4191951669", None).await?;
        assert_eq!(by_id.user_id, 4191951669);
        assert_eq!(by_id.username, "therealshiroz1");
        assert_eq!(
            by_id.created_utc.as_deref(),
            Some("2022-12-23T08:15:00.123Z")
        );

        let batch = UsernameResolver::parse_batch_queries(
            "therealshiroz1, 4191951669; Roblox / @builderman\n  user5   THEREALSHIROZ1",
        );
        assert_eq!(
            batch,
            vec!["therealshiroz1", "4191951669", "Roblox", "builderman", "user5"]
        );
        Ok(())
    }
}
