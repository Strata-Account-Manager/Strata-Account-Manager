//! RFC 7578 multipart payload builder, valid 150x150 default PNG icon, and slug helper for game passes.
//!
//! @version 1.0.3
//! Changelog:
//! - 1.0.3 (2026-12-14): Move universe discovery/activation to universe_activator.rs to avoid dead code.
//! - 1.0.2 (2026-12-14): Upgrade default embedded gamepass icon from 1x1 to a valid 150x150 neutral slate PNG accepted by Roblox Open Cloud.
//! - 1.0.1 (2026-12-14): Add resolve_default_universe helper using develop/v1/user/universes.
//! - 1.0.0 (2026-12-14): Extract game pass multipart form builder, embedded icon PNG, and URL slugifier from create_gamepass_tool.

use crate::account::AccountRecord;
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::{PipelineRequest, RobloxHttpPipeline};
use reqwest::Method;
use serde::Deserialize;
use uuid::Uuid;

#[derive(Debug, Deserialize)]
pub(crate) struct PriceInfoNested {
    #[serde(rename = "defaultPriceInRobux", default)]
    pub default_price_in_robux: Option<u64>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct CreatedGamepassJson {
    #[serde(rename = "gamePassId", alias = "id")]
    pub game_pass_id: u64,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(rename = "isForSale", default)]
    pub is_for_sale: Option<bool>,
    #[serde(default)]
    pub price: Option<u64>,
    #[serde(rename = "priceInformation", default)]
    pub price_information: Option<PriceInfoNested>,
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

#[derive(Debug, Deserialize)]
struct OpenCloudErrJson {
    #[serde(rename = "errorMessage", alias = "message", default)]
    error_message: String,
    #[serde(default)]
    hint: String,
    #[serde(default)]
    field: String,
}

/// Formats an Open Cloud HTTP error body preserving `errorMessage`, `field`, and `hint`.
pub(crate) fn format_open_cloud_error(prefix: &str, status: u16, body: &str) -> String {
    if let Ok(err) = serde_json::from_str::<OpenCloudErrJson>(body)
        && !err.error_message.trim().is_empty()
    {
        let mut detail = format!("{prefix} (HTTP {status}): {}", err.error_message.trim());
        if !err.field.trim().is_empty() {
            detail.push_str(&format!(" [field: {}]", err.field.trim()));
        }
        if !err.hint.trim().is_empty() {
            detail.push_str(&format!(" ({})", err.hint.trim()));
        }
        return detail;
    }
    format!("{prefix} with HTTP {status}")
}

/// Verifies live game pass pricing across `apis/game-passes` and legacy `economy` product-info.
pub(crate) async fn verify_gamepass_live_sale<R: RegionLoginGate>(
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
    Err(format!("Gamepass {game_pass_id} sale verification returned non-200 on product-info"))
}

/// Valid 150x150 neutral dark-slate PNG embedded for default game pass icon uploads.
const DEFAULT_GAMEPASS_ICON_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x96, 0x00, 0x00, 0x00, 0x96, 0x08, 0x02, 0x00, 0x00, 0x00, 0xB3, 0x63, 0xE6,
    0xB5, 0x00, 0x00, 0x00, 0xF5, 0x49, 0x44, 0x41, 0x54, 0x78, 0xDA, 0xED, 0xD1, 0x41, 0x09, 0x00,
    0x00, 0x08, 0x04, 0xC1, 0x8B, 0xE1, 0xD3, 0x08, 0xF6, 0x4F, 0x67, 0x0C, 0x11, 0x06, 0x36, 0xC1,
    0x4E, 0xAA, 0x47, 0xAF, 0x8B, 0x05, 0x08, 0x85, 0x50, 0x08, 0x11, 0xBA, 0x80, 0x50, 0x08, 0x85,
    0x10, 0xA1, 0x10, 0x0A, 0xA1, 0x10, 0x22, 0x14, 0x42, 0x21, 0x14, 0x42, 0x84, 0x42, 0x28, 0x84,
    0x42, 0x88, 0x50, 0x08, 0x85, 0x50, 0x08, 0x11, 0x0A, 0xA1, 0x10, 0x0A, 0x21, 0x42, 0x21, 0x14,
    0x42, 0x21, 0x44, 0x28, 0x84, 0x42, 0x28, 0x84, 0x08, 0x85, 0x50, 0x08, 0x85, 0x10, 0xA1, 0x10,
    0x0A, 0xA1, 0x10, 0x22, 0x14, 0x42, 0x21, 0x14, 0x42, 0x84, 0x42, 0x28, 0x84, 0x42, 0x88, 0x50,
    0x08, 0x85, 0x50, 0x08, 0x11, 0x0A, 0xA1, 0x10, 0x0A, 0x21, 0x42, 0x21, 0x14, 0x42, 0x21, 0x44,
    0x28, 0x84, 0x42, 0x28, 0x84, 0x08, 0x85, 0x50, 0x08, 0x85, 0x10, 0xA1, 0x10, 0x0A, 0xA1, 0x10,
    0x22, 0x14, 0x42, 0x21, 0x14, 0x42, 0x84, 0x42, 0x28, 0x84, 0x42, 0x88, 0x50, 0x08, 0x85, 0x50,
    0x08, 0x11, 0x0A, 0xA1, 0x10, 0x0A, 0x21, 0x42, 0x21, 0x14, 0x42, 0x21, 0x44, 0x28, 0x84, 0x42,
    0x28, 0x84, 0x08, 0x85, 0x50, 0x08, 0x85, 0x10, 0xA1, 0x10, 0x0A, 0xA1, 0x10, 0x22, 0x14, 0x42,
    0x21, 0x14, 0x42, 0x84, 0x42, 0x28, 0x84, 0x42, 0x88, 0x50, 0x08, 0x85, 0x50, 0x08, 0x11, 0x0A,
    0xA1, 0x10, 0x0A, 0x21, 0x42, 0x21, 0x14, 0x42, 0x21, 0x44, 0x28, 0x84, 0x42, 0x88, 0xD0, 0x05,
    0x84, 0x42, 0x28, 0x84, 0x08, 0x85, 0x50, 0x08, 0x85, 0x10, 0xA1, 0x10, 0x0A, 0xA1, 0x10, 0x22,
    0x14, 0x42, 0x21, 0x14, 0x42, 0x84, 0x42, 0xA8, 0x9B, 0x16, 0x11, 0x58, 0xB6, 0xAE, 0x54, 0x4C,
    0xD9, 0x53, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

/// Builds an RFC 7578 `multipart/form-data` payload for Roblox Open Cloud Game Pass create/PATCH.
pub(crate) fn build_gamepass_multipart(
    name: &str,
    description: &str,
    price: u64,
    include_icon: bool,
) -> (String, Vec<u8>) {
    let boundary = format!("----SamBoundary{}", Uuid::new_v4().simple());
    let mut out = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"name\"\r\n\r\n{name}\r\n\
         --{boundary}\r\nContent-Disposition: form-data; name=\"description\"\r\n\r\n{description}\r\n\
         --{boundary}\r\nContent-Disposition: form-data; name=\"isForSale\"\r\n\r\ntrue\r\n\
         --{boundary}\r\nContent-Disposition: form-data; name=\"price\"\r\n\r\n{price}\r\n"
    )
    .into_bytes();
    if include_icon {
        out.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"imageFile\"; filename=\"icon.png\"\r\nContent-Type: image/png\r\n\r\n"
            )
            .as_bytes(),
        );
        out.extend_from_slice(DEFAULT_GAMEPASS_ICON_PNG);
        out.extend_from_slice(b"\r\n");
    }
    out.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), out)
}

/// Converts a game pass display name into a clean Roblox URL path slug.
pub(crate) fn slugify_gamepass_name(name: &str) -> String {
    let slug: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_owned();
    if slug.is_empty() {
        "Pass".to_owned()
    } else {
        slug
    }
}
