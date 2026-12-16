//! Cross-platform client runtime contract and launch data models.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-16): Add `prepare_before_launch`, `preferred_launcher_mode`, and `is_cookies_773_locked` hooks on PlatformClientRuntime and extend MultiInstanceStatus with handler/773/warning diagnostics.
//! - 1.0.1 (2026-12-15): Add LaunchTarget::ShareLinkFallback for resilient VIP/Invite share-link launching across all 5 OSes.
//! - 1.0.0 (2026-12-13): Initial PlatformClientRuntime trait and launch/session/window structs.

use crate::error::SamResult;
use crate::security::SecretString;
use serde::{Deserialize, Serialize};
use std::future::Future;
use std::path::PathBuf;
use uuid::Uuid;

/// Target join destination for a Roblox client launch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum LaunchTarget {
    /// Join any public server of `place_id`.
    Place {
        /// Numeric Roblox place identifier.
        place_id: u64,
        /// Sets `isTeleport=true` for sub-place teleports.
        is_teleport: bool,
    },
    /// Join a specific public server instance by `job_id`.
    Job {
        /// Numeric Roblox place identifier.
        place_id: u64,
        /// Target server `gameId` / `jobId`.
        job_id: String,
        /// Sets `isTeleport=true` for sub-place teleports.
        is_teleport: bool,
    },
    /// Join a private / VIP server via `access_code` or `link_code`.
    PrivateServer {
        /// Numeric Roblox place identifier.
        place_id: u64,
        /// Resolved private server access UUID (when available).
        access_code: Option<String>,
        /// Private server share link code (when joining via URL code).
        link_code: Option<String>,
    },
    /// Follow a specific user currently in-game.
    FollowUser {
        /// Target Roblox user identifier to follow.
        target_user_id: u64,
    },
    /// Open a Roblox share/invite link directly via native `roblox://navigation/share_links`.
    ShareLinkFallback {
        /// Share link `code` (`linkId`) extracted from `/share?code=...`.
        share_code: String,
        /// Share link `type` (`Server`, `ExperienceInvite`, or `ExperienceDetails`).
        share_type: String,
    },
    /// Open the Roblox desktop app home without joining a place immediately.
    AppHome,
}

/// Complete launch specification for a single account session.
#[derive(Debug, Clone)]
pub struct LaunchRequest {
    /// Persistent `SAM` account identifier.
    pub account_id: Uuid,
    /// Roblox account username (used for window titling and diagnostics).
    pub username: String,
    /// Optional user alias displayed in window titles.
    pub alias: Option<String>,
    /// Single-use authentication ticket from `AuthTicketClient`.
    pub auth_ticket: SecretString,
    /// Persistent 12-digit browser tracker ID used to avoid duplicate sessions.
    pub browser_tracker_id: String,
    /// Destination place, server, private server, or follow target.
    pub target: LaunchTarget,
    /// Optional client channel name (for example, `LIVE`, `zlive`, or custom).
    pub channel: Option<String>,
    /// Optional explicit executable or launcher path (Bloxstrap, Fishstrap, Sober, custom).
    pub preferred_executable: Option<PathBuf>,
    /// Locale code passed to `robloxLocale` and `gameLocale` (defaults to `en_us`).
    pub locale: String,
}

/// Metadata returned after spawning a client session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaunchedSessionHandle {
    /// Operating system process ID (`0` when launched via indirect URI shell handler).
    pub pid: u32,
    /// Account ID associated with this session.
    pub account_id: Uuid,
    /// Browser tracker ID embedded in the launched URI.
    pub browser_tracker_id: String,
    /// Effective launcher channel label.
    pub channel_label: String,
    /// Redacted launch summary (never exposes the raw auth ticket).
    pub redacted_uri_preview: String,
}

/// Live OS-level client session discovered by the platform runtime.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunningSessionInfo {
    /// Operating system process ID.
    pub pid: u32,
    /// Extracted `-b <BrowserTrackerID>` value when present.
    pub browser_tracker_id: Option<String>,
    /// Active log file path when resolved.
    pub log_file_path: Option<PathBuf>,
    /// Current working set memory in megabytes when available.
    pub memory_mb: Option<u64>,
    /// Current window rectangle when visible.
    pub window_rect: Option<WindowRect>,
}

