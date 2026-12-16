//! Cross-platform game client launcher contracts, URI builders, deep links, and batch launch coordinator.
//!
//! @version 1.0.3
//! Changelog:
//! - 1.0.3 (2026-12-16): Export TrackerIdGuard, BuiltDirectPlayerArgs, BatchLaunchStage, and BatchLaunchProgressEvent.
//! - 1.0.2 (2026-12-15): Export UniversalDeepLinkBuilder and PlatformDeepLinkBundle for 5-OS deep-link launching.
//! - 1.0.1 (2026-12-14): Wire cross-platform FastFlagsPatcher for Windows, macOS, and Linux/Sober.
//! - 1.0.0 (2026-12-13): Re-export PlatformClientRuntime, RobloxLaunchUriBuilder, and BatchLaunchCoordinator.

mod batch_coordinator;
mod deep_link_builder;
mod fast_flags_patcher;
mod runtime_contract;
mod tracker_id_guard;
mod uri_builder;

pub use batch_coordinator::{
    BatchLaunchCoordinator, BatchLaunchItemOutcome, BatchLaunchProgressEvent, BatchLaunchStage,
    BatchLaunchStrategy, BatchLaunchSummary,
};
pub use deep_link_builder::{PlatformDeepLinkBundle, UniversalDeepLinkBuilder};
pub use fast_flags_patcher::{FastFlagsPatcher, TARGET_FPS_FAST_FLAG};
pub use runtime_contract::{
    ClientChannelInfo, LaunchRequest, LaunchTarget, LaunchedSessionHandle, MultiInstanceStatus,
    PlatformClientRuntime, RunningSessionInfo, WindowRect,
};
pub use tracker_id_guard::TrackerIdGuard;
pub use uri_builder::{BuiltDirectPlayerArgs, BuiltLaunchUri, RobloxLaunchUriBuilder};
