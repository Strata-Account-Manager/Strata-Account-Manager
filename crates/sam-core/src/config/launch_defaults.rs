//! Canonical launcher, multi-instance, and FLog watcher configuration descriptors.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-16): Extract `launch.*` descriptors from defaults.rs and add `launch.auto_lock_cookies_on_multi` and `launch.windows_launch_mode`.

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

/// Returns all canonical `launch.*` configuration descriptors.
pub fn launch_descriptors() -> Vec<ConfigDescriptor> {
    vec![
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
        bool_desc(
            "launch.auto_lock_cookies_on_multi",
            "Automatically enables the RobloxCookies.dat exclusive lock (Error 773 Fix) on Windows whenever Multi-Instance is turned on.",
            true,
        ),
        str_desc(
            "launch.windows_launch_mode",
            "Windows launch dispatch strategy: 'protocol' (ShellExecuteW compatible with Bloxstrap, Fishstrap, and Official Roblox) or 'direct_exe'.",
            "protocol",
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
    ]
}