/// Screen-space rectangle in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowRect {
    /// Left X coordinate.
    pub x: i32,
    /// Top Y coordinate.
    pub y: i32,
    /// Window width in pixels.
    pub width: i32,
    /// Window height in pixels.
    pub height: i32,
}

/// Installed client launcher or channel discovered on the host OS.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientChannelInfo {
    /// Stable identifier (for example, `official_roblox`, `bloxstrap`, `fishstrap`, `sober`).
    pub id: String,
    /// Human-readable English label.
    pub display_name: String,
    /// Resolved executable path or Flatpak app identifier.
    pub executable_path: PathBuf,
    /// Optional directory containing `ClientSettings/ClientAppSettings.json`.
    pub client_settings_dir: Option<PathBuf>,
    /// True when this channel is currently installed and runnable.
    pub available: bool,
}

/// Live multi-instance lock state reported by the platform runtime.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MultiInstanceStatus {
    /// True when the OS supports native multi-instance management.
    pub supported: bool,
    /// True when multi-instance is currently enabled by the user.
    pub enabled: bool,
    /// True when the singleton mutex/profile guard is actively held.
    pub singleton_guard_active: bool,
    /// Number of singleton handles closed across running client processes.
    pub closed_remote_handles: usize,
    /// True when the exclusive `RobloxCookies.dat` lock (Error 773 Fix) is currently held.
    #[serde(default)]
    pub cookies_773_locked: bool,
    /// Human-readable active launch handler (e.g. `Bloxstrap`, `Fishstrap`, `Official Roblox Player`, `Sober (Flatpak)`).
    #[serde(default)]
    pub active_handler: Option<String>,
    /// Optional non-fatal English warning (e.g. `RobloxCookies.dat` already locked by an existing client).
    #[serde(default)]
    pub warning: Option<String>,
}

/// Platform-specific runtime contract implemented by Windows, macOS, Linux, and Mobile crates.
pub trait PlatformClientRuntime: Send + Sync {
    /// Returns the short platform identifier (`windows`, `macos`, `linux`, `mobile`).
    fn platform_id(&self) -> &'static str;

    /// Enables or disables native multi-instance support (default disabled).
    fn set_multi_instance(&self, enabled: bool) -> SamResult<MultiInstanceStatus>;

    /// Returns the current multi-instance lock status.
    fn multi_instance_status(&self) -> MultiInstanceStatus;

    /// Enables or disables the exclusive `RobloxCookies.dat` lock guard (error 773 mitigation).
    fn set_cookies_773_lock(&self, enabled: bool) -> SamResult<bool>;

    /// Returns `true` when the exclusive `RobloxCookies.dat` lock guard is actively held.
    fn is_cookies_773_locked(&self) -> bool {
        false
    }

    /// Performs lightweight OS-specific singleton cleanup immediately before spawning a new client
    /// (Windows closes `ROBLOX_singletonEvent`, macOS unlinks `/RobloxPlayerUniq`, Linux verifies Sober).
    fn prepare_before_launch(&self) -> SamResult<usize> {
        Ok(0)
    }

    /// Describes the active native launch mode or registered handler label for UI diagnostics.
    fn preferred_launcher_mode(&self) -> &'static str {
        "protocol"
    }

    /// Discovers installed Roblox client channels and compatible launchers.
    fn discover_client_channels(&self) -> Vec<ClientChannelInfo>;

    /// Launches a client session for `request`.
    fn launch_session(
        &self,
        request: &LaunchRequest,
    ) -> impl Future<Output = SamResult<LaunchedSessionHandle>> + Send;

    /// Lists running Roblox client sessions detected on the host OS.
    fn list_running_sessions(&self) -> SamResult<Vec<RunningSessionInfo>>;

    /// Arranges running client windows across the provided monitor work areas.
    fn arrange_windows(&self, monitors: &[WindowRect]) -> SamResult<usize>;

    /// Protects secret bytes using the OS native keyring / DPAPI mechanism.
    fn protect_secret(&self, plaintext: &[u8]) -> SamResult<Vec<u8>>;

    /// Unprotects secret bytes previously protected by `protect_secret`.
    fn unprotect_secret(&self, ciphertext: &[u8]) -> SamResult<Vec<u8>>;
}
