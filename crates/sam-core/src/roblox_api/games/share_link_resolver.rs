//! Four-tier Roblox Join Link resolver supporting both VIP/Private Server links and Experience Invite links.
//!
//! Accepts a single pasted URL (no Place ID or Universe ID required from the user) and resolves:
//! 1. Classic direct VIP URLs (`roblox.com/games/<placeId>/...?privateServerLinkCode=...`)
//! 2. Shortened redirects (`ro.blox.com/...`) via `Location` / `af_dp` extraction
//! 3. Official Share Links API (`POST /sharelinks/v1/resolve-link`) for `Server`, `ExperienceInvite`, and `ExperienceDetails`
//! 4. Native share deep-link fallback (`roblox://navigation/share_links?code=...&type=...`)
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-15): Compact helper payload parsing to keep production code well below the 300-line ceiling.
//! - 1.0.1 (2026-12-15): Collapse nested `af_dp` let-chain for strict Clippy cleanliness.
//! - 1.0.0 (2026-12-15): Initial ShareLinkResolver wired through RobloxHttpPipeline with full VIP & ExperienceInvite extraction.

use crate::error::{SamError, SamResult};
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::{PipelineRequest, RobloxHttpPipeline};
use crate::security::SecretString;
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;
use uuid::Uuid;

/// Classification of a resolved single-field Roblox join link.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JoinLinkKind {
    /// VIP / Private Server link (`privateServerLinkCode`, `accessCode`, or `type=Server`).
    VipPrivateServer,
    /// Server / Experience Invite link (`type=ExperienceInvite`, yielding `place_id` + `instance_id`).
    ExperienceInvite,
    /// General experience share link (`type=ExperienceDetails`, yielding `place_id`).
    ExperienceDetails,
}

/// Complete launch metadata resolved from a single user-pasted Roblox link.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedJoinLink {
    /// Detected link category.
    pub kind: JoinLinkKind,
    /// Resolved numeric Place ID when available.
    pub place_id: Option<u64>,
    /// Resolved server Instance / Job ID for Experience Invite links.
    pub instance_id: Option<String>,
    /// Extracted `privateServerLinkCode` / `linkCode` for VIP server launches.
    pub private_server_link_code: Option<String>,
    /// Extracted `accessCode` UUID for VIP server launches.
    pub access_code: Option<String>,
    /// Share link `code` (`linkId`) if the input was a `/share?code=...` URL.
    pub share_code: Option<String>,
    /// Share link `type` (`Server`, `ExperienceInvite`, `ExperienceDetails`).
    pub share_type: Option<String>,
    /// Native share deep link fallback (`roblox://navigation/share_links?code=...&type=...`).
    pub share_deep_link_fallback: Option<String>,
}

/// Resolves classic VIP URLs, `/share?code=...` VIP & Invite URLs, and `ro.blox.com` short links.
pub struct ShareLinkResolver {
    apis_base_url: String,
}

impl ShareLinkResolver {
    /// Creates a resolver targeting `apis_base_url` (e.g. `https://apis.roblox.com`).
    pub fn new(apis_base_url: impl Into<String>) -> Self {
        Self {
            apis_base_url: apis_base_url.into().trim_end_matches('/').to_owned(),
        }
    }

