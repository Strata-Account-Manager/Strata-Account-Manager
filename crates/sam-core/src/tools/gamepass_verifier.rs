//! Two-way Creator Hub + Public Store game pass verifier preventing false or Private-404 passes.
//!
//! Confirms both that the newly created `gamePassId` exists inside the chosen Universe's
//! Creator Hub pass list (`passView=Full`) and whether the public store `product-info` endpoint
//! exposes it as on-sale at the expected Robux price, surfacing honest warnings if the parent
//! Experience remains Private (which causes public store links to return 404).
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-15): Initial two-way Creator Hub + Public Store gamepass verifier and Private-Universe 404 detector.

use crate::account::AccountRecord;
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::{PipelineRequest, RobloxHttpPipeline};
use crate::tools::gamepass_multipart::PriceInfoNested;
use reqwest::Method;
use serde::Deserialize;

/// Outcome of two-way creator + public store game pass verification.
#[derive(Debug, Clone)]
pub(crate) struct GamepassVerificationReport {
    /// True if `gamePassId` was observed in Creator Hub's `universes/{uid}/game-passes` list.
    pub creator_verified: bool,
    /// True if Roblox's public `product-info` endpoint confirmed `IsForSale` and exact price.
    pub public_verified: bool,
    /// Optional advisory suffix when public CDN propagation lags or the Experience is Private.
    pub advisory: Option<String>,
}

#[derive(Debug, Deserialize)]
struct UniversePassesEnvelope {
    #[serde(rename = "gamePasses", alias = "data", default)]
    game_passes: Vec<UniversePassItem>,
}

#[derive(Debug, Deserialize)]
struct UniversePassItem {
    #[serde(rename = "gamePassId", alias = "id")]
    game_pass_id: u64,
    #[serde(rename = "isForSale", default)]
    is_for_sale: bool,
    #[serde(default)]
    price: Option<u64>,
    #[serde(rename = "priceInformation", default)]
    price_information: Option<PriceInfoNested>,
}

#[derive(Debug, Deserialize)]
struct GamepassProductInfoJson {
    #[serde(rename = "IsForSale", alias = "isForSale", default)]
    is_for_sale: bool,
    #[serde(rename = "PriceInRobux", alias = "priceInRobux", alias = "price", default)]
    price_in_robux: Option<u64>,
    #[serde(rename = "priceInformation", default)]
    price_information: Option<PriceInfoNested>,
}

/// Verifies a newly created game pass across both Creator Hub and Public Store endpoints.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn verify_gamepass_two_way<R: RegionLoginGate>(
    pipeline: &RobloxHttpPipeline<R>,
    apis_base_url: &str,
    economy_base_url: &str,
    account: &AccountRecord,
    universe_id: u64,
    game_pass_id: u64,
    expected_price: u64,
    confirmed_on_mutation: bool,
    universe_is_public: bool,
) -> Result<GamepassVerificationReport, String> {
    let creator_state =
        check_creator_pass_list(pipeline, apis_base_url, account, universe_id, game_pass_id, expected_price)
            .await;

    let public_res = check_public_product_info(
        pipeline,
        apis_base_url,
        economy_base_url,
        account,
        game_pass_id,
        expected_price,
    )
    .await;

    match (creator_state, public_res) {
        (_, Ok(())) => Ok(GamepassVerificationReport {
            creator_verified: true,
            public_verified: true,
            advisory: if !universe_is_public {
                Some(format!(
                    "Experience {universe_id} is still PRIVATE — public buyers will see 404 until you publish it in Creator Hub"
                ))
            } else {
                None
            },
        }),
        (CreatorCheck::MatchedOnSale, Err(_)) => Ok(GamepassVerificationReport {
            creator_verified: true,
            public_verified: false,
            advisory: Some(if !universe_is_public {
                format!(
                    "Verified in Creator Hub, but Experience {universe_id} is still PRIVATE — the public roblox.com/game-pass link returns 404 until the Experience is published"
                )
            } else {
                "Verified in Creator Hub; public Roblox store CDN may take 30-90 seconds to propagate".to_owned()
            }),
        }),
        (CreatorCheck::Mismatch(reason), _) => Err(reason),
        (CreatorCheck::Unavailable, Err(_)) if confirmed_on_mutation => {
            Ok(GamepassVerificationReport {
                creator_verified: false,
                public_verified: false,
                advisory: Some(if !universe_is_public {
                    format!(
                        "Experience {universe_id} is PRIVATE — publish it in Creator Hub before sharing the public game pass URL"
                    )
                } else {
                    "Roblox CDN propagation may take 1-2 minutes before the public link goes live".to_owned()
                }),
            })
        }
        (CreatorCheck::Unavailable, Err(reason)) => Err(reason),
    }
}

