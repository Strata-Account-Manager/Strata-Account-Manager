//! Network transport, Geo-IP region guard, ephemeral media cache, and update check default descriptors.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-15): Add ephemeral Top 20 charts / avatar cache TTL & quota defaults and GitHub release notice settings.
//! - 1.0.0 (2026-12-15): Extract network and Geo-IP descriptors, add network.respect_system_proxy, region.geo_ip_prefer_ipv4, region.geo_ip_tertiary_url, and tighten default Geo-IP cache TTL to 30 seconds.

use crate::config::{ConfigDescriptor, ConfigValue};

fn str_desc(key: &'static str, description: &'static str, default: &str) -> ConfigDescriptor {
    ConfigDescriptor {
        key,
        description,
        default_value: ConfigValue::String(default.to_owned()),
        min_i64: None,
        max_i64: None,
        immutable: false,
    }
}

fn int_desc(
    key: &'static str,
    description: &'static str,
    default: i64,
    min: i64,
    max: i64,
) -> ConfigDescriptor {
    ConfigDescriptor {
        key,
        description,
        default_value: ConfigValue::Integer(default),
        min_i64: Some(min),
        max_i64: Some(max),
        immutable: false,
    }
}

fn bool_desc(key: &'static str, description: &'static str, default: bool) -> ConfigDescriptor {
    ConfigDescriptor {
        key,
        description,
        default_value: ConfigValue::Boolean(default),
        min_i64: None,
        max_i64: None,
        immutable: false,
    }
}

/// Returns network proxy and Geo-IP region guard configuration descriptors.
pub fn network_and_region_descriptors() -> Vec<ConfigDescriptor> {
    vec![
        bool_desc(
            "network.respect_system_proxy",
            "Routes Direct connections through the OS or environment proxy (such as Clash/v2rayN/VPN system proxies) without modifying OS proxy settings. Per-account proxies remain strictly isolated.",
            true,
        ),
        str_desc(
            "region.geo_ip_primary_url",
            "Primary cookie-free Geo-IP JSON endpoint for VietnamLoginGuard.",
            "https://ipwho.is/",
        ),
        str_desc(
            "region.geo_ip_fallback_url",
            "Fallback cookie-free Geo-IP JSON endpoint when the primary provider fails or requires cross-checking.",
            "https://api.country.is/",
        ),
        str_desc(
            "region.geo_ip_tertiary_url",
            "Tertiary cookie-free Geo-IP JSON endpoint used for multi-provider consensus checks.",
            "https://api.ip.sb/geoip",
        ),
        bool_desc(
            "region.geo_ip_prefer_ipv4",
            "Prefers IPv4 sockets for Direct Geo-IP checks so IPv4-only VPN tunnels are not bypassed by native ISP IPv6 routes.",
            true,
        ),
        int_desc(
            "region.geo_ip_timeout_ms",
            "Hard per-provider timeout in milliseconds for Geo-IP exit checks.",
            2_500,
            500,
            15_000,
        ),
        int_desc(
            "region.geo_ip_cache_ttl_secs",
            "Cache TTL in seconds per network fingerprint for Geo-IP results.",
            30,
            5,
            86_400,
        ),
        bool_desc(
            "region.vietnam_guard_enabled",
            "Enforces the Vietnam IP English warning gate before every login flow.",
            true,
        ),
        int_desc(
            "cache.top_charts_ttl_secs",
            "Silent background refresh interval in seconds for Top 20 playing experiences.",
            3_600,
            300,
            86_400,
        ),
        int_desc(
            "cache.avatar_ttl_secs",
            "Silent refresh interval in seconds for cached 150x150 account avatar headshots.",
            86_400,
            3_600,
            604_800,
        ),
        int_desc(
            "cache.media_max_bytes",
            "Maximum local disk quota in bytes per ephemeral media cache bucket.",
            15_728_640,
            2_097_152,
            104_857_600,
        ),
        bool_desc(
            "updates.check_enabled",
            "Checks GitHub Releases once per session for a one-time update popup (Cancel / Update).",
            true,
        ),
        str_desc(
            "updates.github_releases_api_url",
            "GitHub Releases latest endpoint used for one-time update notifications.",
            "https://api.github.com/repos/Strata-Account-Manager/Strata-Account-Manager/releases/latest",
        ),
    ]
}
