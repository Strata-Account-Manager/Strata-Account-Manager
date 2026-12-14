//! `OutfitViewerAndEquipTool`: inspects any user's outfits, equips in 4 steps, and reports missing assets.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-14): Compact outfit equip steps to keep module cleanly under line cap.
//! - 1.0.1 (2026-12-14): Upgrade outfit wear step to POST /v2/avatar/set-wearing-assets, add equipped_assets count, and route outfit requests through ProxyRouter account context.
//! - 1.0.0 (2026-12-13): Initial OutfitViewerAndEquipTool with 4-step equip flow and MissingAssetItem pricing.

use crate::account::AccountRecord;
use crate::diagnostics::StructuredAuditLogger;
use crate::error::{SamError, SamResult};
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::{PipelineRequest, RobloxHttpPipeline};
use crate::tools::{
    CredentialRequirement, ToolCategory, ToolMetadata, ToolOutcome, enforce_credential_requirement,
};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Static metadata for `OutfitViewerAndEquipTool`.
pub const OUTFIT_EQUIP_META: ToolMetadata = ToolMetadata {
    id: "outfit_viewer_and_equip",
    name: "Outfit Viewer & Equip",
    description: "Lists user outfits, applies avatar type/scales/colors/assets in 4 steps, and lists unowned items with Robux prices.",
    category: ToolCategory::SocialAndAvatar,
    supports_batch: false,
    credential_requirement: CredentialRequirement::RequiresCookie,
};

/// Summary entry for a single user outfit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserOutfitSummary {
    /// Outfit numeric ID.
    pub id: u64,
    /// Outfit display name.
    #[serde(default)]
    pub name: String,
    /// Whether the outfit can be modified.
    #[serde(rename = "isEditable", default)]
    pub is_editable: bool,
}

/// Unowned accessory or clothing item needed to complete an outfit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MissingAssetItem {
    /// Roblox asset ID.
    pub asset_id: u64,
    /// Catalog product ID required for purchase (if on sale).
    pub product_id: Option<u64>,
    /// Asset display name.
    pub name: String,
    /// Price in Robux when for sale.
    pub price_robux: Option<u64>,
    /// True if currently purchasable.
    pub is_for_sale: bool,
}

/// Result returned after running the 4-step outfit equip flow.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutfitEquipReport {
    /// Outfit ID applied.
    pub outfit_id: u64,
    /// Number of outfit assets successfully equipped.
    pub equipped_assets: usize,
    /// Missing unowned items priced via `economy/v2/assets/{id}/details`.
    pub missing_assets: Vec<MissingAssetItem>,
}

#[derive(Debug, Deserialize)]
struct OutfitsListResponse {
    #[serde(default)]
    data: Vec<UserOutfitSummary>,
}

#[derive(Debug, Deserialize)]
struct OutfitDetailsJson {
    #[serde(rename = "playerAvatarType", default)]
    player_avatar_type: Option<String>,
    #[serde(default)]
    scale: Option<Value>,
    #[serde(rename = "bodyColors", default)]
    body_colors: Option<Value>,
    #[serde(default)]
    assets: Vec<OutfitAssetRef>,
}

#[derive(Debug, Deserialize)]
struct OutfitAssetRef {
    id: u64,
}

#[derive(Debug, Deserialize)]
struct SetWearingResponse {
    #[serde(rename = "invalidAssetIds", default)]
    invalid_asset_ids: Vec<u64>,
}

#[derive(Debug, Deserialize)]
struct EconomyAssetDetailsJson {
    #[serde(rename = "Name", default)]
    name: String,
    #[serde(rename = "ProductId", default)]
    product_id: Option<u64>,
    #[serde(rename = "PriceInRobux", default)]
    price_in_robux: Option<u64>,
    #[serde(rename = "IsForSale", default)]
    is_for_sale: bool,
}

/// Views outfits of any Roblox user, equips outfits in 4 steps, and prices unowned items.
pub struct OutfitViewerAndEquipTool {
    avatar_base_url: String,
    economy_base_url: String,
}

