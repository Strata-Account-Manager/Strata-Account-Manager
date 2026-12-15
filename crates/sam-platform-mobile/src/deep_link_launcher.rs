//! Native Android Intent & iOS URL Scheme deep-link dispatcher and mobile host device name helper.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-15): Initial MobileDeepLinkDispatcher supporting all LaunchTarget modes on Android (multi-package Intent) and iOS (`roblox://` + Universal Link fallback).

use sam_core::error::SamResult;
use sam_core::launcher::{LaunchTarget, UniversalDeepLinkBuilder};
use serde::{Deserialize, Serialize};

/// Mobile deep-link dispatch envelope returned to the mobile shell/plugin for execution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobileDeepLinkDispatch {
    /// Target mobile OS (`android` or `ios`).
    pub target_os: String,
    /// Primary launch URI (`intent://...package=...;end` on Android, `roblox://...` on iOS).
    pub primary_uri: String,
    /// Universal scheme or HTTPS fallback URI when the primary handler is unavailable.
    pub fallback_uri: String,
    /// Selected Android package identifier when targeting Android.
    pub android_package: Option<String>,
}

/// Detects a sensible default mobile device name when no OS bridge override has been provided.
pub fn detect_mobile_device_name() -> String {
    if cfg!(target_os = "ios") {
        "SAM-iOS".to_owned()
    } else if cfg!(target_os = "android") {
        std::env::var("RO_PRODUCT_MODEL")
            .ok()
            .map(|s| s.trim().chars().take(48).collect::<String>())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "SAM-Android".to_owned())
    } else {
        "SAM-Mobile".to_owned()
    }
}

/// Builds a complete Android Intent or iOS URL Scheme + Universal Link dispatch bundle for `target`.
pub fn build_mobile_deep_link_dispatch(
    target: &LaunchTarget,
    android_package: Option<&str>,
    is_ios: bool,
) -> SamResult<MobileDeepLinkDispatch> {
    let bundle = UniversalDeepLinkBuilder::build(target)?;
    if is_ios {
        return Ok(MobileDeepLinkDispatch {
            target_os: "ios".to_owned(),
            primary_uri: bundle.universal_scheme_uri,
            fallback_uri: bundle.universal_https_fallback,
            android_package: None,
        });
    }

    let pkg = android_package
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("com.roblox.client");
    let intent_uri = UniversalDeepLinkBuilder::build_android_intent(&bundle, pkg)?;
    Ok(MobileDeepLinkDispatch {
        target_os: "android".to_owned(),
        primary_uri: intent_uri,
        fallback_uri: bundle.universal_scheme_uri,
        android_package: Some(pkg.to_owned()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_android_intent_and_ios_universal_fallback_for_vip_and_invite()
    -> Result<(), Box<dyn std::error::Error>> {
        let vip = LaunchTarget::PrivateServer {
            place_id: 2753915549,
            access_code: None,
            link_code: Some("994210".to_owned()),
        };
        let android = build_mobile_deep_link_dispatch(&vip, Some("com.roblox.client.vnggames"), false)?;
        assert!(android.primary_uri.starts_with("intent://experiences/start?placeId=2753915549&linkCode=994210#Intent;"));
        assert!(android.primary_uri.contains("package=com.roblox.client.vnggames"));

        let ios = build_mobile_deep_link_dispatch(&vip, None, true)?;
        assert_eq!(
            ios.primary_uri,
            "roblox://experiences/start?placeId=2753915549&linkCode=994210"
        );
        assert!(ios.fallback_uri.starts_with("https://www.roblox.com/"));
        Ok(())
    }
}
