//! 50ms coalescing batch fetcher for Roblox thumbnail (100/call) and place-detail (50/call) APIs.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Initial CoalescingBatchFetcher grouping concurrent thumbnail requests into 100-item HTTP batches.

use crate::error::{SamError, SamResult};
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::{PipelineRequest, RobloxHttpPipeline};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};

/// Maximum thumbnail descriptors sent in a single `thumbnails/v1/batch` POST request.
pub const MAX_THUMBNAIL_BATCH_SIZE: usize = 100;

/// Maximum place IDs sent in a single `games/v1/games/multiget-place-details` GET request.
pub const MAX_PLACE_DETAILS_BATCH_SIZE: usize = 50;

/// Single item queued into Roblox's `POST /v1/batch` thumbnail endpoint.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThumbnailBatchRequestItem {
    /// Unique request correlation ID.
    #[serde(rename = "requestId")]
    pub request_id: String,
    /// Optional target asset/user/universe ID.
    #[serde(rename = "targetId", skip_serializing_if = "Option::is_none")]
    pub target_id: Option<u64>,
    /// Optional opaque player token for server-list headshot lookups.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    /// Roblox thumbnail type (e.g., `"AvatarHeadShot"`, `"GameIcon"`).
    #[serde(rename = "type")]
    pub item_type: String,
    /// Requested dimensions (e.g., `"48x48"`, `"150x150"`).
    pub size: String,
    /// Image format (`"Png"` or `"Webp"`).
    pub format: String,
    /// Whether circular cropping is requested.
    #[serde(rename = "isCircular")]
    pub is_circular: bool,
}

/// Resolved thumbnail item returned by `POST /v1/batch`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThumbnailBatchResponseItem {
    /// Echoed correlation ID.
    #[serde(rename = "requestId", default)]
    pub request_id: String,
    /// Target numeric ID if applicable.
    #[serde(rename = "targetId", default)]
    pub target_id: Option<u64>,
    /// Processing status (`"Completed"`, `"Pending"`, `"Blocked"`).
    #[serde(default)]
    pub state: String,
    /// CDN image URL when completed.
    #[serde(rename = "imageUrl", default)]
    pub image_url: Option<String>,
}

/// Summary place metadata returned by `multiget-place-details`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaceDetailSummary {
    /// Roblox Place ID.
    #[serde(rename = "placeId")]
    pub place_id: u64,
    /// Roblox Universe ID.
    #[serde(rename = "universeId", default)]
    pub universe_id: Option<u64>,
    /// Experience name.
    #[serde(default)]
    pub name: String,
    /// Whether the experience is playable.
    #[serde(rename = "isPlayable", default)]
    pub is_playable: bool,
}

#[derive(Debug, Deserialize)]
struct ThumbnailBatchEnvelope {
    #[serde(default)]
    data: Vec<ThumbnailBatchResponseItem>,
}

struct QueuedThumbnailWork {
    item: ThumbnailBatchRequestItem,
    responder: oneshot::Sender<SamResult<ThumbnailBatchResponseItem>>,
}

/// Coalesces concurrent thumbnail lookups over a short window into 100-item batch HTTP calls,
/// and chunks `multiget-place-details` calls at 50 IDs per request.
pub struct CoalescingBatchFetcher {
    thumb_tx: mpsc::UnboundedSender<QueuedThumbnailWork>,
    games_base_url: String,
}

impl CoalescingBatchFetcher {
    /// Spawns a background coalescing loop with `coalesce_window_ms` (recommended `50` ms).
    pub fn spawn<R: RegionLoginGate + 'static>(
        pipeline: Arc<RobloxHttpPipeline<R>>,
        thumbnails_base_url: impl Into<String>,
        games_base_url: impl Into<String>,
        coalesce_window_ms: u64,
    ) -> Self {
        let (thumb_tx, mut thumb_rx) = mpsc::unbounded_channel::<QueuedThumbnailWork>();
        let thumb_url = format!(
            "{}/v1/batch",
            thumbnails_base_url.into().trim_end_matches('/')
        );
        let window = Duration::from_millis(coalesce_window_ms.max(5));

        tokio::spawn(async move {
            while let Some(first) = thumb_rx.recv().await {
                let mut pending = vec![first];
                let deadline = tokio::time::Instant::now() + window;

                while pending.len() < MAX_THUMBNAIL_BATCH_SIZE {
                    match tokio::time::timeout_at(deadline, thumb_rx.recv()).await {
                        Ok(Some(next)) => pending.push(next),
                        Ok(None) | Err(_) => break,
                    }
                }

                flush_thumbnail_batch(&pipeline, &thumb_url, pending).await;
            }
        });

        Self {
            thumb_tx,
            games_base_url: games_base_url.into().trim_end_matches('/').to_owned(),
        }
    }

    /// Enqueues a single thumbnail lookup into the 50ms coalescing window.
    pub async fn fetch_thumbnail(
        &self,
        item: ThumbnailBatchRequestItem,
    ) -> SamResult<ThumbnailBatchResponseItem> {
        let (tx, rx) = oneshot::channel();
        self.thumb_tx
            .send(QueuedThumbnailWork {
                item,
                responder: tx,
            })
            .map_err(|_| SamError::internal("Thumbnail coalescer channel is closed"))?;

        rx.await
            .map_err(|_| SamError::internal("Thumbnail coalescer worker dropped response"))?
    }

    /// Fetches place details for `place_ids` chunked at 50 IDs per `multiget-place-details` call.
    pub async fn fetch_place_details<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        place_ids: &[u64],
    ) -> SamResult<Vec<PlaceDetailSummary>> {
        if place_ids.is_empty() {
            return Ok(Vec::new());
        }

        let mut results = Vec::with_capacity(place_ids.len());
        for chunk in place_ids.chunks(MAX_PLACE_DETAILS_BATCH_SIZE) {
            let query: String = chunk
                .iter()
                .map(|id| format!("placeIds={id}"))
                .collect::<Vec<_>>()
                .join("&");
            let req = PipelineRequest::new(
                Method::GET,
                format!(
                    "{}/v1/games/multiget-place-details?{query}",
                    self.games_base_url
                ),
            );
            let resp = pipeline.execute(&req).await?;
            if resp.status != 200 {
                return Err(SamError::roblox_api(format!(
                    "multiget-place-details returned HTTP {}",
                    resp.status
                )));
            }
            let page: Vec<PlaceDetailSummary> = serde_json::from_str(&resp.body).map_err(|err| {
                SamError::roblox_api(format!("Failed parsing place details JSON: {err}"))
            })?;
            results.extend(page);
        }
        Ok(results)
    }
}