impl OutfitViewerAndEquipTool {
    /// Creates a new `OutfitViewerAndEquipTool` targeting `avatar` and `economy` base URLs.
    pub fn new(avatar_base_url: impl Into<String>, economy_base_url: impl Into<String>) -> Self {
        Self {
            avatar_base_url: avatar_base_url.into().trim_end_matches('/').to_owned(),
            economy_base_url: economy_base_url.into().trim_end_matches('/').to_owned(),
        }
    }

    /// Lists outfits belonging to `target_user_id`.
    pub async fn list_user_outfits<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        target_user_id: u64,
    ) -> SamResult<Vec<UserOutfitSummary>> {
        self.list_user_outfits_for(pipeline, target_user_id, None)
            .await
    }

    /// Lists outfits belonging to `target_user_id`, routing via `account_id`'s proxy when supplied.
    pub async fn list_user_outfits_for<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        target_user_id: u64,
        account_id: Option<uuid::Uuid>,
    ) -> SamResult<Vec<UserOutfitSummary>> {
        let mut req = PipelineRequest::new(
            Method::GET,
            format!(
                "{}/v1/users/{target_user_id}/outfits?itemsPerPage=50",
                self.avatar_base_url
            ),
        );
        req.account_id = account_id;
        let resp = pipeline.execute(&req).await?;
        if resp.status != 200 {
            return Err(SamError::roblox_api(format!(
                "User outfits lookup returned HTTP {}",
                resp.status
            )));
        }
        let parsed: OutfitsListResponse = serde_json::from_str(&resp.body).map_err(|err| {
            SamError::roblox_api(format!("Failed parsing user outfits JSON: {err}"))
        })?;
        Ok(parsed.data)
    }

    /// Applies an outfit across 4 Roblox avatar endpoints and prices any `invalidAssetIds` returned.
    pub async fn equip_outfit<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        audit_logger: Option<&StructuredAuditLogger>,
        account: &AccountRecord,
        outfit_id: u64,
    ) -> Result<OutfitEquipReport, ToolOutcome> {
        if let Err(popup) =
            enforce_credential_requirement(&OUTFIT_EQUIP_META, account, audit_logger)
        {
            return Err(ToolOutcome::WarningPopup(popup));
        }

        let mut details_req = PipelineRequest::new(
            Method::GET,
            format!("{}/v1/outfits/{outfit_id}/details", self.avatar_base_url),
        );
        details_req.account_id = Some(account.account_id);
        details_req.security_token = account.security_token.clone();
        let details_resp = pipeline.execute(&details_req).await.map_err(|err| ToolOutcome::Failed {
            reason: err.message().to_owned(),
        })?;
        if details_resp.status != 200 {
            return Err(ToolOutcome::Failed {
                reason: format!("Outfit details returned HTTP {}", details_resp.status),
            });
        }
        let details: OutfitDetailsJson = serde_json::from_str(&details_resp.body).map_err(|err| {
            ToolOutcome::Failed { reason: format!("Invalid outfit details JSON: {err}") }
        })?;

        if let Some(avatar_type) = details.player_avatar_type {
            self.post_avatar_step(pipeline, account, "/v1/avatar/set-player-avatar-type", json!({ "playerAvatarType": avatar_type })).await?;
        }
        if let Some(scale) = details.scale {
            self.post_avatar_step(pipeline, account, "/v1/avatar/set-scales", scale).await?;
        }
        if let Some(colors) = details.body_colors {
            self.post_avatar_step(pipeline, account, "/v1/avatar/set-body-colors", colors).await?;
        }

        let asset_ids: Vec<u64> = details.assets.into_iter().map(|a| a.id).collect();
        let total_assets = asset_ids.len();
        let wear_resp = self
            .post_avatar_step(pipeline, account, "/v2/avatar/set-wearing-assets", json!({ "assetIds": asset_ids }))
            .await?;

        let invalid_ids = serde_json::from_str::<SetWearingResponse>(&wear_resp)
            .map(|r| r.invalid_asset_ids)
            .unwrap_or_default();
        let mut missing_assets = Vec::with_capacity(invalid_ids.len());
        for asset_id in invalid_ids {
            missing_assets.push(self.fetch_missing_asset_price(pipeline, asset_id).await);
        }

        Ok(OutfitEquipReport {
            outfit_id,
            equipped_assets: total_assets.saturating_sub(missing_assets.len()),
            missing_assets,
        })
    }

    async fn post_avatar_step<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        account: &AccountRecord,
        path: &str,
        body: Value,
    ) -> Result<String, ToolOutcome> {
        let mut req = PipelineRequest::new(Method::POST, format!("{}{path}", self.avatar_base_url));
        req.account_id = Some(account.account_id);
        req.security_token = account.security_token.clone();
        req.json_body = Some(body);

        let resp = pipeline
            .execute(&req)
            .await
            .map_err(|err| ToolOutcome::Failed {
                reason: err.message().to_owned(),
            })?;
        if resp.status != 200 {
            return Err(ToolOutcome::Failed {
                reason: format!("Outfit step '{path}' returned HTTP {}", resp.status),
            });
        }
        Ok(resp.body)
    }

    async fn fetch_missing_asset_price<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        asset_id: u64,
    ) -> MissingAssetItem {
        let req = PipelineRequest::new(
            Method::GET,
            format!("{}/v2/assets/{asset_id}/details", self.economy_base_url),
        );
        if let Ok(resp) = pipeline.execute(&req).await
            && resp.status == 200
            && let Ok(parsed) = serde_json::from_str::<EconomyAssetDetailsJson>(&resp.body)
        {
            return MissingAssetItem {
                asset_id,
                product_id: parsed.product_id,
                name: parsed.name,
                price_robux: parsed.price_in_robux,
                is_for_sale: parsed.is_for_sale,
            };
        }

        MissingAssetItem {
            asset_id,
            product_id: None,
            name: format!("Asset {asset_id}"),
            price_robux: None,
            is_for_sale: false,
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
    async fn equips_outfit_in_four_steps_and_returns_priced_missing_assets()
    -> Result<(), Box<dyn std::error::Error>> {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/outfits/900/details"))
            .respond_with(ResponseTemplate::new(200).set_body_string(
                r#"{"playerAvatarType":"R15","scale":{"height":1.0},"bodyColors":{"headColorId":1},"assets":[{"id":111},{"id":222},{"id":333}]}"#,
            ))
            .mount(&server)
            .await;
        for step in [
            "/v1/avatar/set-player-avatar-type",
            "/v1/avatar/set-scales",
            "/v1/avatar/set-body-colors",
        ] {
            Mock::given(method("POST"))
                .and(path(step))
                .respond_with(ResponseTemplate::new(200).set_body_string("{}"))
                .mount(&server)
                .await;
        }
        Mock::given(method("POST"))
            .and(path("/v2/avatar/set-wearing-assets"))
            .respond_with(
                ResponseTemplate::new(200).set_body_string(r#"{"invalidAssetIds":[222,333]}"#),
            )
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v2/assets/222/details"))
            .respond_with(ResponseTemplate::new(200).set_body_string(
                r#"{"Name":"Dark Valk","ProductId":9222,"PriceInRobux":150,"IsForSale":true}"#,
            ))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v2/assets/333/details"))
            .respond_with(ResponseTemplate::new(200).set_body_string(
                r#"{"Name":"Shadow Cape","ProductId":9333,"PriceInRobux":75,"IsForSale":true}"#,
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
        let mut acc = AccountRecord::new("outfit_tester", AccountLoginSource::Cookie);
        acc.security_token = Some(SecretString::new("cookie-outfit"));

        let tool = OutfitViewerAndEquipTool::new(server.uri(), server.uri());
        let report = tool
            .equip_outfit(&pipeline, None, &acc, 900)
            .await
            .map_err(|e| format!("{e:?}"))?;
        assert_eq!(report.missing_assets.len(), 2);
        assert_eq!(report.missing_assets[0].product_id, Some(9222));
        assert_eq!(report.missing_assets[0].price_robux, Some(150));
        assert_eq!(report.missing_assets[1].product_id, Some(9333));
        assert_eq!(report.missing_assets[1].price_robux, Some(75));
        Ok(())
    }
}
