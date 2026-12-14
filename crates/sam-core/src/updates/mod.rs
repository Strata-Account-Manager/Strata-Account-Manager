//! Signed staged auto-updater (`ETag` + `SHA-256` + `Ed25519` + rollback).
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Re-export ReleaseManifestChecker and SafeAutoUpdater.

mod manifest_checker;
mod staged_installer;

pub use manifest_checker::{
    ReleaseManifest, ReleaseManifestChecker, UpdateCheckOutcome, is_newer_semver,
};
pub use staged_installer::{SafeAutoUpdater, StagedUpdateArtifact};
