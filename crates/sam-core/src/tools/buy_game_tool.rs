//! `BuyPaidGameTool`: resolves true `ProductId` (never `place_id`) and validates `purchased == true`.
//!
//! @version 1.0.3
//! Changelog:
//! - 1.0.3 (2026-12-15): Surface exact Roblox JSON error details on non-200 purchase responses.
//! - 1.0.2 (2026-12-14): Mark BuyPaidGameTool as single-account only to prevent accidental multi-account Robux spending.
//! - 1.0.1 (2026-12-14): Add self-purchase guard and required Origin/Referer headers on economy purchase POST.
//! - 1.0.0 (2026-12-13): Initial BuyPaidGameTool requiring valid ProductId, checking ownership, and verifying purchased==true.

use crate::account::AccountRecord;
use crate::diagnostics::StructuredAuditLogger;
use crate::error::ErrorCode;
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::{
    PipelineRequest, RobloxHttpPipeline, extract_roblox_error_detail,
};
use crate::tools::buy_gamepass_tool::validate_purchase_receipt;
use crate::tools::{
    CredentialRequirement, ToolCategory, ToolMetadata, ToolOutcome, enforce_credential_requirement,
};
use reqwest::Method;
use serde::Deserialize;
use serde_json::json;

/// Static metadata for `BuyPaidGameTool`.
pub const BUY_PAID_GAME_META: ToolMetadata = ToolMetadata {
    id: "buy_paid_game",
    name: "Buy Paid Experience",
    description: "Purchases access to a paid Roblox experience with strict ProductId resolution and receipt validation.",
    category: ToolCategory::CreatorAndEconomy,
    supports_batch: false,
    credential_requirement: CredentialRequirement::RequiresCookie,
};

#[derive(Debug, Deserialize)]
struct PlaceProductDetailsJson {
    #[serde(rename = "ProductId", default)]
    product_id: Option<u64>,
    #[serde(rename = "PriceInRobux", default)]
    price_in_robux: Option<u64>,
    #[serde(rename = "IsForSale", default)]
    is_for_sale: bool,
    #[serde(rename = "Creator", default)]
    creator: Option<PlaceCreatorJson>,
}

#[derive(Debug, Deserialize)]
struct PlaceCreatorJson {
    #[serde(rename = "Id", default)]
    id: Option<u64>,
}

/// Purchases a paid Roblox place strictly resolving `ProductId` and verifying `purchased == true`.
pub struct BuyPaidGameTool {
    economy_base_url: String,
    inventory_base_url: String,
}

impl BuyPaidGameTool {
    /// Creates a new `BuyPaidGameTool` targeting `economy` and `inventory` base URLs.
    pub fn new(
        economy_base_url: impl Into<String>,
        inventory_base_url: impl Into<String>,
    ) -> Self {
        Self {
            economy_base_url: economy_base_url.into().trim_end_matches('/').to_owned(),
            inventory_base_url: inventory_base_url.into().trim_end_matches('/').to_owned(),
        }
    }

