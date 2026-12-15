//! Lightweight Roblox thumbnail client for `150x150` user avatar headshots and experience icons.
//!
//! All requests pass through [`RobloxHttpPipeline`] to honor per-account proxy isolation.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-15): Initial ThumbnailClient batching avatar headshots, universe icons, and bounded binary image downloads.

use crate::error::{SamError, SamResult};
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::{PipelineRequest, RobloxHttpPipeline};
use crate::storage::MAX_CACHED_IMAGE_BYTES;
use reqwest::Method;
use serde::Deserialize;
use std::collections::BTreeMap;
use uuid::Uuid;

const THUMB_BATCH_SIZE: usize = 50;

#[derive(Debug, Deserialize)]
struct ThumbnailEnvelope {
    #[serde(default)]
    data: Vec<ThumbnailEntry>,
}

#[derive(Debug, Deserialize)]
struct ThumbnailEntry {
    #[serde(rename = "targetId", default)]
    target_id: u64,
    #[serde(default)]
    state: String,
    #[serde(rename = "imageUrl", default)]
    image_url: Option<String>,
}

/// Fetches public `150x150` PNG thumbnail URLs and image bytes via [`RobloxHttpPipeline`].
pub struct ThumbnailClient {
    thumbnails_base_url: String,
}

impl ThumbnailClient {
    /// Creates a new client targeting `thumbnails_base_url` (e.g. `https://thumbnails.roblox.com`).
    pub fn new(thumbnails_base_url: impl Into<String>) -> Self {
        Self {
            thumbnails_base_url: thumbnails_base_url.into().trim_end_matches('/').to_owned(),
        }
    }

    /// Resolves `150x150` PNG avatar headshot URLs for `user_ids`.
    pub async fn fetch_avatar_headshot_urls<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        user_ids: &[u64],
        account_id: Option<Uuid>,
    ) -> SamResult<BTreeMap<u64, String>> {
        self.fetch_batch_urls(
            pipeline,
            "v1/users/avatar-headshot",
            "userIds",
            user_ids,
            account_id,
        )
        .await
    }

    /// Resolves `150x150` PNG experience icon URLs for `universe_ids`.
    pub async fn fetch_universe_icon_urls<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        universe_ids: &[u64],
        account_id: Option<Uuid>,
    ) -> SamResult<BTreeMap<u64, String>> {
        self.fetch_batch_urls(
            pipeline,
            "v1/games/icons",
            "universeIds",
            universe_ids,
            account_id,
        )
        .await
    }

    /// Downloads raw image bytes from a resolved Roblox CDN URL through `pipeline`.
    pub async fn download_image_bytes<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        image_url: &str,
        account_id: Option<Uuid>,
    ) -> SamResult<Vec<u8>> {
        let trimmed = image_url.trim();
        if !trimmed.starts_with("https://") && !trimmed.starts_with("http://127.0.0.1") {
            return Err(SamError::invalid_input("Thumbnail URL must use HTTPS"));
        }
        let mut req = PipelineRequest::new(Method::GET, trimmed);
        req.account_id = account_id;
        let (status, bytes) = pipeline.execute_bytes(&req).await?;
        if status != 200 {
            return Err(SamError::network(format!(
                "Thumbnail CDN returned HTTP {status}"
            )));
        }
        if bytes.is_empty() || bytes.len() > MAX_CACHED_IMAGE_BYTES {
            return Err(SamError::network(
                "Thumbnail binary payload is empty or exceeds size limit",
            ));
        }
        Ok(bytes)
    }

    async fn fetch_batch_urls<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        endpoint: &str,
        query_param: &str,
        ids: &[u64],
        account_id: Option<Uuid>,
    ) -> SamResult<BTreeMap<u64, String>> {
        let mut unique: Vec<u64> = ids.iter().copied().filter(|id| *id > 0).collect();
        unique.sort_unstable();
        unique.dedup();
        if unique.is_empty() {
            return Ok(BTreeMap::new());
        }

        let mut results = BTreeMap::new();
        for chunk in unique.chunks(THUMB_BATCH_SIZE) {
            let joined = chunk
                .iter()
                .map(u64::to_string)
                .collect::<Vec<_>>()
                .join(",");
            let url = format!(
                "{}/{endpoint}?{query_param}={joined}&size=150x150&format=Png&isCircular=false",
                self.thumbnails_base_url
            );
            let mut req = PipelineRequest::new(Method::GET, url);
            req.account_id = account_id;
            let resp = pipeline.execute(&req).await?;
            if resp.status != 200 {
                continue;
            }
            if let Ok(env) = serde_json::from_str::<ThumbnailEnvelope>(&resp.body) {
                for item in env.data {
                    if item.target_id > 0
                        && item.state.eq_ignore_ascii_case("Completed")
                        && let Some(u) = item.image_url.filter(|s| !s.trim().is_empty())
                    {
                        results.insert(item.target_id, u);
                    }
                }
            }
        }
        Ok(results)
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
    async fn fetches_avatar_urls_and_downloads_png_bytes() -> Result<(), Box<dyn std::error::Error>> {
        let server = MockServer::start().await;
        let png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR";
        Mock::given(method("GET"))
            .and(path("/v1/users/avatar-headshot"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "data": [{
                    "targetId": 42,
                    "state": "Completed",
                    "imageUrl": format!("{}/img/42.png", server.uri())
                }]
            })))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/img/42.png"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(png.as_slice()))
            .mount(&server)
            .await;

        let pipe = RobloxHttpPipeline::new(
            Arc::new(ProxyAssignmentResolver::new(ProxyRoutingPolicy::AllowDirectFallback)),
            Arc::new(ReqwestTransportFactory::new(5_000)),
            Arc::new(AllowAll),
            server.uri(),
            server.uri(),
        );
        let client = ThumbnailClient::new(server.uri());
        let urls = client.fetch_avatar_headshot_urls(&pipe, &[42], None).await?;
        let img_url = urls.get(&42).ok_or("missing avatar url")?;
        let bytes = client.download_image_bytes(&pipe, img_url, None).await?;
        assert_eq!(bytes, png);
        Ok(())
    }
}
