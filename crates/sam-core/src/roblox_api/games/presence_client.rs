//! Batched Roblox user presence client driven by configured polling interval.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Initial PresenceBatchClient wired to ConfigRegistry presence polling interval.

use crate::config::ConfigRegistry;
use crate::error::{SamError, SamResult};
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::{PipelineRequest, RobloxHttpPipeline};
use crate::security::SecretString;
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::time::Duration;
use uuid::Uuid;

/// Maximum Roblox user IDs accepted per presence batch API call.
pub const MAX_PRESENCE_BATCH_SIZE: usize = 50;

/// Normalized Roblox user presence state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UserPresenceType {
    /// Offline (0).
    #[default]
    Offline,
    /// Online on website or app (1).
    Online,
    /// Actively playing an experience (2).
    InGame,
    /// Editing in Roblox Studio (3).
    InStudio,
    /// Invisible status (4).
    Invisible,
}

impl UserPresenceType {
    /// Maps Roblox's numeric `userPresenceType` integer to [`UserPresenceType`].
    pub const fn from_code(code: u8) -> Self {
        match code {
            1 => Self::Online,
            2 => Self::InGame,
            3 => Self::InStudio,
            4 => Self::Invisible,
            _ => Self::Offline,
        }
    }
}

/// Presence snapshot returned for a single Roblox user ID.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserPresenceSnapshot {
    /// Roblox numeric user ID.
    pub user_id: u64,
    /// Current presence state.
    pub presence_type: UserPresenceType,
    /// Last reported location string.
    pub last_location: String,
    /// Active Place ID when in-game.
    pub place_id: Option<u64>,
    /// Active root Place ID when in a sub-place.
    pub root_place_id: Option<u64>,
    /// Active server Job ID when joinable.
    pub game_id: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PresenceBatchResponse {
    #[serde(rename = "userPresences", default)]
    user_presences: Vec<PresenceEntryJson>,
}

#[derive(Debug, Deserialize)]
struct PresenceEntryJson {
    #[serde(rename = "userId")]
    user_id: u64,
    #[serde(rename = "userPresenceType", default)]
    user_presence_type: u8,
    #[serde(rename = "lastLocation", default)]
    last_location: String,
    #[serde(rename = "placeId", default)]
    place_id: Option<u64>,
    #[serde(rename = "rootPlaceId", default)]
    root_place_id: Option<u64>,
    #[serde(rename = "gameId", default)]
    game_id: Option<String>,
}

/// Fetches batched user presence snapshots respecting the configured polling cadence.
pub struct PresenceBatchClient {
    presence_base_url: String,
    poll_interval: Duration,
}

impl PresenceBatchClient {
    /// Creates a client reading base URL and polling interval from [`ConfigRegistry`].
    pub fn from_config(config: &ConfigRegistry) -> SamResult<Self> {
        let base_url = config.get_str("roblox.presence_base_url")?.to_owned();
        let interval_secs = u64::try_from(config.get_i64("launch.presence_poll_interval_secs")?)
            .map_err(|_| SamError::config("Invalid launch.presence_poll_interval_secs"))?;
        Ok(Self::new(base_url, interval_secs))
    }

    /// Creates a client with explicit base URL and polling interval in seconds.
    pub fn new(presence_base_url: impl Into<String>, poll_interval_secs: u64) -> Self {
        Self {
            presence_base_url: presence_base_url.into().trim_end_matches('/').to_owned(),
            poll_interval: Duration::from_secs(poll_interval_secs.max(5)),
        }
    }

    /// Returns the active polling interval configured for background presence refreshes.
    pub const fn poll_interval(&self) -> Duration {
        self.poll_interval
    }

    /// Fetches presence snapshots for arbitrary `user_ids`, automatically chunking at 50 IDs/call.
    pub async fn fetch_presences<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        account_id: Option<Uuid>,
        security_token: Option<SecretString>,
        user_ids: &[u64],
    ) -> SamResult<Vec<UserPresenceSnapshot>> {
        if user_ids.is_empty() {
            return Ok(Vec::new());
        }

        let mut results = Vec::with_capacity(user_ids.len());
        for chunk in user_ids.chunks(MAX_PRESENCE_BATCH_SIZE) {
            let mut req = PipelineRequest::new(
                Method::POST,
                format!("{}/v1/presence/users", self.presence_base_url),
            );
            req.account_id = account_id;
            req.security_token = security_token.clone();
            req.json_body = Some(json!({ "userIds": chunk }));

            let resp = pipeline.execute(&req).await?;
            if resp.status != 200 {
                return Err(SamError::roblox_api(format!(
                    "Presence batch API returned HTTP {}",
                    resp.status
                )));
            }

            let parsed: PresenceBatchResponse = serde_json::from_str(&resp.body).map_err(|err| {
                SamError::roblox_api(format!("Failed to parse presence batch JSON: {err}"))
            })?;
            for entry in parsed.user_presences {
                results.push(UserPresenceSnapshot {
                    user_id: entry.user_id,
                    presence_type: UserPresenceType::from_code(entry.user_presence_type),
                    last_location: entry.last_location,
                    place_id: entry.place_id,
                    root_place_id: entry.root_place_id,
                    game_id: entry.game_id,
                });
            }
        }

        Ok(results)
    }
}