enum CreatorCheck {
    MatchedOnSale,
    Mismatch(String),
    Unavailable,
}

async fn check_creator_pass_list<R: RegionLoginGate>(
    pipeline: &RobloxHttpPipeline<R>,
    apis_base_url: &str,
    account: &AccountRecord,
    universe_id: u64,
    game_pass_id: u64,
    expected_price: u64,
) -> CreatorCheck {
    let url = format!(
        "{apis_base_url}/game-passes/v1/universes/{universe_id}/game-passes?passView=Full&pageSize=100"
    );
    let mut req = PipelineRequest::new(Method::GET, url);
    req.account_id = Some(account.account_id);
    req.security_token = account.security_token.clone();
    let Ok(resp) = pipeline.execute(&req).await else {
        return CreatorCheck::Unavailable;
    };
    if resp.status != 200 {
        return CreatorCheck::Unavailable;
    }
    let Ok(parsed) = serde_json::from_str::<UniversePassesEnvelope>(&resp.body) else {
        return CreatorCheck::Unavailable;
    };
    let Some(item) = parsed
        .game_passes
        .into_iter()
        .find(|p| p.game_pass_id == game_pass_id)
    else {
        return CreatorCheck::Mismatch(format!(
            "Gamepass {game_pass_id} was not found in Universe {universe_id}'s Creator Hub pass list"
        ));
    };
    let observed = item
        .price
        .or_else(|| item.price_information.as_ref().and_then(|p| p.default_price_in_robux));
    if item.is_for_sale && observed == Some(expected_price) {
        CreatorCheck::MatchedOnSale
    } else {
        CreatorCheck::Mismatch(format!(
            "Creator Hub listed gamepass {game_pass_id} off-sale or wrong price (isForSale={}, price={observed:?}, expected={expected_price})",
            item.is_for_sale
        ))
    }
}

async fn check_public_product_info<R: RegionLoginGate>(
    pipeline: &RobloxHttpPipeline<R>,
    apis_base_url: &str,
    economy_base_url: &str,
    account: &AccountRecord,
    game_pass_id: u64,
    expected_price: u64,
) -> Result<(), String> {
    let urls = [
        format!("{apis_base_url}/game-passes/v1/game-passes/{game_pass_id}/product-info"),
        format!("{economy_base_url}/v1/game-pass/{game_pass_id}/game-pass-product-info"),
    ];
    for url in &urls {
        let mut req = PipelineRequest::new(Method::GET, url.clone());
        req.account_id = Some(account.account_id);
        req.security_token = account.security_token.clone();
        if let Ok(resp) = pipeline.execute(&req).await
            && resp.status == 200
            && let Ok(info) = serde_json::from_str::<GamepassProductInfoJson>(&resp.body)
        {
            let observed = info
                .price_in_robux
                .or_else(|| info.price_information.as_ref().and_then(|p| p.default_price_in_robux));
            if info.is_for_sale && observed == Some(expected_price) {
                return Ok(());
            }
            return Err(format!(
                "Gamepass {game_pass_id} verification mismatch: expected on-sale at {expected_price} Robux, observed isForSale={} price={observed:?}",
                info.is_for_sale
            ));
        }
    }
    Err(format!(
        "Gamepass {game_pass_id} sale verification returned non-200 on product-info"
    ))
}
