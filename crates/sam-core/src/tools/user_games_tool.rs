//! `UserGamesListingTool`: accurately distinguishes Public vs Private creator experiences.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-14): Fix GameAccessFilter numeric values (Private=1, Public=2, All=4) and add develop.roblox.com/v1/user/universes primary lookup for Private starter places.
//! - 1.0.0 (2026-12-13): Initial UserGamesListingTool evaluating real privacyType and accessFilter visibility.

use crate::account::AccountRecord;
use crate::diagnostics::StructuredAuditLogger;
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::{PipelineRequest, RobloxHttpPipeline};
use crate::tools::{
    CredentialRequirement, ToolCategory, ToolMetadata, ToolOutcome, enforce_credential_requirement,
};
use reqwest::Method;
use serde::{Deserialize, Serialize};

/// Static metadata for `UserGamesListingTool`.
pub const USER_GAMES_META: ToolMetadata = ToolMetadata {
    id: "user_games_listing",
    name: "List User Games",
    description: "Lists experiences created by the account with accurate Public vs Private visibility status.",
    category: ToolCategory::CreatorAndEconomy,
    supports_batch: true,
    credential_requirement: CredentialRequirement::RequiresCookie,
};

/// Roblox creator game visibility filter (`accessFilter` query parameter).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameAccessFilter {
    /// Only private experiences (`accessFilter=1`).
    PrivateOnly = 1,
    /// Only public experiences (`accessFilter=2`).
    PublicOnly = 2,
    /// All experiences regardless of visibility (`accessFilter=4`).
    All = 4,
}

/// Normalized creator experience record returned by [`UserGamesListingTool`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreatorGameSummary {
    /// Universe numeric ID.
    pub universe_id: u64,
    /// Root Place numeric ID.
    pub root_place_id: u64,
    /// Experience display name.
    pub name: String,
    /// True ONLY when Roblox reports Public visibility.
    pub is_public: bool,
    /// Raw privacy label (`"Public"` or `"Private"`).
    pub privacy_type: String,
}

#[derive(Debug, Deserialize)]
struct UserGamesResponse {
    #[serde(default)]
    data: Vec<UserGameEntryJson>,
}

#[derive(Debug, Deserialize)]
struct UserGameEntryJson {
    id: u64,
    #[serde(default)]
    name: String,
    #[serde(rename = "rootPlace", default)]
    root_place: Option<RootPlaceJson>,
    #[serde(rename = "rootPlaceId", default)]
    root_place_id: Option<u64>,
    #[serde(rename = "privacyType", default)]
    privacy_type: Option<String>,
    #[serde(rename = "isActive", default)]
    is_active: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct RootPlaceJson {
    id: u64,
}

/// Lists creator experiences for an account with exact Public/Private classification.
pub struct UserGamesListingTool {
    games_base_url: String,
    develop_base_url: Option<String>,
}

impl UserGamesListingTool {
    /// Creates a new `UserGamesListingTool` targeting `games_base_url`.
    pub fn new(games_base_url: impl Into<String>) -> Self {
        Self {
            games_base_url: games_base_url.into().trim_end_matches('/').to_owned(),
            develop_base_url: None,
        }
    }

    /// Enables Tier-1 `develop.roblox.com/v1/user/universes` lookup so Private/Draft starter places are included.
    pub fn with_develop_url(mut self, develop_base_url: impl Into<String>) -> Self {
        self.develop_base_url = Some(develop_base_url.into().trim_end_matches('/').to_owned());
        self
    }

