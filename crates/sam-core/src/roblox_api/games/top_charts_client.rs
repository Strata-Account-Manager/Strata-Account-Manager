//! Client-side fetcher for Top 20 most-playing public experiences via Roblox Explore Charts API.
//!
//! All requests travel through [`RobloxHttpPipeline`] without bundling third-party media or names.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-16): Filter non-game sorts (such as filters_v5 / Songs) in select_top_playing_sort_id so fallback always selects top-playing-now.
//! - 1.0.1 (2026-12-15): Collapse nested sort-id condition for strict Clippy cleanliness.
//! - 1.0.0 (2026-12-15): Initial TopChartsClient querying explore-api/v1/get-sorts and get-sort-content with resilient JSON parsing.

use crate::error::{SamError, SamResult};
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::{PipelineRequest, RobloxHttpPipeline};
use crate::storage::CachedTopExperience;
use reqwest::Method;
use serde_json::Value;
use uuid::Uuid;

/// Hard cap on Top Playing experiences displayed in Quick Join.
pub const TOP_PLAYING_LIMIT: usize = 20;

/// Fetches Top 20 currently most-playing public experiences from Roblox Explore API.
pub struct TopChartsClient {
    apis_base_url: String,
}

impl TopChartsClient {
    /// Creates a new client targeting `apis_base_url` (e.g. `https://apis.roblox.com`).
    pub fn new(apis_base_url: impl Into<String>) -> Self {
        Self {
            apis_base_url: apis_base_url.into().trim_end_matches('/').to_owned(),
        }
    }

    /// Queries Roblox public charts and returns up to [`TOP_PLAYING_LIMIT`] ranked experiences.
    pub async fn fetch_top_playing<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        account_id: Option<Uuid>,
    ) -> SamResult<Vec<CachedTopExperience>> {
        let session_id = Uuid::new_v4();
        let sorts_url = format!(
            "{}/explore-api/v1/get-sorts?sessionId={session_id}&device=computer&country=all",
            self.apis_base_url
        );
        let mut sorts_req = PipelineRequest::new(Method::GET, sorts_url);
        sorts_req.account_id = account_id;
        let sorts_resp = pipeline.execute(&sorts_req).await?;
        if sorts_resp.status != 200 {
            return Err(SamError::roblox_api(format!(
                "Explore sorts endpoint returned HTTP {}",
                sorts_resp.status
            )));
        }

        let sorts_json: Value = serde_json::from_str(&sorts_resp.body).map_err(|err| {
            SamError::roblox_api(format!("Invalid explore sorts JSON response: {err}"))
        })?;
        let sort_id = select_top_playing_sort_id(&sorts_json)
            .unwrap_or_else(|| "top-playing-now".to_owned());

        let content_url = format!(
            "{}/explore-api/v1/get-sort-content?sessionId={session_id}&sortId={}&cpuCores=4",
            self.apis_base_url,
            url::form_urlencoded::byte_serialize(sort_id.as_bytes()).collect::<String>()
        );
        let mut content_req = PipelineRequest::new(Method::GET, content_url);
        content_req.account_id = account_id;
        let content_resp = pipeline.execute(&content_req).await?;
        if content_resp.status != 200 {
            return Err(SamError::roblox_api(format!(
                "Explore sort-content endpoint returned HTTP {}",
                content_resp.status
            )));
        }

        let content_json: Value = serde_json::from_str(&content_resp.body).map_err(|err| {
            SamError::roblox_api(format!("Invalid explore sort-content JSON: {err}"))
        })?;
        let items = parse_games_array(&content_json);
        if items.is_empty() {
            return Err(SamError::roblox_api(
                "Explore sort-content returned zero playable experiences",
            ));
        }
        Ok(items)
    }
}

fn is_game_sort(entry: &Value) -> bool {
    match entry.get("contentType").and_then(Value::as_str) {
        Some(ct) => ct.eq_ignore_ascii_case("Games"),
        None => true,
    }
}

