//! Tauri v2 mobile plugin entry point exposing `SamMobileBrowserExt` for iOS and Android.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-16): Add `launch_roblox_deep_link` and `list_installed_roblox_packages` native Android/iOS plugin bridges.
//! - 1.0.1 (2026-12-15): Add save_file bridge invoking native iOS UIDocumentPickerViewController and Android SAF ACTION_CREATE_DOCUMENT.
//! - 1.0.0 (2026-12-14): Initial Rust bridge registering iOS Swift and Android Kotlin mobile browser plugins.

/// Typed IPC request/response payloads for mobile browser, Save File picker, and Roblox deep-link launching.
pub mod models;

use crate::models::{
    InstalledRobloxPackagesResponse, LaunchMobileDeepLinkOutcome, LaunchMobileDeepLinkRequest,
    MobileBrowserOutcome, OpenMobileBrowserRequest, SaveMobileFileOutcome, SaveMobileFileRequest,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use tauri::plugin::{Builder, PluginApi, PluginHandle, TauriPlugin};
use tauri::{AppHandle, Manager, Runtime};

#[derive(Serialize)]
struct EmptyPluginArgs {}

#[cfg(target_os = "ios")]
tauri::ios_plugin_binding!(init_plugin_sam_mobile_browser);

/// Managed handle wrapping the native iOS/Android plugin bridge.
pub struct SamMobileBrowser<R: Runtime>(PluginHandle<R>);

impl<R: Runtime> SamMobileBrowser<R> {
    /// Opens the isolated native WebView sheet on iOS or Android and awaits cookie capture or close.
    pub fn open_browser(
        &self,
        payload: OpenMobileBrowserRequest,
    ) -> Result<MobileBrowserOutcome, String> {
        self.0
            .run_mobile_plugin("openBrowser", payload)
            .map_err(|err| format!("Native mobile browser failed: {err}"))
    }

    /// Presents the native iOS/Android Save File destination picker and moves the staged file.
    pub fn save_file(
        &self,
        payload: SaveMobileFileRequest,
    ) -> Result<SaveMobileFileOutcome, String> {
        self.0
            .run_mobile_plugin("saveFile", payload)
            .map_err(|err| format!("Native mobile file export failed: {err}"))
    }

    /// Launches a `roblox://` deep link natively via Android `Intent(ACTION_VIEW)` or iOS `UIApplication.shared.open`.
    pub fn launch_roblox_deep_link(
        &self,
        payload: LaunchMobileDeepLinkRequest,
    ) -> Result<LaunchMobileDeepLinkOutcome, String> {
        self.0
            .run_mobile_plugin("launchRobloxDeepLink", payload)
            .map_err(|err| format!("Native mobile Roblox deep-link dispatch failed: {err}"))
    }

    /// Queries installed Roblox-compatible packages and Android Work/Dual Profile availability.
    pub fn list_installed_roblox_packages(&self) -> Result<InstalledRobloxPackagesResponse, String> {
        self.0
            .run_mobile_plugin("listInstalledRobloxPackages", EmptyPluginArgs {})
            .map_err(|err| format!("Failed listing installed mobile Roblox packages: {err}"))
    }
}

/// Extension trait providing ergonomic access to [`SamMobileBrowser`] from `AppHandle`.
pub trait SamMobileBrowserExt<R: Runtime> {
    /// Returns a reference to the registered [`SamMobileBrowser`] plugin handle.
    fn sam_mobile_browser(&self) -> &SamMobileBrowser<R>;
}

impl<R: Runtime, T: Manager<R>> SamMobileBrowserExt<R> for T {
    fn sam_mobile_browser(&self) -> &SamMobileBrowser<R> {
        self.state::<SamMobileBrowser<R>>().inner()
    }
}

fn init_mobile<R: Runtime, C: DeserializeOwned>(
    _app: &AppHandle<R>,
    api: PluginApi<R, C>,
) -> Result<SamMobileBrowser<R>, Box<dyn std::error::Error>> {
    #[cfg(target_os = "android")]
    let handle = api.register_android_plugin(
        "io.github.strataaccountmanager.mobilebrowser",
        "SamMobileBrowserPlugin",
    )?;
    #[cfg(target_os = "ios")]
    let handle = api.register_ios_plugin(init_plugin_sam_mobile_browser)?;
    Ok(SamMobileBrowser(handle))
}

/// Initializes and registers the native `sam-mobile-browser` Tauri v2 plugin.
pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("sam-mobile-browser")
        .setup(|app, api| {
            let plugin = init_mobile(app, api)?;
            app.manage(plugin);
            Ok(())
        })
        .build()
}
