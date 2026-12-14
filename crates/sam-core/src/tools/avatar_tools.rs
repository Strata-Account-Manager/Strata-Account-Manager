//! `AvatarInspectorTool` and thread-safe `AutoAvatarBundleTool` with deduplicated bundle caching.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-14): Split AvatarInspectorTool into avatar_inspector_tool.rs and keep AutoAvatarBundleTool here.
//! - 1.0.1 (2026-12-14): Upgrade AutoAvatarBundleTool to POST /v2/avatar/set-wearing-assets preserving worn accessories + free-bundle auto selection, and fetch headshot thumbnails in AvatarInspectorTool.
//! - 1.0.0 (2026-12-13): Initial AvatarInspectorTool and AutoAvatarBundleTool with double-checked RwLock bundle cache.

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
use std::collections::HashMap;
use tokio::sync::RwLock;

/// Static metadata for `AutoAvatarBundleTool`.
pub const AUTO_AVATAR_BUNDLE_META: ToolMetadata = ToolMetadata {
    id: "auto_avatar_bundle",
    name: "Auto Equip Bundle",
    description: "Equips a standard catalog bundle using a thread-safe cached bundle asset list.",
    category: ToolCategory::SocialAndAvatar,
    supports_batch: true,
    credential_requirement: CredentialRequirement::RequiresCookie,
};

/// Verified 0-Robux full-body Roblox catalog bundles used when `bundle_id == 0`.
pub const FREE_AVATAR_BUNDLE_IDS: [u64; 4] = [126, 239, 282, 109];

#[derive(Debug, Deserialize)]
struct BundleDetailsJson {
    #[serde(default)]
    items: Vec<BundleItemJson>,
}

#[derive(Debug, Deserialize)]
struct BundleItemJson {
    id: u64,
    #[serde(rename = "type", default)]
    item_type: String,
}

#[derive(Debug, Deserialize)]
struct CurrentlyWearingJson {
    #[serde(rename = "assetIds", default)]
    asset_ids: Vec<u64>,
}

/// Equips catalog bundles across accounts while caching bundle asset lists safely under an async `RwLock`.
pub struct AutoAvatarBundleTool {
    catalog_base_url: String,
    avatar_base_url: String,
    bundle_cache: RwLock<HashMap<u64, Vec<u64>>>,
}

impl AutoAvatarBundleTool {
    /// Creates a new `AutoAvatarBundleTool` targeting `catalog_base_url` and `avatar_base_url`.
    pub fn new(catalog_base_url: impl Into<String>, avatar_base_url: impl Into<String>) -> Self {
        Self {
            catalog_base_url: catalog_base_url.into().trim_end_matches('/').to_owned(),
            avatar_base_url: avatar_base_url.into().trim_end_matches('/').to_owned(),
            bundle_cache: RwLock::new(HashMap::new()),
        }
    }

