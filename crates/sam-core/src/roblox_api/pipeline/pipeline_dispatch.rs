//! Single-shot HTTP request builder and header helpers for [`crate::roblox_api::pipeline::RobloxHttpPipeline`].
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-15): Host extract_roblox_error_detail and finalize_pipeline_response helpers to keep http_pipeline and challenge_session compact.
//! - 1.0.1 (2026-12-15): Automatically merge companion cookies and attach ECDSA P-256 `x-bound-auth-token` (`v1`) signatures computed over exact serialized body bytes for `*.roblox.com` requests.
//! - 1.0.0 (2026-12-15): Extract send_single_request and header_str from http_pipeline.rs to enforce strict single-responsibility module sizing.

use crate::error::{SamError, SamResult};
use crate::roblox_api::pipeline::types::{
    extract_non_secret_cookies, extract_rotated_roblosecurity,
};
use crate::roblox_api::pipeline::{
    AccountSessionContext, BOUND_AUTH_TOKEN_HEADER, BoundAuthTokenSigner, ChallengeReplayHeaders,
    CsrfTokenCache, PipelineRequest, PipelineResponse, PipelineSessionHooks, SessionCookieJar,
};
use serde::Deserialize;
use std::collections::HashMap;

/// Dispatches a single HTTP request over `client`, merging `.ROBLOSECURITY`, companion cookies,
/// per-session cookies, cached `x-csrf-token`, `x-bound-auth-token`, staged challenge headers,
/// and default Roblox web headers.
pub(crate) async fn send_single_request(
    client: &reqwest::Client,
    csrf_cache: &CsrfTokenCache,
    cookie_jar: &SessionCookieJar,
    request: &PipelineRequest,
    replay: Option<&ChallengeReplayHeaders>,
    fallback_ctx: Option<&AccountSessionContext>,
) -> SamResult<reqwest::Response> {
    let mut builder = client.request(request.method.clone(), &request.url);
    let mut cookie_parts: Vec<String> = Vec::new();
    if let Some(cookie) = &request.security_token {
        cookie_parts.push(format!(".ROBLOSECURITY={}", cookie.expose_secret()));
    }
    let append_cookie = |parts: &mut Vec<String>, candidate: &str| {
        let trimmed = candidate.trim();
        let Some(name) = trimmed.split('=').next().map(str::trim) else { return };
        if trimmed.is_empty() || name.eq_ignore_ascii_case(".ROBLOSECURITY") {
            return;
        }
        let exists = parts
            .iter()
            .any(|p| p.split('=').next().is_some_and(|n| n.trim().eq_ignore_ascii_case(name)));
        if !exists {
            parts.push(trimmed.to_owned());
        }
    };
    for extra in &request.extra_cookies {
        append_cookie(&mut cookie_parts, extra);
    }
    for pair in cookie_jar.to_pairs() {
        append_cookie(&mut cookie_parts, &pair);
    }
    if let Some(ctx) = fallback_ctx {
        for comp in &ctx.companion_cookies {
            append_cookie(&mut cookie_parts, comp);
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

    // Serialize body once so x-bound-auth-token SHA-256 matches exact transmitted bytes.
    let (content_type_opt, body_bytes): (Option<&str>, Vec<u8>) =
        if let Some((content_type, bytes)) = &request.raw_body {
            (Some(content_type.as_str()), bytes.clone())
        } else if let Some(json) = &request.json_body {
            let encoded = serde_json::to_vec(json).map_err(|err| {
                SamError::invalid_input(format!("Failed serializing JSON request body: {err}"))
            })?;
            (Some("application/json"), encoded)
        } else {
            (None, Vec::new())
        };

    let effective_hba = request
        .hba_private_key
        .as_ref()
        .or_else(|| fallback_ctx.and_then(|ctx| ctx.hba_private_key.as_ref()));
    if request.security_token.is_some()
        && let Some(hba_key) = effective_hba
        && !has_hdr(BOUND_AUTH_TOKEN_HEADER)
        && BoundAuthTokenSigner::should_sign_url(&request.url)
        && let Ok(bat) = BoundAuthTokenSigner::sign_request_with_pkcs8(
            hba_key,
            &request.url,
            &request.method,
            &body_bytes,
        )
    {
        builder = builder.header(BOUND_AUTH_TOKEN_HEADER, bat);
    }

    if let Some(ct) = content_type_opt {
        builder = builder
            .header(reqwest::header::CONTENT_TYPE, ct)
            .body(body_bytes);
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

/// Finalizes a `reqwest::Response` into [`PipelineResponse`], capturing passive cookie rotations.
pub(crate) async fn finalize_pipeline_response(
    resp: reqwest::Response,
    status: u16,
    request: &PipelineRequest,
    session_hooks: &PipelineSessionHooks,
    resolved_proxy_id: Option<String>,
) -> SamResult<PipelineResponse> {
    let rotated_security_token = extract_rotated_roblosecurity(resp.headers());
    let response_cookies = extract_non_secret_cookies(resp.headers());
    if let Some(ref fresh_cookie) = rotated_security_token {
        session_hooks.notify_cookie_rotated(request.account_id, fresh_cookie, &response_cookies);
    }
    let mut headers_map = HashMap::new();
    for (k, v) in resp.headers() {
        if let Ok(val) = v.to_str() {
            headers_map.insert(k.as_str().to_ascii_lowercase(), val.to_owned());
        }
    }
    let body = resp
        .text()
        .await
        .map_err(|err| SamError::network(format!("Failed reading Roblox response body: {err}")))?;
    Ok(PipelineResponse {
        status,
        headers: headers_map,
        body,
        rotated_security_token,
        response_cookies,
        resolved_proxy_id,
    })
}

#[derive(Debug, Deserialize)]
struct GenericRobloxErrorEnvelope {
    #[serde(default)]
    errors: Vec<GenericRobloxErrorItem>,
    #[serde(default)]
    message: String,
    #[serde(default)]
    error: String,
}

#[derive(Debug, Deserialize)]
struct GenericRobloxErrorItem {
    #[serde(default)]
    code: Option<i32>,
    #[serde(default)]
    message: String,
    #[serde(rename = "userFacingMessage", default)]
    user_facing_message: String,
}

/// Extracts a concise human-readable error detail (`code` + message) from any Roblox JSON error body.
pub fn extract_roblox_error_detail(body: &str) -> Option<String> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parsed = serde_json::from_str::<GenericRobloxErrorEnvelope>(trimmed).ok()?;
    if let Some(first) = parsed.errors.into_iter().next() {
        let msg = if !first.user_facing_message.trim().is_empty() {
            first.user_facing_message.trim().to_owned()
        } else if !first.message.trim().is_empty() {
            first.message.trim().to_owned()
        } else {
            String::new()
        };
        return match (first.code, msg.is_empty()) {
            (Some(code), false) => Some(format!("code {code}: {msg}")),
            (Some(code), true) => Some(format!("code {code}")),
            (None, false) => Some(msg),
            (None, true) => None,
        };
    }
    if !parsed.message.trim().is_empty() {
        return Some(parsed.message.trim().to_owned());
    }
    if !parsed.error.trim().is_empty() {
        return Some(parsed.error.trim().to_owned());
    }
    None
}
