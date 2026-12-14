//! Universe resolution and Private-to-Public activation helpers for creator Game Passes.
//!
//! Supports Place ID to Universe ID conversion, activation-eligibility inspection
//! (detecting incomplete Content Maturity questionnaires), and automatic `activate` /
//! `configuration` PATCH transitions from Private to Public.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-14): Remove unused name/is_public metadata fields from ResolvedUniverse and DevelopUniverseItem for zero dead_code warnings.
//! - 1.0.0 (2026-12-14): Initial UniverseActivator and Place-to-Universe resolver for CreateGamepassTool.

use crate::account::AccountRecord;
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::{PipelineRequest, RobloxHttpPipeline};
use reqwest::Method;
use serde::Deserialize;
use serde_json::json;

/// Outcome of resolving and optionally activating a target creator Universe.
#[derive(Debug, Clone)]
pub(crate) struct ResolvedUniverse {
    pub universe_id: u64,
    pub advisory_note: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PlaceToUniverseResponse {
    #[serde(rename = "universeId", default)]
    universe_id: Option<u64>,
}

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

#[derive(Debug, Deserialize)]
struct ActivationEligibilityJson {
    #[serde(rename = "isEligible", default)]
    is_eligible: bool,
    #[serde(rename = "maturityRated", default = "default_true")]
    maturity_rated: bool,
}

fn default_true() -> bool {
    true
}

/// Converts a Roblox Place ID into its parent Universe ID if `apis.roblox.com` recognizes it.
pub(crate) async fn resolve_place_to_universe<R: RegionLoginGate>(
    pipeline: &RobloxHttpPipeline<R>,
    apis_base_url: &str,
    account: &AccountRecord,
    place_id: u64,
) -> Option<u64> {
    if place_id == 0 {
        return None;
    }
    let mut req = PipelineRequest::new(
        Method::GET,
        format!("{apis_base_url}/universes/v1/places/{place_id}/universe"),
    );
    req.account_id = Some(account.account_id);
    req.security_token = account.security_token.clone();
    let resp = pipeline.execute(&req).await.ok()?;
    if resp.status != 200 {
        return None;
    }
    serde_json::from_str::<PlaceToUniverseResponse>(&resp.body)
        .ok()
        .and_then(|p| p.universe_id)
        .filter(|&id| id > 0)
}

/// Attempts to transition a Private universe to Public via `activate` and `configuration` PATCH.
pub(crate) async fn try_activate_universe_public<R: RegionLoginGate>(
    pipeline: &RobloxHttpPipeline<R>,
    develop_base_url: &str,
    account: &AccountRecord,
    universe_id: u64,
) -> (bool, Option<String>) {
    // 1. Check eligibility first to detect incomplete Experience Questionnaire / Content Maturity.
    let mut elig_req = PipelineRequest::new(
        Method::GET,
        format!("{develop_base_url}/v1/universes/{universe_id}/activation-eligibility"),
    );
    elig_req.account_id = Some(account.account_id);
    elig_req.security_token = account.security_token.clone();
    if let Ok(resp) = pipeline.execute(&elig_req).await
        && resp.status == 200
        && let Ok(elig) = serde_json::from_str::<ActivationEligibilityJson>(&resp.body)
    {
        if !elig.maturity_rated {
            return (
                false,
                Some(format!(
                    "Universe {universe_id} requires completing the Content Maturity questionnaire before going Public: https://create.roblox.com/dashboard/creations/experiences/{universe_id}/overview"
                )),
            );
        }
        if !elig.is_eligible {
            return (
                false,
                Some(format!(
                    "Universe {universe_id} is not yet eligible for automatic Public activation; configure it at https://create.roblox.com/dashboard/creations/experiences/{universe_id}/overview"
                )),
            );
        }
    }

    // 2. Try POST /v1/universes/{id}/activate.
    let mut act_req = PipelineRequest::new(
        Method::POST,
        format!("{develop_base_url}/v1/universes/{universe_id}/activate"),
    );
    act_req.account_id = Some(account.account_id);
    act_req.user_id = account.user_id;
    act_req.security_token = account.security_token.clone();
    act_req.totp_secret = account.totp_secret.clone();
    act_req.json_body = Some(json!({}));
    if let Ok(resp) = pipeline.execute(&act_req).await
        && (200..300).contains(&resp.status)
    {
        return (true, None);
    }

    // 3. Fallback: PATCH /v1/universes/{id}/configuration with privacyType=Public.
    let mut cfg_req = PipelineRequest::new(
        Method::PATCH,
        format!("{develop_base_url}/v1/universes/{universe_id}/configuration"),
    );
    cfg_req.account_id = Some(account.account_id);
    cfg_req.user_id = account.user_id;
    cfg_req.security_token = account.security_token.clone();
    cfg_req.totp_secret = account.totp_secret.clone();
    cfg_req.json_body = Some(json!({ "privacyType": "Public", "isPublic": true }));
    if let Ok(resp) = pipeline.execute(&cfg_req).await
        && (200..300).contains(&resp.status)
    {
        return (true, None);
    }

    (
        false,
        Some(format!(
            "Universe {universe_id} is still Private; publish it at https://create.roblox.com/dashboard/creations/experiences/{universe_id}/overview so public pass links do not 404"
        )),
    )
}

/// Resolves the best creator Universe for `account` (preferring Public, or auto-activating Private).
pub(crate) async fn resolve_or_activate_default_universe<R: RegionLoginGate>(
    pipeline: &RobloxHttpPipeline<R>,
    develop_base_url: &str,
    account: &AccountRecord,
) -> Option<ResolvedUniverse> {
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
        return Some(ResolvedUniverse {
            universe_id: pub_u.id,
            advisory_note: None,
        });
    }

    let first = env.data.first()?;
    let (_, note) =
        try_activate_universe_public(pipeline, develop_base_url, account, first.id).await;
    Some(ResolvedUniverse {
        universe_id: first.id,
        advisory_note: note,
    })
}
