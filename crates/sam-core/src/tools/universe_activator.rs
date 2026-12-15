//! Universe discovery, Creator Hub listing, and Private-to-Public activation helpers.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-15): Expose CreatorExperienceInfo and list_creator_experiences for Experience Picker UI, detect already-Public universes before activating, and attach Creator Hub Origin/Referer headers.
//! - 1.0.1 (2026-12-14): Remove unused name/is_public metadata fields from ResolvedUniverse and DevelopUniverseItem for zero dead_code warnings.
//! - 1.0.0 (2026-12-14): Initial UniverseActivator and Place-to-Universe resolver for CreateGamepassTool.

use crate::account::AccountRecord;
use crate::error::{SamError, SamResult};
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::{PipelineRequest, RobloxHttpPipeline};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// Creator experience metadata surfaced to the Experience Picker in Publish Experience & Create Gamepass.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreatorExperienceInfo {
    /// Numeric Roblox Universe ID.
    pub universe_id: u64,
    /// Optional root Place ID inside the experience.
    pub root_place_id: Option<u64>,
    /// Experience display title.
    pub name: String,
    /// Raw privacy string returned by Roblox (`"Public"`, `"Private"`, or `"FriendsOnly"`).
    pub privacy_type: String,
    /// True when the experience is actively Public and visible to all buyers/players.
    pub is_public: bool,
}

/// Outcome of resolving and optionally activating a target creator Universe.
#[derive(Debug, Clone)]
pub(crate) struct ResolvedUniverse {
    pub universe_id: u64,
    pub name: Option<String>,
    pub is_public: bool,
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
    #[serde(default)]
    name: String,
    #[serde(rename = "rootPlaceId", default)]
    root_place_id: Option<u64>,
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

/// Lists all experiences owned by `account` from `develop.roblox.com/v1/user/universes`.
pub async fn list_creator_experiences<R: RegionLoginGate>(
    pipeline: &RobloxHttpPipeline<R>,
    develop_base_url: &str,
    account: &AccountRecord,
) -> SamResult<Vec<CreatorExperienceInfo>> {
    let base = develop_base_url.trim_end_matches('/');
    let mut req = PipelineRequest::new(
        Method::GET,
        format!("{base}/v1/user/universes?limit=50&sortOrder=Asc"),
    );
    req.account_id = Some(account.account_id);
    req.user_id = account.user_id;
    req.security_token = account.security_token.clone();
    let resp = pipeline.execute(&req).await?;
    if resp.status != 200 {
        return Err(SamError::roblox_api(format!(
            "Failed listing creator experiences (HTTP {})",
            resp.status
        )));
    }
    let env = serde_json::from_str::<DevelopUniversesEnvelope>(&resp.body)
        .map_err(|err| SamError::roblox_api(format!("Invalid user universes JSON: {err}")))?;
    Ok(env
        .data
        .into_iter()
        .map(|u| {
            let is_public = u.is_active || u.privacy_type.eq_ignore_ascii_case("Public");
            let privacy_type = if !u.privacy_type.trim().is_empty() {
                u.privacy_type
            } else if is_public {
                "Public".to_owned()
            } else {
                "Private".to_owned()
            };
            CreatorExperienceInfo {
                universe_id: u.id,
                root_place_id: u.root_place_id.filter(|&id| id > 0),
                name: if u.name.trim().is_empty() {
                    format!("Experience {}", u.id)
                } else {
                    u.name
                },
                privacy_type,
                is_public,
            }
        })
        .collect())
}

/// Fetches a single Universe's current `(name, is_public)` state from `develop/v1/universes/{id}`.
pub(crate) async fn inspect_universe_state<R: RegionLoginGate>(
    pipeline: &RobloxHttpPipeline<R>,
    develop_base_url: &str,
    account: &AccountRecord,
    universe_id: u64,
) -> Option<(String, bool)> {
    let mut req = PipelineRequest::new(
        Method::GET,
        format!("{develop_base_url}/v1/universes/{universe_id}"),
    );
    req.account_id = Some(account.account_id);
    req.security_token = account.security_token.clone();
    let resp = pipeline.execute(&req).await.ok()?;
    if resp.status != 200 {
        return None;
    }
    let item = serde_json::from_str::<DevelopUniverseItem>(&resp.body).ok()?;
    let is_public = item.is_active || item.privacy_type.eq_ignore_ascii_case("Public");
    let name = if item.name.trim().is_empty() {
        format!("Experience {universe_id}")
    } else {
        item.name
    };
    Some((name, is_public))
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

    let mut act_req = creator_req(Method::POST, format!("{develop_base_url}/v1/universes/{universe_id}/activate"), account, format!("https://create.roblox.com/dashboard/creations/experiences/{universe_id}/overview"), json!({}));
    if let Ok(resp) = pipeline.execute(&act_req).await && (200..300).contains(&resp.status) {
        return (true, None);
    }

    let cfg_req = creator_req(Method::PATCH, format!("{develop_base_url}/v1/universes/{universe_id}/configuration"), account, format!("https://create.roblox.com/dashboard/creations/experiences/{universe_id}/configure"), json!({ "privacyType": "Public", "isPublic": true }));
    if let Ok(resp) = pipeline.execute(&cfg_req).await && (200..300).contains(&resp.status) {
        return (true, None);
    }
    let _ = &mut act_req;

    (
        false,
        Some(format!(
            "Universe {universe_id} is still Private; publish it at https://create.roblox.com/dashboard/creations/experiences/{universe_id}/overview so public pass links do not 404"
        )),
    )
}

fn creator_req(
    method: Method,
    url: String,
    account: &AccountRecord,
    referer: String,
    body: serde_json::Value,
) -> PipelineRequest {
    let mut req = PipelineRequest::new(method, url);
    req.account_id = Some(account.account_id);
    req.user_id = account.user_id;
    req.security_token = account.security_token.clone();
    req.totp_secret = account.totp_secret.clone();
    req.extra_headers.push(("Origin".to_owned(), "https://create.roblox.com".to_owned()));
    req.extra_headers.push(("Referer".to_owned(), referer));
    req.json_body = Some(body);
    req
}

/// Resolves the best creator Universe for `account` (preferring Public, or auto-activating Private).
pub(crate) async fn resolve_or_activate_default_universe<R: RegionLoginGate>(
    pipeline: &RobloxHttpPipeline<R>,
    develop_base_url: &str,
    account: &AccountRecord,
    auto_publish: bool,
) -> Option<ResolvedUniverse> {
    let experiences = list_creator_experiences(pipeline, develop_base_url, account)
        .await
        .ok()?;
    if let Some(pub_u) = experiences.iter().find(|u| u.is_public) {
        return Some(ResolvedUniverse {
            universe_id: pub_u.universe_id,
            name: Some(pub_u.name.clone()),
            is_public: true,
            advisory_note: None,
        });
    }

    let first = experiences.first()?;
    let (is_public, note) = if auto_publish {
        try_activate_universe_public(pipeline, develop_base_url, account, first.universe_id).await
    } else {
        (
            false,
            Some(format!(
                "Experience '{}' ({}) is currently Private; public pass links return 404 until published",
                first.name, first.universe_id
            )),
        )
    };
    Some(ResolvedUniverse {
        universe_id: first.universe_id,
        name: Some(first.name.clone()),
        is_public,
        advisory_note: note,
    })
}
