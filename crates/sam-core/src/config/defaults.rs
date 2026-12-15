//! Canonical `SAM` configuration descriptor table.
//!
//! @version 1.0.9
//! Changelog:
//! - 1.0.9 (2026-12-16): Register browser.external_chromium_path and browser.auto_import_profile_extensions config defaults.
//! - 1.0.8 (2026-12-15): Delegate network and Geo-IP defaults to network_and_region_defaults.rs (TTL 30s, system proxy support, IPv4 preference, tertiary consensus provider).
//! - 1.0.7 (2026-12-15): Default maintenance.cookie_refresh_enabled to false on mobile platforms (Android/iOS) to prevent 4G/cellular cross-IP session invalidation on PC-minted cookies.
//! - 1.0.6 (2026-12-15): Register debug.mode_enabled boolean key (default false) so Debug Lab state persists cleanly across reloads and restarts on all 5 OSes.
//! - 1.0.5 (2026-12-14): Register background continuous cookie refresh defaults (6h interval, 20-day threshold, enabled by default).
//! - 1.0.4 (2026-12-14): Register launch.multi_instance_enabled and launch.cookies_773_lock_enabled for persistent desktop state in SAMData/config.toml.
//! - 1.0.3 (2026-12-14): Register roblox.inventory_base_url and launcher log-watcher persistence flags.
//! - 1.0.2 (2026-12-13): Register remaining Roblox service base URLs for account tools.
//! - 1.0.1 (2026-12-13): Normalize documentation comments for public release.
//! - 1.0.0 (2026-12-13): Extract default_descriptors static table from descriptor.rs.

use crate::config::network_and_region_defaults::network_and_region_descriptors;
use crate::config::{ConfigDescriptor, ConfigValue};
use crate::{APP_ABBREVIATION, APP_NAME};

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

