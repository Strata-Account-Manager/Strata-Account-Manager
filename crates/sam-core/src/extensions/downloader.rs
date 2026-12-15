//! Async CRX downloader for Chrome Web Store IDs and direct `.crx` URLs with magic-byte validation.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-16): Initial ExtensionCrxDownloader using ReqwestTransportFactory, 3-step backoff retries, Cr24 validation, and atomic writes.

use crate::error::{SamError, SamResult};
use crate::proxy::{ReqwestTransportFactory, ResolvedTransport};
use reqwest::header::{HeaderMap, HeaderValue, REFERER};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;
use url::Url;

const DEFAULT_STORE_CRX_TEMPLATE: &str = "https://clients2.google.com/service/update2/crx?response=redirect&prodversion=2147483647&acceptformat=crx2,crx3&x=id%3D{ext_id}%26installsource%3Dondemand%26uc";
const MAX_DOWNLOAD_RETRIES: usize = 3;
const DEFAULT_RETRY_BACKOFF_MS: [u64; 3] = [1_000, 2_000, 3_000];
const MAX_CRX_BYTES: usize = 128 * 1024 * 1024;

/// Downloads `.crx` extension packages from Chrome Web Store or direct URLs via SAM's shared HTTP factory.
pub struct ExtensionCrxDownloader {
    store_url_template: String,
    retry_backoff_ms: [u64; 3],
}

impl Default for ExtensionCrxDownloader {
    fn default() -> Self {
        Self::new()
    }
}

impl ExtensionCrxDownloader {
    /// Creates a downloader configured with Chrome Web Store's update2 endpoint.
    pub fn new() -> Self {
        Self {
            store_url_template: DEFAULT_STORE_CRX_TEMPLATE.to_owned(),
            retry_backoff_ms: DEFAULT_RETRY_BACKOFF_MS,
        }
    }

    /// Overrides the store URL template and retry backoff delays (useful for local mock tests).
    pub fn with_store_template(mut self, template: impl Into<String>, retry_backoff_ms: [u64; 3]) -> Self {
        self.store_url_template = template.into();
        self.retry_backoff_ms = retry_backoff_ms;
        self
    }

    /// Computes the deterministic target path in `downloaded_dir` for a Chrome Web Store ID.
    pub fn store_target_path(downloaded_dir: &Path, extension_id: &str) -> PathBuf {
        downloaded_dir.join(format!("{}.crx", extension_id.to_ascii_lowercase()))
    }

    /// Computes a collision-safe target path in `downloaded_dir` for a direct `.crx` URL.
    pub fn direct_target_path(downloaded_dir: &Path, direct_url: &str) -> PathBuf {
        let base_name = Url::parse(direct_url)
            .ok()
            .and_then(|u| u.path_segments().and_then(|mut segs| segs.next_back().map(ToOwned::to_owned)))
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "extension.crx".to_owned());
        let stem = Path::new(&base_name)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("extension")
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
            .take(36)
            .collect::<String>();
        let clean_stem = if stem.is_empty() { "extension".to_owned() } else { stem };
        let digest = blake3::hash(direct_url.as_bytes()).to_hex();
        let short_hash = &digest.as_str()[..10];
        downloaded_dir.join(format!("{clean_stem}_{short_hash}.crx"))
    }

    /// Downloads a Chrome Web Store extension by 32-character ID into `downloaded_dir`, validating `Cr24` magic bytes.
    pub async fn download_store_crx(
        &self,
        transport_factory: &ReqwestTransportFactory,
        extension_id: &str,
        downloaded_dir: &Path,
    ) -> SamResult<PathBuf> {
        let clean_id = extension_id.trim().to_ascii_lowercase();
        if clean_id.len() != 32 || !clean_id.chars().all(|c| ('a'..='p').contains(&c)) {
            return Err(SamError::invalid_input(format!(
                "Invalid 32-character Chrome extension ID: '{extension_id}'"
            )));
        }
        let url = self.store_url_template.replace("{ext_id}", &clean_id);
        let dest = Self::store_target_path(downloaded_dir, &clean_id);
        let bytes = self.fetch_with_retry(transport_factory, &url, true).await?;
        write_atomic(&dest, &bytes)?;
        Ok(dest)
    }

    /// Downloads a `.crx` package from a direct HTTP(S) URL into `downloaded_dir`.
    pub async fn download_direct_crx(
        &self,
        transport_factory: &ReqwestTransportFactory,
        direct_url: &str,
        downloaded_dir: &Path,
    ) -> SamResult<PathBuf> {
        let parsed = Url::parse(direct_url)
            .map_err(|err| SamError::invalid_input(format!("Invalid direct .crx URL: {err}")))?;
        if !matches!(parsed.scheme(), "http" | "https") {
            return Err(SamError::invalid_input("Direct extension URL must use http or https"));
        }
        let dest = Self::direct_target_path(downloaded_dir, direct_url);
        let bytes = self.fetch_with_retry(transport_factory, direct_url, false).await?;
        write_atomic(&dest, &bytes)?;
        Ok(dest)
    }

    async fn fetch_with_retry(
        &self,
        transport_factory: &ReqwestTransportFactory,
        url: &str,
        strict_cr24_only: bool,
    ) -> SamResult<Vec<u8>> {
        let client = transport_factory.client_for(&ResolvedTransport::Direct)?;
        let mut headers = HeaderMap::new();
        headers.insert(REFERER, HeaderValue::from_static("https://chrome.google.com"));

        let mut last_err = String::from("Unknown download error");
        for attempt in 0..MAX_DOWNLOAD_RETRIES {
            match client.get(url).headers(headers.clone()).send().await {
                Ok(resp) => {
                    let status = resp.status();
                    if !status.is_success() {
                        last_err = format!("HTTP {} from extension endpoint", status.as_u16());
                        if status.as_u16() == 404 || status.as_u16() == 400 {
                            return Err(SamError::network(format!(
                                "Extension download failed ({last_err})"
                            )));
                        }
                    } else {
                        match resp.bytes().await {
                            Ok(body) => {
                                if body.len() > MAX_CRX_BYTES {
                                    return Err(SamError::invalid_input(
                                        "Downloaded extension exceeds 128 MiB safety cap",
                                    ));
                                }
                                validate_downloaded_magic(&body, strict_cr24_only)?;
                                return Ok(body.to_vec());
                            }
                            Err(err) => {
                                last_err = format!("Failed reading response body: {err}");
                            }
                        }
                    }
                }
                Err(err) => {
                    last_err = format!("Transport error: {err}");
                }
            }
            if attempt + 1 < MAX_DOWNLOAD_RETRIES {
                tokio::time::sleep(Duration::from_millis(self.retry_backoff_ms[attempt])).await;
            }
        }
        Err(SamError::network(format!(
            "Failed downloading extension after {MAX_DOWNLOAD_RETRIES} attempts: {last_err}"
        )))
    }
}

