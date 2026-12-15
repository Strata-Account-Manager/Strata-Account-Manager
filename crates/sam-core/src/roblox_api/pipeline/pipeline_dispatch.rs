//! Single-shot HTTP request builder and header helpers for [`crate::roblox_api::pipeline::RobloxHttpPipeline`].
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-15): Extract send_single_request and header_str from http_pipeline.rs to enforce strict single-responsibility module sizing.

use crate::error::{SamError, SamResult};
use crate::roblox_api::pipeline::{
    ChallengeReplayHeaders, CsrfTokenCache, PipelineRequest, SessionCookieJar,
};

/// Dispatches a single HTTP request over `client`, merging `.ROBLOSECURITY`, per-session
/// cookies, cached `x-csrf-token`, staged challenge headers, and default Roblox web headers.
pub(crate) async fn send_single_request(
    client: &reqwest::Client,
    csrf_cache: &CsrfTokenCache,
    cookie_jar: &SessionCookieJar,
    request: &PipelineRequest,
    replay: Option<&ChallengeReplayHeaders>,
) -> SamResult<reqwest::Response> {
    let mut builder = client.request(request.method.clone(), &request.url);
    let mut cookie_parts: Vec<String> = Vec::new();
    if let Some(cookie) = &request.security_token {
        cookie_parts.push(format!(".ROBLOSECURITY={}", cookie.expose_secret()));
    }
    for pair in cookie_jar.to_pairs() {
        let name = pair.split('=').next().unwrap_or("");
        let overridden = request
            .extra_cookies
            .iter()
            .any(|ex| ex.split('=').next().is_some_and(|en| en.eq_ignore_ascii_case(name)));
        if !overridden {
            cookie_parts.push(pair);
        }
    }
    for extra in &request.extra_cookies {
        if !extra.trim().is_empty() {
            cookie_parts.push(extra.trim().to_owned());
        }
    }
    if !cookie_parts.is_empty() {
        builder = builder.header(reqwest::header::COOKIE, cookie_parts.join("; "));
    }
    if let Some(csrf) = csrf_cache.get(request.account_id) {
        builder = builder.header("x-csrf-token", csrf);
    }
    if let Some(headers) = replay {
        builder = builder
            .header("rblx-challenge-id", &headers.challenge_id)
            .header("rblx-challenge-type", &headers.challenge_type)
            .header("rblx-challenge-metadata", &headers.challenge_metadata_b64);
    }

    let has_hdr = |key: &str| {
        request
            .extra_headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case(key))
    };
    if !has_hdr("accept") {
        builder = builder.header(reqwest::header::ACCEPT, "application/json, text/plain, */*");
    }
    if request.method != reqwest::Method::GET
        && request.method != reqwest::Method::HEAD
        && request.url.contains(".roblox.com")
    {
        if !has_hdr("origin") {
            builder = builder.header(reqwest::header::ORIGIN, "https://www.roblox.com");
        }
        if !has_hdr("referer") {
            builder = builder.header(reqwest::header::REFERER, "https://www.roblox.com/");
        }
    }
    for (name, value) in &request.extra_headers {
        builder = builder.header(name.as_str(), value.as_str());
    }
    if let Some((content_type, bytes)) = &request.raw_body {
        builder = builder
            .header(reqwest::header::CONTENT_TYPE, content_type.as_str())
            .body(bytes.clone());
    } else if let Some(json) = &request.json_body {
        builder = builder.json(json);
    }

    builder
        .send()
        .await
        .map_err(|err| SamError::network(format!("Roblox HTTP request failed: {err}")))
}

/// Reads an ASCII/UTF-8 header string from a `reqwest::header::HeaderMap`.
pub(crate) fn header_str(headers: &reqwest::header::HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned)
}