/// Returns the complete canonical descriptor list for `SAM`.
pub fn default_descriptors() -> Vec<ConfigDescriptor> {
    let mut list = vec![
        ConfigDescriptor {
            key: "brand.app_name",
            description: "Immutable official product display name.",
            default_value: ConfigValue::String(APP_NAME.to_owned()),
            min_i64: None,
            max_i64: None,
            immutable: true,
        },
        ConfigDescriptor {
            key: "brand.abbreviation",
            description: "Immutable official product abbreviation.",
            default_value: ConfigValue::String(APP_ABBREVIATION.to_owned()),
            min_i64: None,
            max_i64: None,
            immutable: true,
        },
    ];
    list.extend(network_and_region_descriptors());
    list.extend([
        bool_desc(
            "vault.compress_zstd",
            "Enables zstd compression inside encrypted vault.samv payloads.",
            true,
        ),
        int_desc(
            "vault.backup_interval_hours",
            "Minimum interval in hours between rotating vault.samv.bak snapshots.",
            6,
            1,
            168,
        ),
        int_desc(
            "account.cookie_aging_warn_days",
            "Number of idle days before an account cookie displays a yellow aging indicator.",
            20,
            1,
            180,
        ),
        int_desc(
            "account.cookie_aging_critical_days",
            "Number of idle days before an account cookie reaches the red critical aging stage.",
            60,
            2,
            365,
        ),
        bool_desc(
            "account.auto_refresh_expired_cookies",
            "Automatically attempts re-login with stored credentials when a cookie returns HTTP 401.",
            true,
        ),
        bool_desc(
            "maintenance.cookie_refresh_enabled",
            "Keeps valid cookies warm and proactively rotates >20-day sessions in the background (enabled by default on Desktop; disabled by default on Mobile to avoid cross-IP cellular invalidation).",
            !cfg!(any(target_os = "android", target_os = "ios")),
        ),
        int_desc(
            "maintenance.cookie_refresh_interval_hours",
            "Interval in hours between automatic background cookie refresh cycles.",
            6,
            1,
            168,
        ),
        int_desc(
            "maintenance.cookie_refresh_age_days",
            "Cookie age in days after which background maintenance proactively refreshes the session.",
            20,
            1,
            180,
        ),
        bool_desc(
            "account.save_passwords",
            "Persists account passwords inside the encrypted vault when provided.",
            true,
        ),
        str_desc(
            "roblox.auth_base_url",
            "Base URL for Roblox authentication API endpoints.",
            "https://auth.roblox.com",
        ),
        str_desc(
            "roblox.users_base_url",
            "Base URL for Roblox users API endpoints.",
            "https://users.roblox.com",
        ),
        str_desc(
            "roblox.games_base_url",
            "Base URL for Roblox games and server list API endpoints.",
            "https://games.roblox.com",
        ),
        str_desc(
            "roblox.economy_base_url",
            "Base URL for Roblox economy and purchase API endpoints.",
            "https://economy.roblox.com",
        ),
        str_desc(
            "roblox.presence_base_url",
            "Base URL for Roblox user presence batch API endpoints.",
            "https://presence.roblox.com",
        ),
        str_desc(
            "roblox.accountsettings_base_url",
            "Base URL for Roblox account settings API endpoints.",
            "https://accountsettings.roblox.com",
        ),
        str_desc(
            "roblox.apis_base_url",
            "Base URL for Roblox unified APIs gateway (challenges, Quick Login, game passes).",
            "https://apis.roblox.com",
        ),
        str_desc(
            "roblox.twostep_base_url",
            "Base URL for Roblox two-step verification API endpoints.",
            "https://twostepverification.roblox.com",
        ),
        str_desc(
            "roblox.friends_base_url",
            "Base URL for Roblox friends and social API endpoints.",
            "https://friends.roblox.com",
        ),
        str_desc(
            "roblox.avatar_base_url",
            "Base URL for Roblox avatar and outfit API endpoints.",
            "https://avatar.roblox.com",
        ),
        str_desc(
            "roblox.develop_base_url",
            "Base URL for Roblox creator universe and place API endpoints.",
            "https://develop.roblox.com",
        ),
        str_desc(
            "roblox.catalog_base_url",
            "Base URL for Roblox catalog and bundle API endpoints.",
            "https://catalog.roblox.com",
        ),
        str_desc(
            "roblox.thumbnails_base_url",
            "Base URL for Roblox thumbnails batch API endpoints.",
            "https://thumbnails.roblox.com",
        ),
        str_desc(
            "roblox.gamejoin_base_url",
            "Base URL for Roblox game join instance discovery API endpoints.",
            "https://gamejoin.roblox.com",
        ),
        str_desc(
            "roblox.inventory_base_url",
            "Base URL for Roblox user inventory and ownership check API endpoints.",
            "https://inventory.roblox.com",
        ),
        bool_desc(
            "launch.close_beta_home_menu",
            "Automatically closes the Roblox Beta Home Menu when FLog Watcher detects return to app.",
            true,
        ),
        bool_desc(
            "launch.exit_if_no_connection",
            "Automatically closes hanging or disconnected Roblox clients detected by FLog Watcher.",
            true,
        ),
        bool_desc(
            "launch.multi_instance_enabled",
            "Persists whether native multi-instance mode should be automatically restored on startup.",
            false,
        ),
        bool_desc(
            "launch.cookies_773_lock_enabled",
            "Persists whether RobloxCookies.dat exclusive lock (Error 773 Fix) is restored on startup.",
            false,
        ),
        int_desc(
            "launch.batch_join_delay_ms",
            "Delay in milliseconds between sequential multi-account game launches.",
            8_000,
            0,
            60_000,
        ),
        int_desc(
            "launch.presence_poll_interval_secs",
            "Polling interval in seconds for batch user presence updates.",
            30,
            5,
            600,
        ),
        bool_desc(
            "launch.shuffle_lowest_server",
            "Selects the lowest-population non-empty server when shuffling JobIds.",
            false,
        ),
        int_desc(
            "tools.batch_max_concurrency",
            "Maximum simultaneous workers for BatchToolRunner execution.",
            5,
            1,
            32,
        ),
        int_desc(
            "diagnostics.max_log_bytes",
            "Maximum size in bytes per audit log file before rotation.",
            5_242_880,
            65_536,
            104_857_600,
        ),
        bool_desc(
            "debug.mode_enabled",
            "Persists opt-in SAM Debug Lab Mode activation across reloads and restarts.",
            false,
        ),
        str_desc(
            "browser.external_chromium_path",
            "Optional custom Chromium-family browser executable path for external extension sessions (blank = auto-select best compatible browser).",
            "",
        ),
        bool_desc(
            "browser.auto_import_profile_extensions",
            "Automatically promotes newly installed Chrome Web Store extensions from isolated Chromium profiles into SAMData/Extensions/ after browser exit.",
            false,
        ),
    ]);
    list
}
