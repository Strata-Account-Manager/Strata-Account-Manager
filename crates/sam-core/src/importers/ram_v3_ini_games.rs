//! Importer for legacy `RecentGames.json`, `FavoriteGames.json`, and INI settings/theme files.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-13): Remove internal task, rule, and bug-tracking tags from doc comments.
//! - 1.0.0 (2026-12-13): Extract games JSON and INI parsers into dedicated module.

use crate::error::{SamError, SamResult};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Game bookmark imported from `RecentGames.json` or `FavoriteGames.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LegacyRamGameEntry {
    /// Roblox Place ID.
    pub place_id: u64,
    /// Optional Universe ID.
    pub universe_id: Option<u64>,
    /// Display name of the experience.
    pub name: String,
    /// Optional saved VIP server link or JobId.
    pub vip_link: Option<String>,
}

/// Parsed INI sections from `RAMSettings.ini` or `RAMTheme.ini` with trimmed keys.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedLegacyIni {
    /// Map of `SectionName -> (TrimmedKey -> Value)`.
    pub sections: BTreeMap<String, BTreeMap<String, String>>,
}

#[derive(Debug, Deserialize)]
struct LegacyRamGameJson {
    #[serde(alias = "PlaceID", alias = "PlaceId", alias = "placeId")]
    place_id: Option<u64>,
    #[serde(alias = "UniverseID", alias = "UniverseId", alias = "universeId")]
    universe_id: Option<u64>,
    #[serde(alias = "Name", alias = "name")]
    name: Option<String>,
    #[serde(alias = "PrivateServer", alias = "VipLink", alias = "JobId")]
    vip_link: Option<String>,
}

/// Parses `RecentGames.json` or `FavoriteGames.json` into typed [`LegacyRamGameEntry`] rows.
pub fn import_ram_games_json(raw_json: &str) -> SamResult<Vec<LegacyRamGameEntry>> {
    let stripped = raw_json.trim_start_matches('\u{feff}');
    let items: Vec<LegacyRamGameJson> = serde_json::from_str(stripped)
        .map_err(|err| SamError::legacy_import(format!("Failed to parse RAM games JSON: {err}")))?;
    Ok(items
        .into_iter()
        .filter_map(|entry| {
            let place_id = entry.place_id?;
            Some(LegacyRamGameEntry {
                place_id,
                universe_id: entry.universe_id,
                name: entry.name.unwrap_or_else(|| format!("Place {place_id}")),
                vip_link: entry.vip_link.filter(|v| !v.trim().is_empty()),
            })
        })
        .collect())
}

/// Parses `RAMSettings.ini` or `RAMTheme.ini`, trimming leading and trailing whitespace on keys.
pub fn parse_ram_ini(raw_ini: &str) -> ParsedLegacyIni {
    let mut sections: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    let mut current_section = "General".to_owned();

    for line in raw_ini.trim_start_matches('\u{feff}').lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with(';') || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') && trimmed.len() > 2 {
            current_section = trimmed[1..trimmed.len() - 1].trim().to_owned();
            sections.entry(current_section.clone()).or_default();
            continue;
        }
        if let Some((raw_key, raw_val)) = trimmed.split_once('=') {
            let key = raw_key.trim().to_owned();
            if !key.is_empty() {
                sections
                    .entry(current_section.clone())
                    .or_default()
                    .insert(key, raw_val.trim().to_owned());
            }
        }
    }

    ParsedLegacyIni { sections }
}
