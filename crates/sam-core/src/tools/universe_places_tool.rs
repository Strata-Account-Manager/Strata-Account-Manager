//! `UniversePlacesTool`: lists all sub-places belonging to a Roblox Universe.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-14): Percent-encode pagination cursor query parameter.
//! - 1.0.0 (2026-12-13): Initial UniversePlacesTool paginating develop/v1/universes/{id}/places.

use crate::error::{SamError, SamResult};
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::{PipelineRequest, RobloxHttpPipeline};
use crate::security::SecretString;
use crate::tools::{CredentialRequirement, ToolCategory, ToolMetadata};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Static metadata for `UniversePlacesTool`.
pub const UNIVERSE_PLACES_META: ToolMetadata = ToolMetadata {
    id: "universe_places",
    name: "Universe Sub-Places Viewer",
    description: "Lists all sub-places belonging to a Roblox experience Universe.",
    category: ToolCategory::CreatorAndEconomy,
    supports_batch: false,
    credential_requirement: CredentialRequirement::AnyAccount,
};

/// Single sub-place inside a Roblox Universe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UniverseSubPlace {
    /// Sub-place numeric ID.
    pub id: u64,
    /// Parent Universe ID.
    #[serde(rename = "universeId", default)]
    pub universe_id: u64,
    /// Sub-place display name.
    #[serde(default)]
    pub name: String,
    /// Sub-place description.
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Deserialize)]
struct UniversePlacesPage {
    #[serde(rename = "nextPageCursor", default)]
    next_page_cursor: Option<String>,
    #[serde(default)]
    data: Vec<UniverseSubPlace>,
}

/// Fetches all sub-places within a Universe via `develop/v1/universes/{id}/places`.
pub struct UniversePlacesTool {
    develop_base_url: String,
}

impl UniversePlacesTool {
    /// Creates a new `UniversePlacesTool` targeting `develop_base_url`.
    pub fn new(develop_base_url: impl Into<String>) -> Self {
        Self {
            develop_base_url: develop_base_url.into().trim_end_matches('/').to_owned(),
        }
    }

    /// Lists all sub-places for `universe_id` (paginated up to `max_pages`).
    pub async fn list_places<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        universe_id: u64,
        max_pages: usize,
        account_id: Option<Uuid>,
        security_token: Option<SecretString>,
    ) -> SamResult<Vec<UniverseSubPlace>> {
        let mut cursor: Option<String> = None;
        let mut places = Vec::new();

        for _ in 0..max_pages.max(1) {
            let mut url = format!(
                "{}/v1/universes/{universe_id}/places?limit=100",
                self.develop_base_url
            );
            if let Some(c) = &cursor {
                url.push_str("&cursor=");
                url.push_str(&url::form_urlencoded::byte_serialize(c.as_bytes()).collect::<String>());
            }

            let mut req = PipelineRequest::new(Method::GET, url);
            req.account_id = account_id;
            req.security_token = security_token.clone();

            let resp = pipeline.execute(&req).await?;
            if resp.status != 200 {
                return Err(SamError::roblox_api(format!(
                    "Universe places endpoint returned HTTP {}",
                    resp.status
                )));
            }

            let page: UniversePlacesPage = serde_json::from_str(&resp.body).map_err(|err| {
                SamError::roblox_api(format!("Failed parsing universe places JSON: {err}"))
            })?;
            places.extend(page.data);

            match page.next_page_cursor.filter(|c| !c.trim().is_empty()) {
                Some(next) => cursor = Some(next),
                None => break,
            }
        }

        Ok(places)
    }
}
