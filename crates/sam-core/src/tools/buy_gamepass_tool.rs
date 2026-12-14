//! `BuyGamepassTool`: resolves `ProductId` & `SellerId`, enforces `purchased == true` receipt check.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-14): Mark BuyGamepassTool as single-account only to prevent accidental multi-account Robux spending.
//! - 1.0.1 (2026-12-14): Add live apis/game-passes product-info tier, inventory ownership pre-check, self-purchase guard, and required Origin/Referer headers.
//! - 1.0.0 (2026-12-13): Initial BuyGamepassTool validating ProductId, SellerId, ownership, and purchased==true receipts.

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

/// Static metadata for `BuyGamepassTool`.
pub const BUY_GAMEPASS_META: ToolMetadata = ToolMetadata {
    id: "buy_gamepass",
    name: "Buy Gamepass",
    description: "Purchases a Roblox game pass with strict ProductId/SellerId validation and receipt verification.",
    category: ToolCategory::CreatorAndEconomy,
    supports_batch: false,
    credential_requirement: CredentialRequirement::RequiresCookie,
};

#[derive(Debug, Deserialize)]
struct GamepassInfoJson {
    #[serde(rename = "ProductId", default)]
    product_id: Option<u64>,
    #[serde(rename = "PriceInRobux", default)]
    price_in_robux: Option<u64>,
    #[serde(rename = "IsForSale", default)]
    is_for_sale: bool,
    #[serde(rename = "Creator", default)]
    creator: Option<CreatorRefJson>,
}

#[derive(Debug, Deserialize)]
struct CreatorRefJson {
    #[serde(rename = "Id", default)]
    id: Option<u64>,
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

/// Purchases a game pass strictly verifying `product_id > 0`, `seller_id > 0`, and `purchased == true`.
pub struct BuyGamepassTool {
    economy_base_url: String,
    apis_base_url: String,
    inventory_base_url: String,
}

impl BuyGamepassTool {
    /// Creates a new `BuyGamepassTool` targeting `economy_base_url`.
    pub fn new(economy_base_url: impl Into<String>) -> Self {
        Self {
            economy_base_url: economy_base_url.into().trim_end_matches('/').to_owned(),
            apis_base_url: "https://apis.roblox.com".to_owned(),
            inventory_base_url: "https://inventory.roblox.com".to_owned(),
        }
    }

    /// Configures live `apis.roblox.com` and `inventory.roblox.com` base URLs.
    pub fn with_apis_and_inventory(
        mut self,
        apis_base_url: impl Into<String>,
        inventory_base_url: impl Into<String>,
    ) -> Self {
        self.apis_base_url = apis_base_url.into().trim_end_matches('/').to_owned();
        self.inventory_base_url = inventory_base_url.into().trim_end_matches('/').to_owned();
        self
    }

