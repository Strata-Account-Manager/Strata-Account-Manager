//! RFC 7578 multipart payload builder, neutral default PNG icon, and slug helper for game passes.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-14): Add resolve_default_universe helper using develop/v1/user/universes.
//! - 1.0.0 (2026-12-14): Extract game pass multipart form builder, embedded 1x1 icon PNG, and URL slugifier from create_gamepass_tool.

use crate::account::AccountRecord;
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::{PipelineRequest, RobloxHttpPipeline};
use reqwest::Method;
use serde::Deserialize;
use uuid::Uuid;

#[derive(Debug, Deserialize)]
struct DevelopUniversesEnvelope {
    #[serde(default)]
    data: Vec<DevelopUniverseItem>,
}

#[derive(Debug, Deserialize)]
struct DevelopUniverseItem {
    id: u64,
    #[serde(rename = "privacyType", default)]
    privacy_type: String,
    #[serde(rename = "isActive", default)]
    is_active: bool,
}

/// Auto-resolves a Public (or fallback Private) Universe ID for `account` via `develop/v1/user/universes`.
pub(crate) async fn resolve_default_universe<R: RegionLoginGate>(
    pipeline: &RobloxHttpPipeline<R>,
    develop_base_url: &str,
    account: &AccountRecord,
) -> Option<(u64, bool)> {
    let mut req = PipelineRequest::new(
        Method::GET,
        format!("{develop_base_url}/v1/user/universes?limit=50&sortOrder=Asc"),
    );
    req.account_id = Some(account.account_id);
    req.security_token = account.security_token.clone();
    let resp = pipeline.execute(&req).await.ok()?;
    if resp.status != 200 {
        return None;
    }
    let env = serde_json::from_str::<DevelopUniversesEnvelope>(&resp.body).ok()?;
    if let Some(pub_u) = env
        .data
        .iter()
        .find(|u| u.is_active || u.privacy_type.eq_ignore_ascii_case("Public"))
    {
        return Some((pub_u.id, false));
    }
    env.data.first().map(|u| (u.id, true))
}

/// Minimal valid 1x1 neutral slate PNG embedded for default game pass icon uploads.
const DEFAULT_GAMEPASS_ICON_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
    0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08, 0xD7, 0x63, 0x60, 0x68, 0x68, 0x00,
    0x00, 0x00, 0x12, 0x00, 0x05, 0xA2, 0xEA, 0x56, 0x24, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E,
    0x44, 0xAE, 0x42, 0x60, 0x82,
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