    /// Resolves `ProductId` for `place_id`, checks ownership, and verifies `purchased == true`.
    pub async fn execute<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        audit_logger: Option<&StructuredAuditLogger>,
        account: &AccountRecord,
        place_id: u64,
        max_price_robux: Option<u64>,
    ) -> ToolOutcome {
        if let Err(popup) =
            enforce_credential_requirement(&BUY_PAID_GAME_META, account, audit_logger)
        {
            return ToolOutcome::WarningPopup(popup);
        }

        // Check existing ownership first when user_id is known.
        if let Some(uid) = account.user_id {
            let mut own_req = PipelineRequest::new(
                Method::GET,
                format!(
                    "{}/v1/users/{uid}/items/Asset/{place_id}/is-owned",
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
                    summary: format!("Account already owns paid experience {place_id}"),
                    data: Some(json!({ "place_id": place_id, "already_owned": true })),
                };
            }
        }

        // Resolve real ProductId from economy details (NEVER substitute place_id as product_id).
        let mut details_req = PipelineRequest::new(
            Method::GET,
            format!("{}/v2/assets/{place_id}/details", self.economy_base_url),
        );
        details_req.account_id = Some(account.account_id);
        details_req.security_token = account.security_token.clone();

        let details_resp = match pipeline.execute(&details_req).await {
            Ok(r) if r.status == 200 => r,
            Ok(r) => {
                return ToolOutcome::Failed {
                    reason: format!("Paid game details returned HTTP {}", r.status),
                };
            }
            Err(err) => {
                return ToolOutcome::Failed {
                    reason: err.message().to_owned(),
                };
            }
        };

        let details: PlaceProductDetailsJson = match serde_json::from_str(&details_resp.body) {
            Ok(d) => d,
            Err(err) => {
                return ToolOutcome::Failed {
                    reason: format!("Invalid paid game details JSON: {err}"),
                };
            }
        };

        if !details.is_for_sale {
            return ToolOutcome::Failed {
                reason: format!("Experience {place_id} is not currently for sale"),
            };
        }
        let Some(product_id) = details.product_id.filter(|&id| id > 0) else {
            return ToolOutcome::Failed {
                reason: format!(
                    "Experience {place_id} returned no valid ProductId; refusing to substitute place_id"
                ),
            };
        };
        let Some(seller_id) = details.creator.and_then(|c| c.id).filter(|&id| id > 0) else {
            return ToolOutcome::Failed {
                reason: format!("Experience {place_id} returned no valid SellerId"),
            };
        };
        if account.user_id == Some(seller_id) {
            return ToolOutcome::Failed {
                reason: format!(
                    "Cannot buy own paid experience {place_id} (buyer matches seller {seller_id})"
                ),
            };
        }
        let expected_price = details.price_in_robux.unwrap_or(0);
        if let Some(cap) = max_price_robux
            && expected_price > cap
        {
            return ToolOutcome::Failed {
                reason: format!(
                    "Experience price ({expected_price} Robux) exceeds caller limit ({cap} Robux)"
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
            format!("https://www.roblox.com/games/{place_id}"),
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
                    fallback_url: Some(format!("https://www.roblox.com/games/{place_id}")),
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
                    "Paid game purchase endpoint returned HTTP {}; complete purchase in isolated browser",
                    buy_resp.status
                ),
                fallback_url: Some(format!("https://www.roblox.com/games/{place_id}")),
            };
        }
        if buy_resp.status != 200 {
            let detail = extract_roblox_error_detail(&buy_resp.body)
                .map(|d| format!(" — {d}"))
                .unwrap_or_default();
            return ToolOutcome::Failed {
                reason: format!("Paid game purchase rejected (HTTP {}){detail}", buy_resp.status),
            };
        }

        validate_purchase_receipt(
            &buy_resp.body,
            format!("Purchased paid experience {place_id} for {expected_price} Robux"),
            json!({
                "place_id": place_id,
                "product_id": product_id,
                "price_robux": expected_price,
            }),
        )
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
    async fn fails_honestly_when_http_200_returns_purchased_false_insufficient_funds()
    -> Result<(), Box<dyn std::error::Error>> {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v2/assets/12345/details"))
            .respond_with(ResponseTemplate::new(200).set_body_string(
                r#"{"ProductId":99001,"PriceInRobux":25,"IsForSale":true,"Creator":{"Id":77}}"#,
            ))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/v1/purchases/products/99001"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_string(r#"{"purchased":false,"reason":"InsufficientFunds"}"#),
            )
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
        let mut acc = AccountRecord::new("buyer", AccountLoginSource::Cookie);
        acc.security_token = Some(SecretString::new("cookie-buy"));

        let tool = BuyPaidGameTool::new(server.uri(), server.uri());
        let outcome = tool.execute(&pipeline, None, &acc, 12_345, Some(100)).await;
        match outcome {
            ToolOutcome::Failed { reason } => {
                assert!(reason.contains("InsufficientFunds"));
            }
            other => panic!("Expected Failed(InsufficientFunds), got {other:?}"),
        }
        Ok(())
    }
}
