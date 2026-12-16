//! Native Android & iOS Roblox deep-link execution and installed package / Work Profile discovery IPC.
//!
//! Routes 100% of mobile game launches through `tauri-plugin-sam-mobile-browser` (native Kotlin
//! `Intent(ACTION_VIEW)` on Android and native Swift `UIApplication.shared.open` on iOS) so WebViews
//! never hit `ERR_UNKNOWN_URL_SCHEME`.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-16): Initial mobile_deep_link_commands exposing `mobile_detect_installed_packages`, `mobile_launch_deep_link`, and shared `dispatch_mobile_target_native` helper.

use crate::state::{SamAppState, SamCommandResponse};
use sam_core::diagnostics::AuditLevel;
use sam_core::error::{SamError, SamResult};
use sam_core::launcher::{LaunchTarget, UniversalDeepLinkBuilder};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};
#[cfg(any(target_os = "android", target_os = "ios"))]
use tauri_plugin_sam_mobile_browser::{
    SamMobileBrowserExt, models::LaunchMobileDeepLinkRequest,
};

/// Single Android Roblox package discovered on device.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectedAndroidPackageDto {
    /// Android package identifier (e.g. `com.roblox.client`, `com.roblox.client.vnggames`).
    pub package_name: String,
    /// Localized application label reported by Android PackageManager.
    pub label: String,
    /// True when the package is currently installed on this device.
    pub installed: bool,
}

/// Device-level scan result of installed Roblox Android packages and Work/Dual Profile presence.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AndroidInstalledScanDto {
    /// Discovered installed packages responding to `roblox://` or official Roblox package IDs.
    pub packages: Vec<DetectedAndroidPackageDto>,
    /// True when Android reports multiple user profiles (Work Profile / Dual Apps / Shelter).
    pub has_multiple_user_profiles: bool,
    /// Count of user profiles reported by Android `UserManager`.
    pub user_profile_count: u32,
}

/// Native mobile deep-link launch result returned to the mobile shell UI.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MobileNativeLaunchResultDto {
    /// True when the OS accepted the launch intent or URL scheme.
    pub launched: bool,
    /// True when a fallback path (unpinned handler or HTTPS Universal Link) was used.
    pub used_fallback: bool,
    /// Dispatch mechanism label (`android_intent_package`, `android_intent_chooser`, `ios_url_scheme`, etc.).
    pub method: String,
    /// Resolved Android package name when applicable.
    pub resolved_package: Option<String>,
    /// Optional English diagnostic message on fallback or failure.
    pub error_detail: Option<String>,
    /// Primary `roblox://` deep-link URI passed to the native OS launcher.
    pub primary_uri: String,
    /// Secondary HTTPS Universal Link / browser fallback URI.
    pub fallback_uri: String,
}

/// Shared native mobile dispatcher used by both `mobile_launch_deep_link` and `launcher_launch_account`.
pub(crate) fn dispatch_mobile_target_native(
    app: &AppHandle,
    target: &LaunchTarget,
    android_package: Option<&str>,
    use_chooser: bool,
    launch_adjacent: bool,
) -> SamResult<MobileNativeLaunchResultDto> {
    let bundle = UniversalDeepLinkBuilder::build(target)?;
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let cleaned_pkg = android_package
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let req = LaunchMobileDeepLinkRequest {
            uri: bundle.universal_scheme_uri.clone(),
            fallback_https_uri: Some(bundle.universal_https_fallback.clone()),
            android_package: cleaned_pkg,
            use_chooser,
            launch_adjacent,
            chooser_title: Some("Launch Roblox Instance".to_owned()),
        };
        let outcome = app
            .sam_mobile_browser()
            .launch_roblox_deep_link(req)
            .map_err(SamError::process_launch)?;
        return Ok(MobileNativeLaunchResultDto {
            launched: outcome.launched,
            used_fallback: outcome.used_fallback,
            method: outcome.method,
            resolved_package: outcome.resolved_package,
            error_detail: outcome.error_detail,
            primary_uri: bundle.universal_scheme_uri,
            fallback_uri: bundle.universal_https_fallback,
        });
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = (app, bundle, android_package, use_chooser, launch_adjacent);
        Err(SamError::platform_unsupported(
            "Native mobile deep-link dispatch is only available on Android and iOS",
        ))
    }
}

/// Queries Android `PackageManager` and `UserManager` for installed Roblox packages and Work/Dual Profiles.
#[tauri::command]
pub async fn mobile_detect_installed_packages(
    app: AppHandle,
    state: State<'_, SamAppState>,
) -> Result<SamCommandResponse<AndroidInstalledScanDto>, ()> {
    #[cfg(target_os = "android")]
    {
        let scan = match app.sam_mobile_browser().list_installed_roblox_packages() {
            Ok(s) => s,
            Err(err) => return Ok(SamCommandResponse::failure(SamError::process_launch(err))),
        };
        let packages: Vec<DetectedAndroidPackageDto> = scan
            .packages
            .into_iter()
            .map(|p| DetectedAndroidPackageDto {
                package_name: p.package_name,
                label: p.label,
                installed: true,
            })
            .collect();
        state
            .record_audit(
                AuditLevel::Info,
                "mobile_launcher",
                &format!(
                    "Detected {} installed Android Roblox package(s); multi-profile={} (profiles={})",
                    packages.len(),
                    scan.has_multiple_user_profiles,
                    scan.user_profile_count
                ),
            )
            .await;
        return Ok(SamCommandResponse::success(AndroidInstalledScanDto {
            packages,
            has_multiple_user_profiles: scan.has_multiple_user_profiles,
            user_profile_count: scan.user_profile_count,
        }));
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, state);
        Ok(SamCommandResponse::success(AndroidInstalledScanDto {
            packages: Vec::new(),
            has_multiple_user_profiles: false,
            user_profile_count: 1,
        }))
    }
}

/// Launches any `LaunchTarget` natively on Android (`Intent.ACTION_VIEW`) or iOS (`UIApplication.shared.open`).
#[tauri::command]
pub async fn mobile_launch_deep_link(
    app: AppHandle,
    state: State<'_, SamAppState>,
    target: LaunchTarget,
    android_package: Option<String>,
    use_chooser: Option<bool>,
    launch_adjacent: Option<bool>,
) -> Result<SamCommandResponse<MobileNativeLaunchResultDto>, ()> {
    let res = dispatch_mobile_target_native(
        &app,
        &target,
        android_package.as_deref(),
        use_chooser.unwrap_or(false),
        launch_adjacent.unwrap_or(false),
    );
    match res {
        Ok(outcome) => {
            state
                .record_audit(
                    if outcome.launched {
                        AuditLevel::Info
                    } else {
                        AuditLevel::Warn
                    },
                    "mobile_launcher",
                    &format!(
                        "Native mobile deep-link launch: launched={} method={} fallback={} pkg={}",
                        outcome.launched,
                        outcome.method,
                        outcome.used_fallback,
                        outcome.resolved_package.as_deref().unwrap_or("default")
                    ),
                )
                .await;
            Ok(SamCommandResponse::success(outcome))
        }
        Err(err) => Ok(SamCommandResponse::failure(err)),
    }
}