fn validate_downloaded_magic(bytes: &[u8], strict_cr24_only: bool) -> SamResult<()> {
    let is_crx = bytes.len() >= 4 && &bytes[..4] == b"Cr24";
    let is_zip = bytes.len() >= 4 && &bytes[..4] == b"PK\x03\x04";
    if is_crx || (!strict_cr24_only && is_zip) {
        return Ok(());
    }
    let preview: String = String::from_utf8_lossy(&bytes[..bytes.len().min(120)])
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    Err(SamError::invalid_input(format!(
        "Downloaded payload is not a valid Cr24 extension package (received: '{preview}')"
    )))
}

fn write_atomic(dest: &Path, bytes: &[u8]) -> SamResult<()> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = dest.with_extension("crx.tmp");
    fs::write(&tmp, bytes)?;
    if dest.exists() {
        let _ = fs::remove_file(dest);
    }
    fs::rename(&tmp, dest)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[tokio::test]
    async fn validates_cr24_magic_and_rejects_html_error_pages() -> Result<(), Box<dyn std::error::Error>> {
        let server = MockServer::start().await;
        let mut valid_crx = b"Cr24".to_vec();
        valid_crx.extend_from_slice(&3u32.to_le_bytes());
        valid_crx.extend_from_slice(&0u32.to_le_bytes());
        valid_crx.extend_from_slice(b"PK\x03\x04dummy");

        Mock::given(method("GET"))
            .and(path("/ok/cfhdojbkjhnklbpkdaibdccddilifddb"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(valid_crx.clone()))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/bad/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"))
            .respond_with(ResponseTemplate::new(200).set_body_string("<html>Not Found</html>"))
            .mount(&server)
            .await;

        let factory = ReqwestTransportFactory::new(5_000);
        factory.set_respect_system_proxy(false);
        let dir = tempdir()?;

        let dl_ok = ExtensionCrxDownloader::new()
            .with_store_template(format!("{}/ok/{{ext_id}}", server.uri()), [10, 10, 10]);
        let saved = dl_ok
            .download_store_crx(&factory, "cfhdojbkjhnklbpkdaibdccddilifddb", dir.path())
            .await?;
        assert!(saved.is_file());
        assert_eq!(fs::read(&saved)?, valid_crx);

        let dl_bad = ExtensionCrxDownloader::new()
            .with_store_template(format!("{}/bad/{{ext_id}}", server.uri()), [10, 10, 10]);
        let err = dl_bad
            .download_store_crx(&factory, "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", dir.path())
            .await;
        assert!(err.is_err());
        assert!(!dir.path().join("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.crx").exists());
        Ok(())
    }
}
