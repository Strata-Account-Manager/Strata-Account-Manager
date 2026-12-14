//! Roblox Public & VIP server list client and configurable shuffle selector.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-14): Percent-encode pagination cursor query parameter.
//! - 1.0.0 (2026-12-13): Initial ServerListClient and ShuffleServerSelector wired to launch.shuffle_lowest_server.

use crate::config::ConfigRegistry;
use crate::error::{SamError, SamResult};
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::{PipelineRequest, RobloxHttpPipeline};
use crate::security::SecretString;
use rand::Rng;
use rand::rngs::OsRng;
use reqwest::Method;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Server sort direction accepted by `games.roblox.com/v1/games/{placeId}/servers`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerSortOrder {
    /// Lowest player count first (`Asc`).
    Ascending,
    /// Highest player count first (`Desc`).
    Descending,
}

impl ServerSortOrder {
    /// Returns the query string parameter expected by Roblox.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ascending => "Asc",
            Self::Descending => "Desc",
        }
    }
}

/// Public or VIP server list partition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerListingKind {
    /// Public matchmade game servers.
    Public,
    /// Private/VIP game servers accessible to the authenticated account.
    Vip,
}

impl ServerListingKind {
    /// Returns the URL path segment expected by Roblox.
    pub const fn as_path_segment(self) -> &'static str {
        match self {
            Self::Public => "Public",
            Self::Vip => "VIP",
        }
    }
}

/// Single server instance returned by Roblox server list endpoints.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GameServerEntry {
    /// Unique Roblox server `JobId` (`id`).
    #[serde(rename = "id")]
    pub job_id: String,
    /// Maximum concurrent player slots.
    #[serde(rename = "maxPlayers", default)]
    pub max_players: u32,
    /// Current active player count.
    #[serde(default)]
    pub playing: u32,
    /// Reported server simulation FPS.
    #[serde(default)]
    pub fps: Option<f64>,
    /// Reported server ping in milliseconds.
    #[serde(default)]
    pub ping: Option<u32>,
    /// Opaque avatar tokens used by [`crate::roblox_api::games::PlayerFinderScanner`].
    #[serde(rename = "playerTokens", default)]
    pub player_tokens: Vec<String>,
    /// VIP server access code when listing VIP servers.
    #[serde(rename = "accessCode", default)]
    pub access_code: Option<String>,
    /// VIP server numeric identifier when listing VIP servers.
    #[serde(rename = "vipServerId", default)]
    pub vip_server_id: Option<u64>,
    /// Optional VIP server display name.
    #[serde(default)]
    pub name: Option<String>,
}

/// Paginated response envelope from Roblox's server list endpoint.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ServerListPage {
    /// Opaque cursor for the next page, if available.
    #[serde(rename = "nextPageCursor", default)]
    pub next_page_cursor: Option<String>,
    /// Opaque cursor for the previous page, if available.
    #[serde(rename = "previousPageCursor", default)]
    pub previous_page_cursor: Option<String>,
    /// Server rows on this page.
    #[serde(default)]
    pub data: Vec<GameServerEntry>,
}

/// Fetches paginated Public and VIP server listings via [`RobloxHttpPipeline`].
pub struct ServerListClient {
    games_base_url: String,
}

impl ServerListClient {
    /// Creates a client targeting `games_base_url` (default `https://games.roblox.com`).
    pub fn new(games_base_url: impl Into<String>) -> Self {
        Self {
            games_base_url: games_base_url.into().trim_end_matches('/').to_owned(),
        }
    }

    /// Lists a single page of Public or VIP servers for `place_id`.
    #[allow(clippy::too_many_arguments)]
    pub async fn list_page<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        place_id: u64,
        kind: ServerListingKind,
        sort: ServerSortOrder,
        limit: u32,
        cursor: Option<&str>,
        exclude_full_games: bool,
        account_id: Option<Uuid>,
        security_token: Option<SecretString>,
    ) -> SamResult<ServerListPage> {
        let clamped_limit = match limit {
            0..=10 => 10,
            11..=25 => 25,
            26..=50 => 50,
            _ => 100,
        };
        let mut url = format!(
            "{}/v1/games/{place_id}/servers/{}?sortOrder={}&limit={clamped_limit}&excludeFullGames={exclude_full_games}",
            self.games_base_url,
            kind.as_path_segment(),
            sort.as_str()
        );
        if let Some(c) = cursor.filter(|s| !s.trim().is_empty()) {
            url.push_str("&cursor=");
            url.push_str(
                &url::form_urlencoded::byte_serialize(c.trim().as_bytes()).collect::<String>(),
            );
        }

        let mut req = PipelineRequest::new(Method::GET, url);
        req.account_id = account_id;
        req.security_token = security_token;

        let resp = pipeline.execute(&req).await?;
        if resp.status != 200 {
            return Err(SamError::roblox_api(format!(
                "Server list API returned HTTP {}",
                resp.status
            )));
        }
        serde_json::from_str(&resp.body)
            .map_err(|err| SamError::roblox_api(format!("Failed to parse server list JSON: {err}")))
    }
}

/// Selects a joinable server from a list honoring `launch.shuffle_lowest_server`.
pub struct ShuffleServerSelector {
    choose_lowest_server: bool,
}

impl ShuffleServerSelector {
    /// Creates a selector wired directly to `launch.shuffle_lowest_server` in [`ConfigRegistry`].
    pub fn from_config(config: &ConfigRegistry) -> SamResult<Self> {
        Ok(Self::new(config.get_bool("launch.shuffle_lowest_server")?))
    }

    /// Creates a selector with an explicit `choose_lowest_server` flag.
    pub const fn new(choose_lowest_server: bool) -> Self {
        Self {
            choose_lowest_server,
        }
    }

    /// Selects a non-empty, non-full server (`playing > 0 && playing < max_players`).
    ///
    /// When `choose_lowest_server` is true, picks the smallest populated open server.
    pub fn select<'a>(&self, servers: &'a [GameServerEntry]) -> Option<&'a GameServerEntry> {
        let open: Vec<&'a GameServerEntry> = servers
            .iter()
            .filter(|s| s.playing > 0 && s.playing < s.max_players)
            .collect();
        if open.is_empty() {
            return None;
        }

        if self.choose_lowest_server {
            open.into_iter().min_by_key(|s| s.playing)
        } else {
            let idx = OsRng.gen_range(0..open.len());
            Some(open[idx])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ConfigValue;

    fn sample_server(id: &str, playing: u32, max_players: u32) -> GameServerEntry {
        GameServerEntry {
            job_id: id.to_owned(),
            max_players,
            playing,
            fps: Some(60.0),
            ping: Some(50),
            player_tokens: Vec::new(),
            access_code: None,
            vip_server_id: None,
            name: None,
        }
    }

    #[test]
    fn shuffle_lowest_server_config_flag_selects_smallest_non_empty_open_server()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut cfg = ConfigRegistry::with_defaults();
        cfg.set("launch.shuffle_lowest_server", ConfigValue::Boolean(true))?;
        let selector = ShuffleServerSelector::from_config(&cfg)?;

        let servers = vec![
            sample_server("empty-0", 0, 12),
            sample_server("full-12", 12, 12),
            sample_server("mid-7", 7, 12),
            sample_server("low-2", 2, 12),
            sample_server("high-11", 11, 12),
        ];

        let chosen = selector.select(&servers).ok_or("expected server")?;
        assert_eq!(chosen.job_id, "low-2");
        Ok(())
    }
}
