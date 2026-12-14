//! Multi-tier game pass metadata, ownership, and visibility resolver for `BuyGamepassTool`.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-14): Preserve canonical Roblox decline code alongside friendly English explanation in validate_purchase_receipt.
//! - 1.0.0 (2026-12-14): Split metadata lookup, user_id resolution, inventory ownership check, and decline reason translation from buy_gamepass_tool.rs.

use crate::account::AccountRecord;
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::{PipelineRequest, RobloxHttpPipeline};
use crate::tools::ToolOutcome;
use reqwest::Method;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct AuthMeJson {
    id: u64,
}

#[derive(Debug, Deserialize)]
pub(crate) struct PriceInfoNested {
    #[serde(rename = "defaultPriceInRobux", default)]
    pub default_price_in_robux: Option<u64>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct GamepassInfoJson {
    #[serde(rename = "ProductId", alias = "productId", default)]
    pub product_id: Option<u64>,
    #[serde(rename = "PriceInRobux", alias = "priceInRobux", alias = "price", default)]
    pub price_in_robux: Option<u64>,
    #[serde(rename = "priceInformation", default)]
    pub price_information: Option<PriceInfoNested>,
    #[serde(rename = "IsForSale", alias = "isForSale", default)]
    pub is_for_sale: bool,
    #[serde(rename = "Name", alias = "name", default)]
    pub name: Option<String>,
    #[serde(rename = "Creator", alias = "creator", default)]
    pub creator: Option<CreatorRefJson>,
    #[serde(rename = "sellerId", alias = "SellerId", default)]
    pub seller_id: Option<u64>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct CreatorRefJson {
    #[serde(rename = "Id", alias = "id", default)]
    pub id: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct InventoryItemsEnvelope {
    #[serde(default)]
    data: Vec<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct PurchaseReceiptJson {
    #[serde(default)]
    pub purchased: bool,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(rename = "errorMsg", default)]
    pub error_msg: Option<String>,
}

pub(crate) async fn resolve_authenticated_uid<R: RegionLoginGate>(
    pipeline: &RobloxHttpPipeline<R>,
    users_base_url: &str,
    account: &AccountRecord,
) -> Option<u64> {
    let mut req = PipelineRequest::new(Method::GET, format!("{users_base_url}/v1/users/authenticated"));
    req.account_id = Some(account.account_id);
    req.security_token = account.security_token.clone();
    let resp = pipeline.execute(&req).await.ok()?;
    if resp.status != 200 {
        return None;
    }
    serde_json::from_str::<AuthMeJson>(&resp.body).ok().map(|u| u.id)
}

pub(crate) async fn check_already_owned<R: RegionLoginGate>(
    pipeline: &RobloxHttpPipeline<R>,
    inventory_base_url: &str,
    account: &AccountRecord,
    uid: u64,
    gamepass_id: u64,
) -> bool {
    let mut req = PipelineRequest::new(
        Method::GET,
        format!("{inventory_base_url}/v1/users/{uid}/items/GamePass/{gamepass_id}"),
    );
    req.account_id = Some(account.account_id);
    req.security_token = account.security_token.clone();
    if let Ok(resp) = pipeline.execute(&req).await
        && resp.status == 200
        && let Ok(env) = serde_json::from_str::<InventoryItemsEnvelope>(&resp.body)
        && !env.data.is_empty()
    {
        return true;
    }
    let mut req2 = PipelineRequest::new(
        Method::GET,
        format!("{inventory_base_url}/v1/users/{uid}/items/GamePass/{gamepass_id}/is-owned"),
    );
    req2.account_id = Some(account.account_id);
    req2.security_token = account.security_token.clone();
    pipeline
        .execute(&req2)
        .await
        .is_ok_and(|r| r.status == 200 && r.body.trim().eq_ignore_ascii_case("true"))
}

pub(crate) async fn resolve_gamepass_metadata<R: RegionLoginGate>(
    pipeline: &RobloxHttpPipeline<R>,
    apis_base_url: &str,
    economy_base_url: &str,
    account: &AccountRecord,
    gamepass_id: u64,
) -> Result<(GamepassInfoJson, bool), String> {
    let details_url = format!("{apis_base_url}/game-passes/v1/game-passes/{gamepass_id}/details");
    let tiers = [
        format!("{apis_base_url}/game-passes/v1/game-passes/{gamepass_id}/product-info"),
        details_url.clone(),
        format!("{economy_base_url}/v1/game-pass/{gamepass_id}/game-pass-product-info"),
    ];
    for url in tiers {
        let mut req = PipelineRequest::new(Method::GET, url.clone());
        req.account_id = Some(account.account_id);
        req.security_token = account.security_token.clone();
        if let Ok(resp) = pipeline.execute(&req).await
            && resp.status == 200
            && let Ok(parsed) = serde_json::from_str::<GamepassInfoJson>(&resp.body)
        {
            let mut is_private_404 = false;
            if url != details_url {
                let mut vis_req = PipelineRequest::new(Method::GET, details_url.clone());
                vis_req.account_id = Some(account.account_id);
                vis_req.security_token = account.security_token.clone();
                if let Ok(vis) = pipeline.execute(&vis_req).await
                    && vis.status == 404
                {
                    is_private_404 = true;
                }
            }
            return Ok((parsed, is_private_404));
        }
    }
    Err(format!(
        "Could not resolve product metadata for Gamepass {gamepass_id}. Verify the link or account access."
    ))
}

/// Validates that Roblox's HTTP 200 purchase JSON explicitly returned `purchased == true`.
pub(crate) fn validate_purchase_receipt(
    body: &str,
    success_summary: String,
    success_data: serde_json::Value,
) -> ToolOutcome {
    let receipt: PurchaseReceiptJson = match serde_json::from_str(body) {
        Ok(r) => r,
        Err(err) => {
            return ToolOutcome::Failed {
                reason: format!("Invalid purchase receipt JSON: {err}"),
            };
        }
    };
    if !receipt.purchased {
        let raw = receipt
            .reason
            .or(receipt.error_msg)
            .unwrap_or_else(|| "PurchaseNotCompleted".to_owned());
        let friendly = match raw.as_str() {
            "AlreadyOwned" => "Account already owns this game pass",
            "InsufficientFunds" => "Insufficient Robux balance to complete this purchase",
            "CannotBuyOwnItem" => "Cannot purchase your own game pass",
            "PriceChanged" => "Game pass price changed on Roblox; retry to refresh price",
            "EconomyDisabled" => "Roblox economy purchases are temporarily disabled",
            "TwoStepVerificationRequired" => "Two-step verification is required for this purchase",
            "ItemNotForSale" => "This game pass is not for sale",
            "InvalidArguments" => "Invalid purchase arguments (cannot buy own item or already owned)",
            _ => raw.as_str(),
        };
        return ToolOutcome::Failed {
            reason: format!("Purchase declined by Roblox: {friendly} [{raw}]"),
        };
    }
    ToolOutcome::Success {
        summary: success_summary,
        data: Some(success_data),
    }
}
