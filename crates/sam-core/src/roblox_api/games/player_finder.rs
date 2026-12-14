//! Batch avatar-headshot `playerTokens` scanner for locating players across public servers.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Initial PlayerFinderScanner with 100-token batch matching and early cancellation.

use crate::error::{SamError, SamResult};
use crate::region::RegionLoginGate;
use crate::roblox_api::games::{
    GameServerEntry, MAX_THUMBNAIL_BATCH_SIZE, ThumbnailBatchRequestItem,
    ThumbnailBatchResponseItem,
};
use crate::roblox_api::pipeline::{PipelineRequest, RobloxHttpPipeline};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

/// Successful server match discovered by [`PlayerFinderScanner`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerFinderMatch {
    /// Server `JobId` containing the target player.
    pub job_id: String,
    /// Matched `playerToken` inside that server.
    pub matched_token: String,
    /// Matched `48x48` headshot CDN URL.
    pub avatar_url: String,
    /// Number of candidate servers inspected before matching.
    pub servers_scanned: usize,
}

#[derive(Debug, Deserialize)]
struct HeadshotListResponse {
    #[serde(default)]
    data: Vec<HeadshotDataEntry>,
}

#[derive(Debug, Deserialize)]
struct HeadshotDataEntry {
    #[serde(rename = "imageUrl", default)]
    image_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct BatchThumbResponse {
    #[serde(default)]
    data: Vec<ThumbnailBatchResponseItem>,
}

/// Locates a target user across a list of [`GameServerEntry`] records by comparing `48x48` headshots.
pub struct PlayerFinderScanner {
    thumbnails_base_url: String,
}

impl PlayerFinderScanner {
    /// Creates a scanner targeting `thumbnails_base_url` (default `https://thumbnails.roblox.com`).
    pub fn new(thumbnails_base_url: impl Into<String>) -> Self {
        Self {
            thumbnails_base_url: thumbnails_base_url.into().trim_end_matches('/').to_owned(),
        }
    }

    /// Resolves the target user's canonical `48x48` PNG avatar headshot URL.
    pub async fn fetch_target_headshot_url<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        target_user_id: u64,
    ) -> SamResult<String> {
        let req = PipelineRequest::new(
            Method::GET,
            format!(
                "{}/v1/users/avatar-headshot?userIds={target_user_id}&size=48x48&format=Png&isCircular=false",
                self.thumbnails_base_url
            ),
        );
        let resp = pipeline.execute(&req).await?;
        if resp.status != 200 {
            return Err(SamError::roblox_api(format!(
                "Target headshot lookup returned HTTP {}",
                resp.status
            )));
        }

        let parsed: HeadshotListResponse = serde_json::from_str(&resp.body).map_err(|err| {
            SamError::roblox_api(format!("Failed parsing headshot lookup JSON: {err}"))
        })?;
        parsed
            .data
            .into_iter()
            .find_map(|d| d.image_url.filter(|u| !u.trim().is_empty()))
            .ok_or_else(|| SamError::roblox_api("Target user headshot URL was not available"))
    }

    /// Scans `servers` in batches of 100 `playerTokens`, stopping immediately on the first match
    /// or when `cancel` is triggered.
    pub async fn scan_servers<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        target_headshot_url: &str,
        servers: &[GameServerEntry],
        cancel: &CancellationToken,
    ) -> SamResult<Option<PlayerFinderMatch>> {
        let mut flat_tokens: Vec<(&str, &str, usize)> = Vec::new();
        for (server_idx, server) in servers.iter().enumerate() {
            for token in &server.player_tokens {
                flat_tokens.push((server.job_id.as_str(), token.as_str(), server_idx + 1));
            }
        }

        for chunk in flat_tokens.chunks(MAX_THUMBNAIL_BATCH_SIZE) {
            if cancel.is_cancelled() {
                return Ok(None);
            }

            let items: Vec<ThumbnailBatchRequestItem> = chunk
                .iter()
                .enumerate()
                .map(|(i, (_job, token, _count))| ThumbnailBatchRequestItem {
                    request_id: i.to_string(),
                    target_id: None,
                    token: Some((*token).to_owned()),
                    item_type: "AvatarHeadShot".to_owned(),
                    size: "48x48".to_owned(),
                    format: "Png".to_owned(),
                    is_circular: false,
                })
                .collect();

            let mut req = PipelineRequest::new(
                Method::POST,
                format!("{}/v1/batch", self.thumbnails_base_url),
            );
            req.json_body = serde_json::to_value(&items).ok();

            let resp = pipeline.execute(&req).await?;
            if resp.status != 200 {
                return Err(SamError::roblox_api(format!(
                    "Player finder batch endpoint returned HTTP {}",
                    resp.status
                )));
            }

            let parsed: BatchThumbResponse = serde_json::from_str(&resp.body).map_err(|err| {
                SamError::roblox_api(format!("Failed parsing player finder batch JSON: {err}"))
            })?;

            for entry in parsed.data {
                if entry.image_url.as_deref() == Some(target_headshot_url)
                    && let Ok(local_idx) = entry.request_id.parse::<usize>()
                    && let Some(&(job_id, token, servers_scanned)) = chunk.get(local_idx)
                {
                    return Ok(Some(PlayerFinderMatch {
                        job_id: job_id.to_owned(),
                        matched_token: token.to_owned(),
                        avatar_url: target_headshot_url.to_owned(),
                        servers_scanned,
                    }));
                }
            }
        }

        Ok(None)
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
    async fn finds_matching_server_job_id_and_stops_scanning_early()
    -> Result<(), Box<dyn std::error::Error>> {
        let server = MockServer::start().await;
        let target_url = "https://tr.rbxcdn.com/target-avatar-hash-48x48.png";

        // Expect strictly 1 batch request (match is in first batch; second batch of 100 must NOT run).
        Mock::given(method("POST"))
            .and(path("/v1/batch"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "data": [
                    {"requestId": "0", "state": "Completed", "imageUrl": "https://tr.rbxcdn.com/other.png"},
                    {"requestId": "1", "state": "Completed", "imageUrl": target_url}
                ]
            })))
            .expect(1)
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
        let scanner = PlayerFinderScanner::new(server.uri());

        let mut servers = vec![
            GameServerEntry {
                job_id: "job-alpha".to_owned(),
                max_players: 12,
                playing: 2,
                fps: None,
                ping: None,
                player_tokens: vec!["tok-0".to_owned(), "tok-match".to_owned()],
                access_code: None,
                vip_server_id: None,
                name: None,
            },
            GameServerEntry {
                job_id: "job-beta".to_owned(),
                max_players: 12,
                playing: 100,
                fps: None,
                ping: None,
                player_tokens: (0..105).map(|i| format!("extra-{i}")).collect(),
                access_code: None,
                vip_server_id: None,
                name: None,
            },
        ];

        let cancel = CancellationToken::new();
        let found = scanner
            .scan_servers(&pipeline, target_url, &servers, &cancel)
            .await?
            .ok_or("expected match")?;
        assert_eq!(found.job_id, "job-alpha");
        assert_eq!(found.matched_token, "tok-match");
        servers.clear();
        Ok(())
    }
}