    /// Resolves game pass product metadata and executes the purchase through `pipeline`.
    pub async fn execute<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        audit_logger: Option<&StructuredAuditLogger>,
        account: &AccountRecord,
        gamepass_id: u64,
        max_price_robux: Option<u64>,
    ) -> ToolOutcome {
        if let Err(popup) =
            enforce_credential_requirement(&BUY_GAMEPASS_META, account, audit_logger)
        {
            return ToolOutcome::WarningPopup(popup);
        }

        if let Some(uid) = account.user_id {
            let mut own_req = PipelineRequest::new(
                Method::GET,
                format!(
                    "{}/v1/users/{uid}/items/GamePass/{gamepass_id}/is-owned",
                    self.inventory_base_url
                ),
            );
            own_req.account_id = Some(account.account_id);
            own_req.security_token = account.security_token.clone();
            if let Ok(own_resp) = pipeline.execute(&own_req).await
                && own_resp.status == 200
                && own_resp.body.trim().eq_ignore_ascii_case("true")
            {
                return ToolOutcome::Success {
                    summary: format!("Account already owns game pass {gamepass_id}"),
                    data: Some(json!({ "gamepass_id": gamepass_id, "already_owned": true })),
                };
            }
        }

        let mut info_req = PipelineRequest::new(
            Method::GET,
            format!(
                "{}/game-passes/v1/game-passes/{gamepass_id}/product-info",
                self.apis_base_url
            ),
        );
        info_req.account_id = Some(account.account_id);
        info_req.security_token = account.security_token.clone();

        let info_resp = match pipeline.execute(&info_req).await {
            Ok(r) if r.status == 200 => r,
            _ => {
                let mut fb_req = PipelineRequest::new(
                    Method::GET,
                    format!(
                        "{}/v1/game-pass/{gamepass_id}/game-pass-product-info",
                        self.economy_base_url
                    ),
                );
                fb_req.account_id = Some(account.account_id);
                fb_req.security_token = account.security_token.clone();
                match pipeline.execute(&fb_req).await {
                    Ok(r) if r.status == 200 => r,
                    Ok(r) => {
                        return ToolOutcome::Failed {
                            reason: format!("Gamepass product info returned HTTP {}", r.status),
                        };
                    }
                    Err(err) => {
                        return ToolOutcome::Failed {
                            reason: err.message().to_owned(),
                        };
                    }
                }
            }
        };

        let info: GamepassInfoJson = match serde_json::from_str(&info_resp.body) {
            Ok(i) => i,
            Err(err) => {
                return ToolOutcome::Failed {
                    reason: format!("Invalid gamepass product info JSON: {err}"),
                };
            }
        };

        if !info.is_for_sale {
            return ToolOutcome::Failed {
                reason: format!("Gamepass {gamepass_id} is not currently for sale"),
            };
        }

        let Some(product_id) = info.product_id.filter(|&id| id > 0) else {
            return ToolOutcome::Failed {
                reason: format!("Gamepass {gamepass_id} has no valid ProductId"),
            };
        };
        let Some(seller_id) = info.creator.and_then(|c| c.id).filter(|&id| id > 0) else {
            return ToolOutcome::Failed {
                reason: format!("Gamepass {gamepass_id} has no valid SellerId"),
            };
        };
        if account.user_id == Some(seller_id) {
            return ToolOutcome::Failed {
                reason: format!("Cannot buy own game pass {gamepass_id} (buyer matches seller {seller_id})"),
            };
        }
        let expected_price = info.price_in_robux.unwrap_or(0);
        if let Some(cap) = max_price_robux
            && expected_price > cap
        {
            return ToolOutcome::Failed {
                reason: format!(
                    "Gamepass price ({expected_price} Robux) exceeds caller limit ({cap} Robux)"
                ),
            };
        }

        let mut buy_req = PipelineRequest::new(
            Method::POST,
            format!("{}/v1/purchases/products/{product_id}", self.economy_base_url),
        );
        buy_req.account_id = Some(account.account_id);
        buy_req.user_id = account.user_id;
        buy_req.security_token = account.security_token.clone();
        buy_req.totp_secret = account.totp_secret.clone();
        buy_req
            .extra_headers
            .push(("Origin".to_owned(), "https://www.roblox.com".to_owned()));
        buy_req.extra_headers.push((
            "Referer".to_owned(),
            format!("https://www.roblox.com/game-pass/{gamepass_id}"),
        ));
        buy_req.json_body = Some(json!({
            "expectedCurrency": 1,
            "expectedPrice": expected_price,
            "expectedSellerId": seller_id,
        }));

        let buy_resp = match pipeline.execute(&buy_req).await {
            Ok(r) => r,
            Err(err) if err.code() == ErrorCode::InteractiveChallengeRequired => {
                return ToolOutcome::InteractiveChallengeRequired {
                    reason: err.message().to_owned(),
                    fallback_url: Some(format!("https://www.roblox.com/game-pass/{gamepass_id}")),
                };
            }
            Err(err) => {
                return ToolOutcome::Failed {
                    reason: err.message().to_owned(),
                };
            }
        };

        if buy_resp.status == 410 || buy_resp.status == 404 {
            return ToolOutcome::InteractiveChallengeRequired {
                reason: format!(
                    "Purchase endpoint returned HTTP {}; complete purchase in isolated browser",
                    buy_resp.status
                ),
                fallback_url: Some(format!("https://www.roblox.com/game-pass/{gamepass_id}")),
            };
        }
        if buy_resp.status != 200 {
            return ToolOutcome::Failed {
                reason: format!("Gamepass purchase rejected with HTTP {}", buy_resp.status),
            };
        }

        validate_purchase_receipt(
            &buy_resp.body,
            format!("Purchased game pass {gamepass_id} for {expected_price} Robux"),
            json!({
                "gamepass_id": gamepass_id,
                "product_id": product_id,
                "price_robux": expected_price,
            }),
        )
    }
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
        let detail = receipt
            .reason
            .or(receipt.error_msg)
            .unwrap_or_else(|| "PurchaseNotCompleted".to_owned());
        return ToolOutcome::Failed {
            reason: format!("Purchase declined by Roblox ({detail})"),
        };
    }

    ToolOutcome::Success {
        summary: success_summary,
        data: Some(success_data),
    }
}