fn select_top_playing_sort_id(root: &Value) -> Option<String> {
    let sorts = root.get("sorts")?.as_array()?;
    let preferred = [
        "top-playing-now",
        "most-popular",
        "popular",
        "top-trending",
    ];
    for wanted in preferred {
        for s in sorts {
            if !is_game_sort(s) {
                continue;
            }
            let sid = s.get("sortId").and_then(Value::as_str).unwrap_or("");
            let title = s.get("sortDisplayName").and_then(Value::as_str).unwrap_or("");
            if !sid.is_empty()
                && (sid.eq_ignore_ascii_case(wanted)
                    || title.to_ascii_lowercase().contains("top playing")
                    || title.to_ascii_lowercase().contains("most popular"))
            {
                return Some(sid.to_owned());
            }
        }
    }
    sorts
        .iter()
        .filter(|s| is_game_sort(s))
        .find_map(|s| s.get("sortId").and_then(Value::as_str))
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

fn parse_games_array(root: &Value) -> Vec<CachedTopExperience> {
    let Some(arr) = root.get("games").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(TOP_PLAYING_LIMIT);
    for entry in arr {
        if out.len() >= TOP_PLAYING_LIMIT {
            break;
        }
        let universe_id = entry
            .get("universeId")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let root_place_id = entry
            .get("rootPlaceId")
            .or_else(|| entry.get("placeId"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let name = entry
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if universe_id == 0 || root_place_id == 0 || name.is_empty() {
            continue;
        }
        let player_count = entry
            .get("playerCount")
            .or_else(|| entry.get("playing"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let genre = entry
            .get("genre")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned();
        out.push(CachedTopExperience {
            rank: (out.len() + 1) as u32,
            universe_id,
            root_place_id,
            name: name.to_owned(),
            player_count,
            genre,
        });
    }
    out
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
                    exit_ip: "1.1.1.1".to_owned(),
                    country_code: "US".to_owned(),
                    country_name: None,
                    provider: "mock".to_owned(),
                },
                used_one_time_override: false,
            })
        }
    }

    #[tokio::test]
    async fn fetches_and_ranks_top_playing_experiences() -> Result<(), Box<dyn std::error::Error>> {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/explore-api/v1/get-sorts"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "sorts": [
                    { "sortId": "up-and-coming", "sortDisplayName": "Up-and-Coming" },
                    { "sortId": "top-playing-now", "sortDisplayName": "Top Playing Now" }
                ]
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/explore-api/v1/get-sort-content"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "games": [
                    { "universeId": 994732206, "rootPlaceId": 2753915549u64, "name": "Experience One", "playerCount": 310000, "genre": "Adventure" },
                    { "universeId": 111222333, "rootPlaceId": 4924922222u64, "name": "Experience Two", "playerCount": 220000, "genre": "Roleplay" }
                ]
            })))
            .mount(&server)
            .await;

        let pipe = RobloxHttpPipeline::new(
            Arc::new(ProxyAssignmentResolver::new(ProxyRoutingPolicy::AllowDirectFallback)),
            Arc::new(ReqwestTransportFactory::new(5_000)),
            Arc::new(AllowAll),
            server.uri(),
            server.uri(),
        );
        let items = TopChartsClient::new(server.uri()).fetch_top_playing(&pipe, None).await?;
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].rank, 1);
        assert_eq!(items[0].root_place_id, 2753915549);
        assert_eq!(items[1].rank, 2);
        Ok(())
    }

    #[test]
    fn ignores_non_game_filter_sorts_and_falls_back_to_top_playing_now() {
        let filter_only = serde_json::json!({
            "sorts": [
                { "sortId": "filters_v5", "contentType": "Filters", "sortDisplayName": "" },
                { "sortId": "music-top-100", "contentType": "Songs", "sortDisplayName": "Music Top 100" }
            ]
        });
        assert_eq!(select_top_playing_sort_id(&filter_only), None);
    }
}
