//! Release update checkers (`ETag` 304) and staged signature verification.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-15): Export GitHubReleaseChecker and UpdateNoticeDto for one-time-per-version update notices.
//! - 1.0.0 (2026-12-13): Re-export ReleaseManifestChecker and SafeAutoUpdater.

mod github_release_checker;
mod manifest_checker;
mod staged_installer;

pub use github_release_checker::{
    DEFAULT_GITHUB_LATEST_RELEASE_API, DEFAULT_GITHUB_RELEASES_PAGE, GitHubReleaseChecker,
    UpdateNoticeDto,
};
pub use manifest_checker::{
    ReleaseManifest, ReleaseManifestChecker, UpdateCheckOutcome, is_newer_semver,
};
pub use staged_installer::{SafeAutoUpdater, StagedUpdateArtifact};
