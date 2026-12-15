//! Endpoint configuration snapshot and JSON/URL parameter extraction helpers for the 26-tool executor.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-16): Update module header tool count to 26 built-in tools.
//! - 1.0.0 (2026-12-14): Split ToolEndpoints, parse_id_param, and parameter helpers from tool_executor.rs.

use sam_core::config::ConfigRegistry;
use sam_core::region::ContinueAnywayOnceToken;
use serde_json::Value;
use uuid::Uuid;

/// Snapshot of configured Roblox service base URLs for tool execution.
#[derive(Debug, Clone)]
pub struct ToolEndpoints {
    /// `https://auth.roblox.com`
    pub auth: String,
    /// `https://users.roblox.com`
    pub users: String,
    /// `https://accountsettings.roblox.com`
    pub settings: String,
    /// `https://twostepverification.roblox.com`
    pub twostep: String,
    /// `https://friends.roblox.com`
    pub friends: String,
    /// `https://avatar.roblox.com`
    pub avatar: String,
    /// `https://catalog.roblox.com`
    pub catalog: String,
    /// `https://games.roblox.com`
    pub games: String,
    /// `https://develop.roblox.com`
    pub develop: String,
    /// `https://apis.roblox.com`
    pub apis: String,
    /// `https://economy.roblox.com`
    pub economy: String,
    /// `https://inventory.roblox.com`
    pub inventory: String,
    /// `https://thumbnails.roblox.com`
    pub thumbnails: String,
}

impl ToolEndpoints {
    /// Captures all Roblox base URLs from `ConfigRegistry` with safe production fallbacks.
    pub fn from_config(cfg: &ConfigRegistry) -> Self {
        let u = |k: &str, fb: &str| cfg.get_str(k).unwrap_or(fb).to_owned();
        Self {
            auth: u("roblox.auth_base_url", "https://auth.roblox.com"),
            users: u("roblox.users_base_url", "https://users.roblox.com"),
            settings: u("roblox.accountsettings_base_url", "https://accountsettings.roblox.com"),
            twostep: u("roblox.twostep_base_url", "https://twostepverification.roblox.com"),
            friends: u("roblox.friends_base_url", "https://friends.roblox.com"),
            avatar: u("roblox.avatar_base_url", "https://avatar.roblox.com"),
            catalog: u("roblox.catalog_base_url", "https://catalog.roblox.com"),
            games: u("roblox.games_base_url", "https://games.roblox.com"),
            develop: u("roblox.develop_base_url", "https://develop.roblox.com"),
            apis: u("roblox.apis_base_url", "https://apis.roblox.com"),
            economy: u("roblox.economy_base_url", "https://economy.roblox.com"),
            inventory: u("roblox.inventory_base_url", "https://inventory.roblox.com"),
            thumbnails: u("roblox.thumbnails_base_url", "https://thumbnails.roblox.com"),
        }
    }
}

/// Extracts a numeric Roblox ID from either a JSON number, numeric string, or Roblox URL.
pub fn parse_id_param(params: &Value, keys: &[&str]) -> u64 {
    for &k in keys {
        if let Some(v) = params.get(k) {
            if let Some(n) = v.as_u64() && n > 0 {
                return n;
            }
            if let Some(s) = v.as_str() {
                if let Ok(n) = s.trim().parse::<u64>() && n > 0 {
                    return n;
                }
                for seg in s.split(['/', '?', '&', '=', '#']) {
                    if seg.len() >= 4 && seg.chars().all(|c| c.is_ascii_digit())
                        && let Ok(n) = seg.parse::<u64>()
                    {
                        return n;
                    }
                }
            }
        }
    }
    0
}

/// Extracts a trimmed string parameter from `params`.
pub fn str_param(params: &Value, k: &str) -> String {
    params.get(k).and_then(Value::as_str).unwrap_or("").trim().to_owned()
}

/// Extracts an optional `u64` parameter from a JSON number or numeric string.
pub fn opt_u64_param(params: &Value, k: &str) -> Option<u64> {
    params.get(k).and_then(|v| {
        v.as_u64()
            .or_else(|| v.as_str().and_then(|s| s.trim().parse::<u64>().ok()))
    })
}

/// Extracts an optional `override_token_id` UUID from tool `params`.
pub fn extract_override_token(params: &Value) -> Option<ContinueAnywayOnceToken> {
    params
        .get("override_token_id")
        .and_then(Value::as_str)
        .and_then(|s| Uuid::parse_str(s).ok())
        .map(|token_id| ContinueAnywayOnceToken { token_id })
}
