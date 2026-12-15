//! Native macOS platform adapter for Strata Account Manager (`SAM`).
//!
//! @version 1.0.4
//! Changelog:
//! - 1.0.4 (2026-12-15): Export deep_link_launcher (`build_macos_launch_args`, `detect_macos_device_name`, `open_macos_url`).
//! - 1.0.3 (2026-12-14): Wire MacOsKeychainManager and MacOsAutoStartManager from keychain_and_autostart module.
//! - 1.0.2 (2026-12-13): Wire MacOsPlatformRuntime and normalize crate doc comments.
//! - 1.0.1 (2026-12-13): Wire runtime platform banner using sam-core identity to eliminate unused dependency warning.
//! - 1.0.0 (2026-12-13): Initial macOS adapter crate bootstrap.

/// Native macOS Launch Services deep-link launcher and host ComputerName detector.
pub mod deep_link_launcher;
/// macOS Keychain secret storage and LaunchAgent autostart integration.
pub mod keychain_and_autostart;
/// macOS runtime adapter supporting `open -n -a Roblox.app` multi-instance launches.
pub mod runtime;

pub use deep_link_launcher::{build_macos_launch_args, detect_macos_device_name, open_macos_url};
pub use keychain_and_autostart::{MacOsAutoStartManager, MacOsKeychainManager};
pub use runtime::{MacOsLaunchCommand, MacOsPlatformRuntime};

/// Identifies the target platform adapter name.
pub const PLATFORM_ID: &str = "macos";

/// Returns whether this build targets macOS natively.
pub const fn is_native_target() -> bool {
    cfg!(target_os = "macos")
}

/// Returns the combined runtime banner for this platform adapter.
pub fn platform_banner() -> String {
    format!("{} [{}]", sam_core::runtime_identity(), PLATFORM_ID)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platform_id_matches_macos() {
        assert_eq!(PLATFORM_ID, "macos");
    }
}
