//! `BuyGamepassTool`: resolves game pass pricing, enforces ownership & self-purchase guards,
//! propagates 2FA challenges, and verifies `purchased == true` receipts.
//!
//! @version 1.0.5
//! Changelog:
//! - 1.0.5 (2026-12-15): Surface exact Roblox JSON error details on non-200 purchase responses.
//! - 1.0.4 (2026-12-14): Delegate multi-tier metadata, ownership, and receipt helpers to gamepass_purchase_resolver.rs.
//! - 1.0.3 (2026-12-14): Auto-resolve missing user_id, parse camelCase & PascalCase fields, detect Private universe 404, and add apis/game-passes purchase fallback.
//! - 1.0.2 (2026-12-14): Mark BuyGamepassTool as single-account only to prevent accidental multi-account Robux spending.

use crate::account::AccountRecord;
use crate::diagnostics::StructuredAuditLogger;
use crate::error::ErrorCode;
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::{
    PipelineRequest, RobloxHttpPipeline, extract_roblox_error_detail,
};
use crate::tools::gamepass_purchase_resolver::{
    check_already_owned, resolve_authenticated_uid, resolve_gamepass_metadata,
};
pub(crate) use crate::tools::gamepass_purchase_resolver::validate_purchase_receipt;
use crate::tools::{
    CredentialRequirement, ToolCategory, ToolMetadata, ToolOutcome, enforce_credential_requirement,
};
use reqwest::Method;
use serde_json::json;

/// Static metadata for `BuyGamepassTool`.
pub const BUY_GAMEPASS_META: ToolMetadata = ToolMetadata {
    id: "buy_gamepass",
    name: "Buy Gamepass",
    description: "Purchases a Roblox game pass with multi-tier metadata lookup, ownership/self-buy guards, 2FA challenge support, and receipt verification.",
    category: ToolCategory::CreatorAndEconomy,
    supports_batch: false,
    credential_requirement: CredentialRequirement::RequiresCookie,
};

/// Purchases a game pass strictly verifying metadata, ownership, and `purchased == true`.
pub struct BuyGamepassTool {
    economy_base_url: String,
    apis_base_url: String,
    inventory_base_url: String,
    users_base_url: String,
}

impl BuyGamepassTool {
    /// Creates a new `BuyGamepassTool` targeting `economy_base_url`.
    pub fn new(economy_base_url: impl Into<String>) -> Self {
        Self {
            economy_base_url: economy_base_url.into().trim_end_matches('/').to_owned(),
            apis_base_url: "https://apis.roblox.com".to_owned(),
            inventory_base_url: "https://inventory.roblox.com".to_owned(),
            users_base_url: "https://users.roblox.com".to_owned(),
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

    /// Configures `users.roblox.com` base URL for resolving missing `user_id` on cookie accounts.
    pub fn with_users_url(mut self, users_base_url: impl Into<String>) -> Self {
        self.users_base_url = users_base_url.into().trim_end_matches('/').to_owned();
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
        if gamepass_id == 0 {
            return ToolOutcome::Failed {
                reason: "Enter a valid Gamepass URL or numeric Gamepass ID".to_owned(),
            };
        }

        let effective_uid = match account.user_id {
            Some(uid) if uid > 0 => Some(uid),
            _ => resolve_authenticated_uid(pipeline, &self.users_base_url, account).await,
        };

        if let Some(uid) = effective_uid
            && check_already_owned(pipeline, &self.inventory_base_url, account, uid, gamepass_id).await
        {
            return ToolOutcome::Success {
                summary: format!("Account already owns game pass {gamepass_id}"),
                data: Some(json!({ "gamepass_id": gamepass_id, "already_owned": true })),
            };
        }

        let (info, private_404) = match resolve_gamepass_metadata(
            pipeline,
            &self.apis_base_url,
            &self.economy_base_url,
            account,
            gamepass_id,
        )
        .await
        {
            Ok(pair) => pair,
            Err(reason) => return ToolOutcome::Failed { reason },
        };

        if private_404 {
            return ToolOutcome::Failed {
                reason: format!(
                    "Gamepass {gamepass_id} belongs to a Private / unpublished Universe (HTTP 404). Publish the experience first before purchasing."
                ),
            };
        }

        let expected_price_opt = info
            .price_in_robux
            .or_else(|| info.price_information.as_ref().and_then(|p| p.default_price_in_robux));
        if !info.is_for_sale || expected_price_opt.is_none() {
            return ToolOutcome::Failed {
                reason: format!("Gamepass {gamepass_id} is not currently for sale"),
            };
        }
        let expected_price = expected_price_opt.unwrap_or(0);

        let seller_id = info
            .creator
            .as_ref()
            .and_then(|c| c.id)
            .or(info.seller_id)
            .filter(|&id| id > 0);
        let Some(seller_id) = seller_id else {
            return ToolOutcome::Failed {
                reason: format!("Gamepass {gamepass_id} has no valid SellerId"),
            };
        };
        if effective_uid == Some(seller_id) {
            return ToolOutcome::Failed {
                reason: format!(
                    "Cannot buy your own game pass {gamepass_id} (buyer matches creator {seller_id}). Use a different account."
                ),
            };
        }
        if let Some(cap) = max_price_robux
            && expected_price > cap
        {
            return ToolOutcome::Failed {
                reason: format!(
                    "Gamepass price ({expected_price} Robux) exceeds max limit ({cap} Robux)"
                ),
            };
        }

        let product_id = info.product_id.filter(|&id| id > 0);
        let mut purchase_urls = Vec::new();
        if let Some(pid) = product_id {
            purchase_urls.push(format!("{}/v1/purchases/products/{pid}", self.economy_base_url));
        }
        purchase_urls.push(format!(
            "{}/game-passes/v1/game-passes/{gamepass_id}/purchase",
            self.apis_base_url
        ));

        let mut last_status = 0u16;
        for url in purchase_urls {
            let mut buy_req = PipelineRequest::new(Method::POST, url);
            buy_req.account_id = Some(account.account_id);
            buy_req.user_id = effective_uid;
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
                Err(err) => return ToolOutcome::Failed { reason: err.message().to_owned() },
            };

            if buy_resp.status == 404 || buy_resp.status == 410 {
                last_status = buy_resp.status;
                continue;
            }
            if buy_resp.status != 200 {
                let detail = extract_roblox_error_detail(&buy_resp.body)
                    .map(|d| format!(" — {d}"))
                    .unwrap_or_default();
                return ToolOutcome::Failed {
                    reason: format!("Gamepass purchase rejected (HTTP {}){detail}", buy_resp.status),
                };
            }

            let title_suffix = info
                .name
                .as_deref()
                .filter(|n| !n.trim().is_empty())
                .map(|n| format!(" '{n}'"))
                .unwrap_or_default();
            return validate_purchase_receipt(
                &buy_resp.body,
                format!("Purchased game pass {gamepass_id}{title_suffix} for {expected_price} Robux"),
                json!({
                    "gamepass_id": gamepass_id,
                    "product_id": product_id,
                    "price_robux": expected_price,
                }),
            );
        }

        ToolOutcome::InteractiveChallengeRequired {
            reason: format!(
                "Purchase endpoints returned HTTP {last_status}; complete purchase in Open Browser"
            ),
            fallback_url: Some(format!("https://www.roblox.com/game-pass/{gamepass_id}")),
        }
    }
}