    /// Lists games owned by `account` filtered by `access_filter`.
    pub async fn list_games<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        audit_logger: Option<&StructuredAuditLogger>,
        account: &AccountRecord,
        access_filter: GameAccessFilter,
    ) -> Result<Vec<CreatorGameSummary>, ToolOutcome> {
        if let Err(popup) =
            enforce_credential_requirement(&USER_GAMES_META, account, audit_logger)
        {
            return Err(ToolOutcome::WarningPopup(popup));
        }
        if let Some(dev_base) = &self.develop_base_url {
            let mut dev_req = PipelineRequest::new(
                Method::GET,
                format!("{dev_base}/v1/user/universes?limit=50&sortOrder=Asc"),
            );
            dev_req.account_id = Some(account.account_id);
            dev_req.user_id = account.user_id;
            dev_req.security_token = account.security_token.clone();
            if let Ok(dev_resp) = pipeline.execute(&dev_req).await
                && dev_resp.status == 200
                && let Ok(parsed) = serde_json::from_str::<UserGamesResponse>(&dev_resp.body)
                && !parsed.data.is_empty()
            {
                let mut mapped: Vec<CreatorGameSummary> = parsed
                    .data
                    .into_iter()
                    .map(|e| map_game_entry(e, access_filter))
                    .collect();
                match access_filter {
                    GameAccessFilter::PublicOnly => mapped.retain(|g| g.is_public),
                    GameAccessFilter::PrivateOnly => mapped.retain(|g| !g.is_public),
                    GameAccessFilter::All => {}
                }
                return Ok(mapped);
            }
        }
        let Some(uid) = account.user_id else {
            return Err(ToolOutcome::Failed {
                reason: "Account user_id is missing; run Check Live first".to_owned(),
            });
        };

        let mut req = PipelineRequest::new(
            Method::GET,
            format!(
                "{}/v2/users/{uid}/games?accessFilter={}&limit=50",
                self.games_base_url, access_filter as u8
            ),
        );
        req.account_id = Some(account.account_id);
        req.user_id = Some(uid);
        req.security_token = account.security_token.clone();

        let resp = pipeline
            .execute(&req)
            .await
            .map_err(|err| ToolOutcome::Failed {
                reason: err.message().to_owned(),
            })?;
        if resp.status != 200 {
            return Err(ToolOutcome::Failed {
                reason: format!("User games endpoint returned HTTP {}", resp.status),
            });
        }

        let parsed: UserGamesResponse =
            serde_json::from_str(&resp.body).map_err(|err| ToolOutcome::Failed {
                reason: format!("Invalid user games JSON: {err}"),
            })?;

        let games = parsed
            .data
            .into_iter()
            .map(|entry| map_game_entry(entry, access_filter))
            .collect();

        Ok(games)
    }
}

fn map_game_entry(entry: UserGameEntryJson, access_filter: GameAccessFilter) -> CreatorGameSummary {
    let is_public = resolve_public_flag(
        entry.privacy_type.as_deref(),
        entry.is_active,
        access_filter,
    );
    let privacy_type = entry.privacy_type.unwrap_or_else(|| {
        if is_public {
            "Public".to_owned()
        } else {
            "Private".to_owned()
        }
    });
    let root_place_id = entry
        .root_place
        .map(|rp| rp.id)
        .or(entry.root_place_id)
        .unwrap_or(0);
    CreatorGameSummary {
        universe_id: entry.id,
        root_place_id,
        name: entry.name,
        is_public,
        privacy_type,
    }
}

fn resolve_public_flag(
    privacy_type: Option<&str>,
    is_active: Option<bool>,
    access_filter: GameAccessFilter,
) -> bool {
    if let Some(privacy) = privacy_type {
        return privacy.trim().eq_ignore_ascii_case("Public");
    }
    if let Some(active) = is_active {
        return active;
    }
    matches!(access_filter, GameAccessFilter::PublicOnly)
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
    async fn accurately_marks_private_games_as_not_public()
    -> Result<(), Box<dyn std::error::Error>> {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v2/users/303/games"))
            .respond_with(ResponseTemplate::new(200).set_body_string(
                r#"{"data":[{"id":1001,"name":"Secret Test Place","rootPlace":{"id":2001}}]}"#,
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
        let mut acc = AccountRecord::new("dev_user", AccountLoginSource::Cookie);
        acc.user_id = Some(303);
        acc.security_token = Some(SecretString::new("cookie-dev"));

        let tool = UserGamesListingTool::new(server.uri());
        let private_games = tool
            .list_games(&pipeline, None, &acc, GameAccessFilter::PrivateOnly)
            .await
            .map_err(|e| format!("{e:?}"))?;
        assert_eq!(private_games.len(), 1);
        assert!(!private_games[0].is_public);
        assert_eq!(private_games[0].privacy_type, "Private");
        Ok(())
    }
}