async fn flush_thumbnail_batch<R: RegionLoginGate>(
    pipeline: &RobloxHttpPipeline<R>,
    thumb_url: &str,
    batch: Vec<QueuedThumbnailWork>,
) {
    let payload: Vec<&ThumbnailBatchRequestItem> = batch.iter().map(|w| &w.item).collect();
    let mut req = PipelineRequest::new(Method::POST, thumb_url);
    req.json_body = serde_json::to_value(&payload).ok();

    let response_map = match pipeline.execute(&req).await {
        Ok(resp) if resp.status == 200 => match serde_json::from_str::<ThumbnailBatchEnvelope>(&resp.body) {
            Ok(env) => Ok(env
                .data
                .into_iter()
                .map(|item| (item.request_id.clone(), item))
                .collect::<HashMap<_, _>>()),
            Err(err) => Err(SamError::roblox_api(format!(
                "Failed parsing thumbnails batch JSON: {err}"
            ))),
        },
        Ok(resp) => Err(SamError::roblox_api(format!(
            "Thumbnails batch endpoint returned HTTP {}",
            resp.status
        ))),
        Err(err) => Err(err),
    };

    match response_map {
        Ok(mut map) => {
            for work in batch {
                let outcome = map.remove(&work.item.request_id).ok_or_else(|| {
                    SamError::roblox_api(format!(
                        "Thumbnails batch response omitted requestId '{}'",
                        work.item.request_id
                    ))
                });
                let _ = work.responder.send(outcome);
            }
        }
        Err(err) => {
            let msg = err.message().to_owned();
            let code = err.code();
            for work in batch {
                let _ = work.responder.send(Err(SamError::new(code, msg.clone())));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proxy::{ProxyAssignmentResolver, ProxyRoutingPolicy, ReqwestTransportFactory};
    use crate::region::{
        ContinueAnywayOnceToken, GeoIpObservation, LoginTouchpoint, ProbeTransport, RegionVerdict,
    };
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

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

    struct EchoBatchResponder;
    impl Respond for EchoBatchResponder {
        fn respond(&self, request: &Request) -> ResponseTemplate {
            let items: Vec<serde_json::Value> =
                serde_json::from_slice(&request.body).unwrap_or_default();
            let data: Vec<serde_json::Value> = items
                .into_iter()
                .map(|item| {
                    let req_id = item
                        .get("requestId")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default();
                    serde_json::json!({
                        "requestId": req_id,
                        "state": "Completed",
                        "imageUrl": format!("https://tr.rbxcdn.com/{req_id}.png")
                    })
                })
                .collect();
            ResponseTemplate::new(200).set_body_json(serde_json::json!({ "data": data }))
        }
    }

    #[tokio::test]
    async fn coalesces_120_concurrent_thumbnail_requests_into_two_http_calls()
    -> Result<(), Box<dyn std::error::Error>> {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/batch"))
            .respond_with(EchoBatchResponder)
            .expect(2)
            .mount(&server)
            .await;

        let pipeline = Arc::new(RobloxHttpPipeline::new(
            Arc::new(ProxyAssignmentResolver::new(
                ProxyRoutingPolicy::AllowDirectFallback,
            )),
            Arc::new(ReqwestTransportFactory::new(5_000)),
            Arc::new(AllowAll),
            server.uri(),
            server.uri(),
        ));
        let fetcher = Arc::new(CoalescingBatchFetcher::spawn(
            pipeline,
            server.uri(),
            server.uri(),
            40,
        ));

        let mut handles = Vec::with_capacity(120);
        for idx in 0..120u64 {
            let f = Arc::clone(&fetcher);
            handles.push(tokio::spawn(async move {
                f.fetch_thumbnail(ThumbnailBatchRequestItem {
                    request_id: format!("req-{idx}"),
                    target_id: Some(idx),
                    token: None,
                    item_type: "AvatarHeadShot".to_owned(),
                    size: "48x48".to_owned(),
                    format: "Png".to_owned(),
                    is_circular: false,
                })
                .await
            }));
        }

        for (idx, handle) in handles.into_iter().enumerate() {
            let item = handle.await??;
            assert_eq!(item.request_id, format!("req-{idx}"));
            assert!(item.image_url.is_some());
        }
        Ok(())
    }
}