    /// Parses classic VIP URLs or extracts `(code, type)` from a share URL without network calls.
    pub fn parse_local(raw_url: &str) -> SamResult<ResolvedJoinLink> {
        let parsed = Url::parse(raw_url.trim())
            .map_err(|err| SamError::invalid_input(format!("Invalid Roblox join URL: {err}")))?;

        let mut link_code = None;
        let mut access_code = None;
        let mut query_place_id = None;
        let mut instance_id = None;
        let mut share_code = None;
        let mut share_type = None;

        for (k, v) in parsed.query_pairs() {
            let val = v.trim();
            if val.is_empty() {
                continue;
            }
            if k.eq_ignore_ascii_case("privateServerLinkCode") || k.eq_ignore_ascii_case("linkCode") {
                link_code = Some(val.to_owned());
            } else if k.eq_ignore_ascii_case("accessCode") {
                access_code = Some(val.to_owned());
            } else if k.eq_ignore_ascii_case("placeId") {
                query_place_id = val.parse::<u64>().ok();
            } else if k.eq_ignore_ascii_case("gameInstanceId") || k.eq_ignore_ascii_case("instanceId") {
                instance_id = Some(val.to_owned());
            } else if k.eq_ignore_ascii_case("code") || k.eq_ignore_ascii_case("linkId") {
                share_code = Some(val.to_owned());
            } else if k.eq_ignore_ascii_case("type") || k.eq_ignore_ascii_case("linkType") {
                share_type = Some(val.to_owned());
            } else if (k.eq_ignore_ascii_case("af_dp") || k.eq_ignore_ascii_case("af_web_dp"))
                && let Ok(nested) = Self::parse_local(val)
                && (nested.place_id.is_some()
                    || nested.private_server_link_code.is_some()
                    || nested.share_code.is_some())
            {
                return Ok(nested);
            }
        }

        let place_id = extract_place_id_from_path(parsed.path()).or(query_place_id);
        let normalized_type = share_type.as_deref().map(normalize_share_type);
        let kind = if matches!(normalized_type.as_deref(), Some("ExperienceInvite")) || instance_id.is_some() {
            JoinLinkKind::ExperienceInvite
        } else if matches!(normalized_type.as_deref(), Some("ExperienceDetails")) {
            JoinLinkKind::ExperienceDetails
        } else {
            JoinLinkKind::VipPrivateServer
        };

        let share_deep_link_fallback = share_code.as_deref().map(|code| {
            let ty = normalized_type.as_deref().unwrap_or("Server");
            format!("roblox://navigation/share_links?code={code}&type={ty}")
        });

        Ok(ResolvedJoinLink {
            kind,
            place_id,
            instance_id,
            private_server_link_code: link_code,
            access_code,
            share_code,
            share_type: normalized_type,
            share_deep_link_fallback,
        })
    }

    /// Resolves any VIP Server or Experience Invite link through the 4-tier pipeline.
    pub async fn resolve<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        raw_url: &str,
        account_id: Option<Uuid>,
        security_token: Option<SecretString>,
    ) -> SamResult<ResolvedJoinLink> {
        let mut local = Self::parse_local(raw_url)?;
        if local.place_id.is_some()
            && (local.private_server_link_code.is_some()
                || local.access_code.is_some()
                || local.instance_id.is_some())
        {
            return Ok(local);
        }

        // Tier 2: Short link redirect inspection (`ro.blox.com` or wrapper URLs without `code`).
        if local.share_code.is_none() && local.private_server_link_code.is_none() {
            let mut get_req = PipelineRequest::new(Method::GET, raw_url.trim());
            get_req.account_id = account_id;
            get_req.security_token = security_token.clone();
            if let Ok(resp) = pipeline.execute(&get_req).await {
                if let Some(loc) = resp.headers.get("location")
                    && let Ok(redirected) = Self::parse_local(loc)
                {
                    local = redirected;
                } else if let Some(found) = extract_embedded_link(&resp.body)
                    && let Ok(parsed) = Self::parse_local(&found)
                {
                    local = parsed;
                }
            }
        }

        if local.place_id.is_some()
            && (local.private_server_link_code.is_some()
                || local.access_code.is_some()
                || local.instance_id.is_some())
        {
            return Ok(local);
        }

        // Tier 3: Official `POST /sharelinks/v1/resolve-link` API call.
        if let Some(code) = local.share_code.clone() {
            let link_type = local
                .share_type
                .clone()
                .unwrap_or_else(|| "Server".to_owned());
            let mut req = PipelineRequest::new(
                Method::POST,
                format!("{}/sharelinks/v1/resolve-link", self.apis_base_url),
            );
            req.account_id = account_id;
            req.security_token = security_token;
            req.json_body = Some(serde_json::json!({
                "linkId": code,
                "linkType": link_type,
            }));

            if let Ok(resp) = pipeline.execute(&req).await
                && resp.status == 200
                && let Ok(json) = serde_json::from_str::<Value>(&resp.body)
            {
                apply_sharelinks_api_payload(&mut local, &json);
                return Ok(local);
            }

            // Tier 4: Preserve resilient native `roblox://navigation/share_links` fallback.
            if local.share_deep_link_fallback.is_some() {
                return Ok(local);
            }
        }

        if local.place_id.is_some()
            || local.private_server_link_code.is_some()
            || local.access_code.is_some()
        {
            return Ok(local);
        }

        Err(SamError::roblox_api(
            "Unable to resolve VIP server or experience invite link; check the URL and try again",
        ))
    }
}

