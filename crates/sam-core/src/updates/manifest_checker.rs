//! ETag-aware GitHub release manifest checker for `SafeAutoUpdater`.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-13): Use CORE_VERSION constant for User-Agent header.
//! - 1.0.0 (2026-12-13): Initial ReleaseManifestChecker with ETag 304 support and semantic version ordering.

use crate::error::{SamError, SamResult};
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// Signed release descriptor fetched from the official release channel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseManifest {
    /// Semantic version string (`"1.0.1"`).
    pub version: String,
    /// Direct download URL for the platform release package.
    pub download_url: String,
    /// Expected lowercase hex-encoded SHA-256 digest of the artifact bytes.
    pub sha256_hex: String,
    /// Base64-encoded 64-byte Ed25519 signature over the artifact bytes.
    pub ed25519_signature_b64: String,
    /// Concise release notes summary.
    pub release_notes: String,
}

/// Outcome of polling the release manifest endpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCheckOutcome {
    /// Server responded `304 Not Modified` for the cached ETag.
    NotModified,
    /// Installed version is already equal to or newer than the remote manifest.
    UpToDate {
        /// Latest ETag header returned by the server.
        etag: Option<String>,
    },
    /// A newer version is available and ready for staged verification.
    UpdateAvailable {
        /// Parsed release manifest.
        manifest: ReleaseManifest,
        /// Latest ETag header returned by the server.
        etag: Option<String>,
    },
}

/// Checks for newer `SAM` releases using conditional `If-None-Match` (`ETag`) HTTP requests.
pub struct ReleaseManifestChecker {
    manifest_url: String,
    client: reqwest::Client,
}

impl ReleaseManifestChecker {
    /// Creates a new checker targeting `manifest_url`.
    pub fn new(manifest_url: impl Into<String>, timeout_ms: u64) -> SamResult<Self> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_millis(timeout_ms.clamp(1_000, 30_000)))
            .user_agent(format!("SAM/{}", crate::CORE_VERSION))
            .build()
            .map_err(|err| SamError::network(format!("Failed building updater HTTP client: {err}")))?;
        Ok(Self {
            manifest_url: manifest_url.into(),
            client,
        })
    }

    /// Checks whether a newer release exists compared to `current_version`.
    pub async fn check(
        &self,
        current_version: &str,
        previous_etag: Option<&str>,
    ) -> SamResult<UpdateCheckOutcome> {
        let mut req = self.client.get(&self.manifest_url);
        if let Some(etag) = previous_etag.map(str::trim).filter(|e| !e.is_empty()) {
            req = req.header("If-None-Match", etag);
        }

        let resp = req
            .send()
            .await
            .map_err(|err| SamError::network(format!("Update manifest request failed: {err}")))?;

        if resp.status() == reqwest::StatusCode::NOT_MODIFIED {
            return Ok(UpdateCheckOutcome::NotModified);
        }
        if !resp.status().is_success() {
            return Err(SamError::network(format!(
                "Update manifest endpoint returned HTTP {}",
                resp.status().as_u16()
            )));
        }

        let etag = resp
            .headers()
            .get("etag")
            .and_then(|v| v.to_str().ok())
            .map(ToOwned::to_owned);
        let manifest: ReleaseManifest = resp.json().await.map_err(|err| {
            SamError::update_verification(format!("Invalid release manifest JSON: {err}"))
        })?;

        if is_newer_semver(&manifest.version, current_version) {
            Ok(UpdateCheckOutcome::UpdateAvailable { manifest, etag })
        } else {
            Ok(UpdateCheckOutcome::UpToDate { etag })
        }
    }
}

/// Compares `candidate` against `current` using numeric `major.minor.patch` ordering.
pub fn is_newer_semver(candidate: &str, current: &str) -> bool {
    parse_semver_tuple(candidate) > parse_semver_tuple(current)
}

fn parse_semver_tuple(raw: &str) -> (u64, u64, u64) {
    let clean = raw.trim().trim_start_matches(['v', 'V']);
    let mut parts = clean.split('.').map(|p| {
        p.chars()
            .take_while(|c| c.is_ascii_digit())
            .collect::<String>()
            .parse::<u64>()
            .unwrap_or(0)
    });
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}
