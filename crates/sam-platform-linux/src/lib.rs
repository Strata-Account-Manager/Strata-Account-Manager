//! Native Linux platform adapter for Strata Account Manager (`SAM`).
//!
//! @version 1.0.5
//! Changelog:
//! - 1.0.5 (2026-12-16): Export sober_profiles (`SoberProfileManager`, `SoberProfileSummary`, `SoberInstallScope`, `detect_sober_flatpak`).
//! - 1.0.4 (2026-12-15): Export deep_link_launcher (`detect_linux_device_name`, `open_linux_url`).
//! - 1.0.3 (2026-12-14): Wire LinuxSecretServiceManager and LinuxAutoStartManager from keyring_and_autostart module.
//! - 1.0.2 (2026-12-13): Wire LinuxPlatformRuntime (Sober Flatpak) and normalize crate doc comments.
//! - 1.0.1 (2026-12-13): Wire runtime platform banner using sam-core identity to eliminate unused dependency warning.
//! - 1.0.0 (2026-12-13): Initial Linux adapter crate bootstrap.

/// Native Linux Sober/XDG deep-link launcher and hostname detector.
pub mod deep_link_launcher;
/// Linux FreeDesktop Secret Service keyring and XDG autostart integration.
pub mod keyring_and_autostart;
/// Linux runtime adapter integrating Sober Flatpak Multi-Instance and XDG URI handlers.
pub mod runtime;
/// Isolated per-account `$HOME` profile manager for Sober Flatpak (`org.vinegarhq.Sober`).
pub mod sober_profiles;

pub use deep_link_launcher::{detect_linux_device_name, open_linux_url};
pub use keyring_and_autostart::{LinuxAutoStartManager, LinuxSecretServiceManager};
pub use runtime::{LinuxLaunchCommand, LinuxPlatformRuntime};
pub use sober_profiles::{
    PreparedSoberProfile, SOBER_FLATPAK_ID, SoberInstallScope, SoberLaunchPlan,
    SoberProfileManager, SoberProfileSummary, detect_sober_flatpak,
};

/// Identifies the target platform adapter name.
pub const PLATFORM_ID: &str = "linux";

/// Returns whether this build targets Linux natively.
pub const fn is_native_target() -> bool {
    cfg!(target_os = "linux")
}

/// Returns the combined runtime banner for this platform adapter.
pub fn platform_banner() -> String {
    format!("{} [{}]", sam_core::runtime_identity(), PLATFORM_ID)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platform_id_matches_linux() {
        assert_eq!(PLATFORM_ID, "linux");
    }
}