fn apply_sharelinks_api_payload(target: &mut ResolvedJoinLink, root: &Value) {
    if let Some(ps) = root.get("privateServerInviteData").filter(|v| !v.is_null()) {
        target.kind = JoinLinkKind::VipPrivateServer;
        if let Some(pid) = ps.get("placeId").and_then(Value::as_u64) { target.place_id = Some(pid); }
        if let Some(lc) = ps.get("linkCode").or_else(|| ps.get("privateServerLinkCode")).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
            target.private_server_link_code = Some(lc.to_owned());
        }
        if let Some(ac) = ps.get("accessCode").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
            target.access_code = Some(ac.to_owned());
        }
    }
    if let Some(inv) = root.get("experienceInviteData").filter(|v| !v.is_null()) {
        target.kind = JoinLinkKind::ExperienceInvite;
        if let Some(pid) = inv.get("placeId").and_then(Value::as_u64) { target.place_id = Some(pid); }
        if let Some(inst) = inv.get("instanceId").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
            target.instance_id = Some(inst.to_owned());
        }
    }
    if let Some(det) = root.get("experienceDetailsData").filter(|v| !v.is_null()) {
        target.kind = JoinLinkKind::ExperienceDetails;
        if let Some(pid) = det.get("placeId").or_else(|| det.get("rootPlaceId")).and_then(Value::as_u64) {
            target.place_id = Some(pid);
        }
    }
}

fn normalize_share_type(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "experienceinvite" | "invite" => "ExperienceInvite".to_owned(),
        "experiencedetails" | "experience" => "ExperienceDetails".to_owned(),
        _ => "Server".to_owned(),
    }
}

fn extract_place_id_from_path(path: &str) -> Option<u64> {
    let mut segments = path.split('/').filter(|s| !s.is_empty());
    while let Some(seg) = segments.next() {
        if seg.eq_ignore_ascii_case("games") {
            return segments.next().and_then(|id| id.parse::<u64>().ok());
        }
    }
    None
}

fn extract_embedded_link(body: &str) -> Option<String> {
    for needle in [
        "https://www.roblox.com/games/",
        "https://www.roblox.com/share?",
        "roblox://navigation/share_links?",
    ] {
        if let Some(idx) = body.find(needle) {
            let tail = &body[idx..];
            let end = tail
                .find(|c: char| matches!(c, '"' | '\'' | '<' | '>' | ' ' | '\r' | '\n'))
                .unwrap_or(tail.len());
            if end > needle.len() {
                return Some(tail[..end].to_owned());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proxy::{ProxyAssignmentResolver, ProxyRoutingPolicy, ReqwestTransportFactory};
    use crate::region::{
        ContinueAnywayOnceToken, GeoIpObservation, LoginTouchpoint, ProbeTransport, RegionVerdict,
    };
    use std::sync::Arc;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    struct AllowAll;
    impl RegionLoginGate for AllowAll {
        async fn evaluate_before_login(
            &self,
            _t: LoginTouchpoint,
            _tr: &ProbeTransport,
            _ov: Option<&ContinueAnywayOnceToken>,
        ) -> SamResult<RegionVerdict> {
            Ok(RegionVerdict::Allowed {
                observation: GeoIpObservation {
                    exit_ip: "1.1.1.1".to_owned(),
                    country_code: "NL".to_owned(),
                    country_name: None,
                    provider: "mock".to_owned(),
                },
                used_one_time_override: false,
            })
        }
    }

    #[tokio::test]
    async fn resolves_share_vip_and_experience_invite_links_via_api()
    -> Result<(), Box<dyn std::error::Error>> {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/sharelinks/v1/resolve-link"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "experienceInviteData": {
                    "placeId": 2753915549u64,
                    "instanceId": "job-invite-991"
                }
            })))
            .mount(&server)
            .await;

        let pipe = RobloxHttpPipeline::new(
            Arc::new(ProxyAssignmentResolver::new(ProxyRoutingPolicy::AllowDirectFallback)),
            Arc::new(ReqwestTransportFactory::new(5_000)),
            Arc::new(AllowAll),
            server.uri(),
            server.uri(),
        );
        let resolver = ShareLinkResolver::new(server.uri());
        let resolved = resolver
            .resolve(
                &pipe,
                "https://www.roblox.com/share?code=9f4a21bc78104e2399ab45102cd81ef4&type=ExperienceInvite",
                None,
                None,
            )
            .await?;
        assert_eq!(resolved.kind, JoinLinkKind::ExperienceInvite);
        assert_eq!(resolved.place_id, Some(2753915549));
        assert_eq!(resolved.instance_id.as_deref(), Some("job-invite-991"));
        assert!(
            resolved
                .share_deep_link_fallback
                .as_deref()
                .is_some_and(|u| u.starts_with("roblox://navigation/share_links?code=9f4a21bc"))
        );
        Ok(())
    }
}