    /// Loads bundle asset IDs (fetching once per `bundle_id` across concurrent callers) and equips them.
    pub async fn equip_bundle<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        audit_logger: Option<&StructuredAuditLogger>,
        account: &AccountRecord,
        bundle_id: u64,
    ) -> ToolOutcome {
        if let Err(popup) =
            enforce_credential_requirement(&AUTO_AVATAR_BUNDLE_META, account, audit_logger)
        {
            return ToolOutcome::WarningPopup(popup);
        }

        let effective_bundle_id = if bundle_id == 0 {
            let idx = (account.account_id.as_u128() as usize) % FREE_AVATAR_BUNDLE_IDS.len();
            FREE_AVATAR_BUNDLE_IDS[idx]
        } else {
            bundle_id
        };

        let bundle_assets = match self.resolve_bundle_assets(pipeline, effective_bundle_id).await {
            Ok(ids) => ids,
            Err(outcome) => return outcome,
        };

        // Merge with existing worn accessories when user_id is known so hats/hair are preserved.
        let mut merged_ids = bundle_assets.clone();
        if let Some(uid) = account.user_id {
            let mut cur_req = PipelineRequest::new(
                Method::GET,
                format!("{}/v1/users/{uid}/currently-wearing", self.avatar_base_url),
            );
            cur_req.account_id = Some(account.account_id);
            cur_req.security_token = account.security_token.clone();
            if let Ok(cur_resp) = pipeline.execute(&cur_req).await
                && cur_resp.status == 200
                && let Ok(parsed) = serde_json::from_str::<CurrentlyWearingJson>(&cur_resp.body)
            {
                for aid in parsed.asset_ids {
                    if !merged_ids.contains(&aid) {
                        merged_ids.push(aid);
                    }
                }
            }
        }

        // Roblox retired /v1/avatar/set-wearing-assets in Dec 2025; use /v2.
        let mut req = PipelineRequest::new(
            Method::POST,
            format!("{}/v2/avatar/set-wearing-assets", self.avatar_base_url),
        );
        req.account_id = Some(account.account_id);
        req.security_token = account.security_token.clone();
        req.json_body = Some(json!({ "assetIds": merged_ids }));

        match pipeline.execute(&req).await {
            Ok(resp) if resp.status == 200 => ToolOutcome::Success {
                summary: format!(
                    "Equipped bundle {effective_bundle_id} ({} bundle assets, {} total worn)",
                    bundle_assets.len(),
                    merged_ids.len()
                ),
                data: Some(json!({
                    "bundle_id": effective_bundle_id,
                    "asset_ids": merged_ids,
                })),
            },
            Ok(resp) => ToolOutcome::Failed {
                reason: format!("set-wearing-assets v2 returned HTTP {}", resp.status),
            },
            Err(err) => ToolOutcome::Failed {
                reason: err.message().to_owned(),
            },
        }
    }

    async fn resolve_bundle_assets<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        bundle_id: u64,
    ) -> Result<Vec<u64>, ToolOutcome> {
        if let Some(cached) = self.bundle_cache.read().await.get(&bundle_id).cloned() {
            return Ok(cached);
        }

        // Write lock serializes cold cache misses so concurrent callers fetch bundle details once.
        let mut guard = self.bundle_cache.write().await;
        if let Some(cached) = guard.get(&bundle_id).cloned() {
            return Ok(cached);
        }

        let req = PipelineRequest::new(
            Method::GET,
            format!("{}/v1/bundles/{bundle_id}/details", self.catalog_base_url),
        );
        let resp = pipeline
            .execute(&req)
            .await
            .map_err(|err| ToolOutcome::Failed {
                reason: err.message().to_owned(),
            })?;
        if resp.status != 200 {
            return Err(ToolOutcome::Failed {
                reason: format!("Bundle details lookup returned HTTP {}", resp.status),
            });
        }

        let parsed: BundleDetailsJson =
            serde_json::from_str(&resp.body).map_err(|err| ToolOutcome::Failed {
                reason: format!("Invalid bundle details JSON: {err}"),
            })?;
        let asset_ids: Vec<u64> = parsed
            .items
            .into_iter()
            .filter(|i| i.item_type.eq_ignore_ascii_case("Asset"))
            .map(|i| i.id)
            .collect();

        guard.insert(bundle_id, asset_ids.clone());
        Ok(asset_ids)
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
    async fn ten_concurrent_calls_fetch_bundle_details_strictly_once()
    -> Result<(), Box<dyn std::error::Error>> {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/bundles/500/details"))
            .respond_with(ResponseTemplate::new(200).set_body_string(
                r#"{"items":[{"id":10,"type":"Asset"},{"id":20,"type":"Asset"}]}"#,
            ))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/v2/avatar/set-wearing-assets"))
            .respond_with(ResponseTemplate::new(200).set_body_string(r#"{"success":true}"#))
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
        let tool = Arc::new(AutoAvatarBundleTool::new(server.uri(), server.uri()));

        let mut handles = Vec::new();
        for i in 0..10 {
            let p = Arc::clone(&pipeline);
            let t = Arc::clone(&tool);
            handles.push(tokio::spawn(async move {
                let mut acc = AccountRecord::new(format!("av_{i}"), AccountLoginSource::Cookie);
                acc.security_token = Some(SecretString::new("cookie-av"));
                t.equip_bundle(&p, None, &acc, 500).await
            }));
        }
        for h in handles {
            assert!(h.await?.is_success());
        }
        Ok(())
    }
}
