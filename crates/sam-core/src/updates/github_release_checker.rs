//! Lightweight GitHub Releases update notice checker (`ETag` 304 + SemVer comparison).
//!
//! Designed for the one-time-per-version Update Popup (`Cancel` / `Update`), opening the official
//! GitHub Release URL so users download updates cleanly without risky self-modifying binaries.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-15): Initial GitHubReleaseChecker with ETag 304 caching and concise release summary extraction.

use crate::error::{SamError, SamResult};
use crate::updates::manifest_checker::is_newer_semver;
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// Default official GitHub Releases API endpoint for Strata Account Manager.
pub const DEFAULT_GITHUB_LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/Strata-Account-Manager/Strata-Account-Manager/releases/latest";

/// Default official GitHub Releases web page fallback URL.
pub const DEFAULT_GITHUB_RELEASES_PAGE: &str =
    "https://github.com/Strata-Account-Manager/Strata-Account-Manager/releases/latest";

/// Redaction-safe update notice returned to the frontend for the one-time-per-version popup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateNoticeDto {
    /// True when a strictly newer stable release exists on GitHub.
    pub update_available: bool,
    /// Installed application semantic version (e.g. `0.1.0`).
    pub current_version: String,
    /// Latest published GitHub release version (normalized without leading `v`).
    pub latest_version: String,
    /// Direct GitHub Release page URL opened when the user clicks `Update`.
    pub release_url: String,
    /// Short, user-friendly release notes excerpt (plain text, bounded length).
    pub summary: String,
    /// HTTP `ETag` value for conditional `If-None-Match` checks on subsequent polls.
    pub etag: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GitHubLatestReleasePayload {
    #[serde(default)]
    tag_name: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
}

/// Polls GitHub Releases with `If-None-Match` (`ETag`) and produces a lightweight [`UpdateNoticeDto`].
pub struct GitHubReleaseChecker {
    api_url: String,
    client: reqwest::Client,
}

impl GitHubReleaseChecker {
    /// Creates a new checker targeting `api_url` with bounded network timeout.
    pub fn new(api_url: impl Into<String>, timeout_ms: u64) -> SamResult<Self> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_millis(timeout_ms.clamp(1_500, 15_000)))
            .user_agent(format!("StrataAccountManager/{}", crate::CORE_VERSION))
            .build()
            .map_err(|err| SamError::network(format!("Failed building release checker client: {err}")))?;
        Ok(Self {
            api_url: api_url.into(),
            client,
        })
    }

    /// Checks whether a newer stable GitHub Release exists compared to `current_version`.
    pub async fn check(
        &self,
        current_version: &str,
        previous_etag: Option<&str>,
    ) -> SamResult<Option<UpdateNoticeDto>> {
        let mut req = self
            .client
            .get(&self.api_url)
            .header("Accept", "application/vnd.github+json");
        if let Some(etag) = previous_etag.map(str::trim).filter(|e| !e.is_empty()) {
            req = req.header("If-None-Match", etag);
        }

        let resp = req
            .send()
            .await
            .map_err(|err| SamError::network(format!("GitHub release check failed: {err}")))?;

        if resp.status() == reqwest::StatusCode::NOT_MODIFIED {
            return Ok(None);
        }
        if !resp.status().is_success() {
            return Err(SamError::network(format!(
                "GitHub releases endpoint returned HTTP {}",
                resp.status().as_u16()
            )));
        }

        let etag = resp
            .headers()
            .get("etag")
            .and_then(|v| v.to_str().ok())
            .map(ToOwned::to_owned);
        let payload: GitHubLatestReleasePayload = resp.json().await.map_err(|err| {
            SamError::network(format!("Invalid GitHub release JSON payload: {err}"))
        })?;

        if payload.draft || payload.prerelease || payload.tag_name.trim().is_empty() {
            return Ok(Some(UpdateNoticeDto {
                update_available: false,
                current_version: normalize_version(current_version),
                latest_version: normalize_version(current_version),
                release_url: DEFAULT_GITHUB_RELEASES_PAGE.to_owned(),
                summary: String::new(),
                etag,
            }));
        }

        let latest = normalize_version(&payload.tag_name);
        let current = normalize_version(current_version);
        let available = is_newer_semver(&latest, &current);
        let release_url = validate_github_release_url(&payload.html_url);
        let summary = summarize_release_notes(&payload.body);

        Ok(Some(UpdateNoticeDto {
            update_available: available,
            current_version: current,
            latest_version: latest,
            release_url,
            summary,
            etag,
        }))
    }
}

fn normalize_version(raw: &str) -> String {
    raw.trim().trim_start_matches(['v', 'V']).to_owned()
}

fn validate_github_release_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.starts_with("https://github.com/Strata-Account-Manager/") {
        trimmed.to_owned()
    } else {
        DEFAULT_GITHUB_RELEASES_PAGE.to_owned()
    }
}

fn summarize_release_notes(body: &str) -> String {
    let lines: Vec<&str> = body
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with("<!--"))
        .take(4)
        .collect();
    let joined = lines.join(" · ");
    if joined.chars().count() > 240 {
        let mut out: String = joined.chars().take(237).collect();
        out.push_str("...");
        out
    } else {
        joined
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[tokio::test]
    async fn detects_newer_github_release_and_honors_etag_304()
    -> Result<(), Box<dyn std::error::Error>> {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/releases/latest"))
            .and(header("If-None-Match", "\"v0.2.0\""))
            .respond_with(ResponseTemplate::new(304))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/releases/latest"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("ETag", "\"v0.2.0\"")
                    .set_body_json(serde_json::json!({
                        "tag_name": "v0.2.0",
                        "html_url": "https://github.com/Strata-Account-Manager/Strata-Account-Manager/releases/tag/v0.2.0",
                        "body": "## Highlights\n- Strata Liquid Glass 5-OS UI\n- 5-OS Deep Link Launcher",
                        "draft": false,
                        "prerelease": false
                    })),
            )
            .mount(&server)
            .await;

        let checker = GitHubReleaseChecker::new(format!("{}/releases/latest", server.uri()), 5_000)?;
        let first = checker.check("0.1.0", None).await?.ok_or("expected notice")?;
        assert!(first.update_available);
        assert_eq!(first.latest_version, "0.2.0");
        assert!(first.release_url.contains("/releases/tag/v0.2.0"));

        let cached = checker.check("0.1.0", first.etag.as_deref()).await?;
        assert!(cached.is_none());
        Ok(())
    }
}
