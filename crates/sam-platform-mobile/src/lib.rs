//! Mobile (Android and iOS) companion adapter for Strata Account Manager (`SAM`).
//!
//! @version 1.0.4
//! Changelog:
//! - 1.0.4 (2026-12-15): Export deep_link_launcher (`MobileDeepLinkDispatch`, `build_mobile_deep_link_dispatch`, `detect_mobile_device_name`).
//! - 1.0.3 (2026-12-14): Wire AndroidMultiInstanceCatalog for clean multi-package / Dual Apps / Work Profile launching on Android.
//! - 1.0.2 (2026-12-13): Wire MobileCompanionClient, MobileSessionManager, and normalize crate doc comments.
//! - 1.0.1 (2026-12-13): Wire runtime platform banner using sam-core identity to eliminate unused dependency warning.
//! - 1.0.0 (2026-12-13): Initial mobile companion adapter crate bootstrap.

/// Clean Android multi-package / Dual Apps / Work Profile slot catalog and Intent URI builder.
pub mod android_multi_instance;
/// End-to-end encrypted Mobile Companion client (`X25519` + `ChaCha20-Poly1305`).
pub mod companion_client;
/// Native Android Intent & iOS URL Scheme deep-link dispatcher and mobile device name helper.
pub mod deep_link_launcher;
/// Mobile keystore bridge contract, isolated WebView partitions, and `roblox://` deep-links.
pub mod mobile_vault_bridge;

pub use android_multi_instance::{AndroidMultiInstanceCatalog, AndroidPackageSlot};
pub use companion_client::{MobileCompanionClient, PendingMobileHandshake};
pub use deep_link_launcher::{
    MobileDeepLinkDispatch, build_mobile_deep_link_dispatch, detect_mobile_device_name,
};
pub use mobile_vault_bridge::{
    MobileKeystoreBridge, MobileOsKind, MobileSessionManager, MobileWebviewProfile,
};

/// Identifies the target platform adapter name.
pub const PLATFORM_ID: &str = "mobile";

/// Returns whether this build targets Android or iOS natively.
pub const fn is_native_target() -> bool {
    cfg!(any(target_os = "android", target_os = "ios"))
}

/// Returns the combined runtime banner for this platform adapter.
pub fn platform_banner() -> String {
    format!("{} [{}]", sam_core::runtime_identity(), PLATFORM_ID)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platform_id_matches_mobile() {
        assert_eq!(PLATFORM_ID, "mobile");
    }
}
