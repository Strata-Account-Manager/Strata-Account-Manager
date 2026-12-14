//! Isolated per-account WebView manager and external Chromium + CRX2/CRX3 extension sync.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Re-export IsolatedWebviewManager, CrxExtensionUnpacker, and ExternalChromiumLauncher.

pub mod extension_crx_unpacker;
pub mod external_chromium;
pub mod isolated_webview;

pub use extension_crx_unpacker::{
    CrxExtensionUnpacker, ExtensionSyncManifest, ExtensionSyncReport, SyncedExtensionEntry,
};
pub use external_chromium::{
    ChromiumCommandSpec, ExternalBrowserLaunchOptions, ExternalChromiumLauncher,
};
pub use isolated_webview::{IsolatedWebviewManager, OpenWebviewOutcome};
