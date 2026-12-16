//! Native Windows platform adapter for Strata Account Manager (`SAM`).
//!
//! Owns native Win32 multi-instance mutex/event handling, DPAPI key protection,
//! client channel discovery, log watcher, and window grid management.
//!
//! @version 1.0.7
//! Changelog:
//! - 1.0.7 (2026-12-16): Export protocol_handler (Bloxstrap/Fishstrap/Official Registry detection) and singleton_sweeper (background ROBLOX_singletonEvent handle cleaner).
//! - 1.0.6 (2026-12-15): Export deep_link_launcher (`detect_windows_device_name`, `open_windows_protocol_uri`).
//! - 1.0.5 (2026-12-13): Wire WindowsAutoStartManager for HKCU Start with Windows support.
//! - 1.0.4 (2026-12-13): Wire nt_file_scanner and wininet_registry helper modules.
//! - 1.0.2 (2026-12-13): Clean up module-level documentation wording for production clarity.
//! - 1.0.1 (2026-12-13): Wire runtime platform banner using sam-core identity to eliminate unused dependency warning.
//! - 1.0.0 (2026-12-13): Initial Windows adapter crate bootstrap.

/// HKCU `Start with Windows` startup registry manager.
pub mod autostart;
/// Client channel discovery (Official, Bloxstrap, Fishstrap, custom).
pub mod client_channels;
/// Exclusive `RobloxCookies.dat` lock guard for error 773 mitigation.
pub mod cookies_773_guard;
/// Native Windows deep-link protocol launcher (`ShellExecuteW`) and host device name detector.
pub mod deep_link_launcher;
/// Windows DPAPI secret sealing (`CurrentUser` scope) and legacy entropy support.
pub mod dpapi;
/// Atomic JSON FastFlags patcher for `ClientAppSettings.json`.
pub mod fast_flags_patcher;
/// Non-blocking Roblox FLog tail watcher and Beta Home Menu state machine.
pub mod log_watcher;
/// Native Windows multi-instance singleton mutex and event manager.
pub mod multi_instance;
/// Pure-Rust NT open disk file handle scanner.
pub mod nt_file_scanner;
/// Pure-Rust NT handle enumeration and safe remote handle closing.
pub mod nt_handle_closer;
/// Pure-Rust process command line and open log handle inspector.
pub mod process_inspector;
/// Windows Registry detector for the registered `roblox-player:` protocol handler.
pub mod protocol_handler;
/// Concrete `PlatformClientRuntime` implementation for Windows.
pub mod runtime;
/// Lightweight background sweeper closing `ROBLOX_singletonEvent` handles on newly spawned Roblox PIDs.
pub mod singleton_sweeper;
/// Opt-in crash-safe WinInet system proxy manager with recovery journal.
pub mod system_proxy_guard;
/// Multi-monitor client window grid layout and title manager.
pub mod window_grid;
/// HKCU WinInet registry snapshot reader and writer.
pub mod wininet_registry;

pub use autostart::{AUTOSTART_VALUE_NAME, WindowsAutoStartManager};
pub use client_channels::WindowsClientChannelDetector;
pub use cookies_773_guard::RobloxCookiesLockGuard;
pub use deep_link_launcher::{detect_windows_device_name, open_windows_protocol_uri};
pub use dpapi::{LEGACY_RAM_DPAPI_ENTROPY, WindowsDpapiProtector};
pub use fast_flags_patcher::{FastFlagsPatcher, TARGET_FPS_FAST_FLAG};
pub use log_watcher::{
    ClientLifecycleState, LogWatcherOptions, LogWatcherStateMachine, RobloxLogWatcher,
    WatcherSignal,
};
pub use multi_instance::{
    ROBLOX_SINGLETON_EVENT, ROBLOX_SINGLETON_MUTEX, Win32MultiInstanceEngine,
};
pub use process_inspector::Win32ProcessInspector;
pub use protocol_handler::{
    WindowsProtocolHandlerInfo, WindowsProtocolHandlerKind, classify_protocol_command,
    detect_windows_protocol_handler,
};
pub use runtime::WindowsPlatformRuntime;
pub use singleton_sweeper::WindowsSingletonEventSweeper;
pub use system_proxy_guard::{
    CrashSafeWindowsSystemProxy, SystemProxyRecoveryJournal, SystemProxySnapshot,
};
pub use window_grid::WindowsWindowGridManager;

/// Identifies the target platform adapter name.
pub const PLATFORM_ID: &str = "windows";

/// Returns whether this build targets Windows natively.
pub const fn is_native_target() -> bool {
    cfg!(target_os = "windows")
}

/// Returns the combined runtime banner for this platform adapter.
pub fn platform_banner() -> String {
    format!("{} [{}]", sam_core::runtime_identity(), PLATFORM_ID)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platform_id_matches_windows() {
        assert_eq!(PLATFORM_ID, "windows");
        assert!(!sam_core::APP_ABBREVIATION.is_empty());
    }
}
