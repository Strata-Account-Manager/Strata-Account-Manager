//! Isolated per-account WebView manager and external Chromium + CRX2/CRX3 extension sync.
//!
//! @version 1.0.4
//! Changelog:
//! - 1.0.4 (2026-12-16): Export chromium_discovery module and updated ExternalChromiumLauncher / sam_core extension types.
//! - 1.0.3 (2026-12-15): Register login_method_observer and webview_cookie_seeder and re-export WebviewLaunchOptions.
//! - 1.0.2 (2026-12-15): Register hba_bridge_script for cross-platform WebCrypto & hbaDB keypair seeding.
//! - 1.0.1 (2026-12-14): Wire cookie_capture_watcher for automated Desktop/Mobile `.ROBLOSECURITY` capture and RAM cleanup.
//! - 1.0.0 (2026-12-13): Re-export IsolatedWebviewManager, CrxExtensionUnpacker, and ExternalChromiumLauncher.

pub mod chromium_discovery;
pub mod cookie_capture_watcher;
pub mod extension_crx_unpacker;
pub mod external_chromium;
pub mod hba_bridge_script;
pub mod isolated_webview;
pub mod login_method_observer;
pub mod webview_cookie_seeder;

pub use chromium_discovery::{
    ChromiumBrand, ChromiumBrowserDiscovery, DetectedChromiumBrowser, ExtensionLoadSupport,
};
pub use extension_crx_unpacker::{CrxExtensionUnpacker, ExtensionSyncReport, SyncedExtensionEntry};
pub use external_chromium::{
    ChromiumCommandSpec, ExternalBrowserLaunchOptions, ExternalChromiumLauncher,
};
pub use isolated_webview::{IsolatedWebviewManager, OpenWebviewOutcome, WebviewLaunchOptions};
