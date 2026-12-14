//! VIP server link parser, redirect resolver, and invite-privacy checker.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Initial VipServerLinkResolver handling classic query codes, share redirects, and invite privacy.

use crate::error::{SamError, SamResult};
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::{PipelineRequest, RobloxHttpPipeline};
use crate::security::SecretString;
use reqwest::Method;
use serde::{Deserialize, Serialize};
use url::Url;
use uuid::Uuid;

/// Parsed private/VIP server target ready for game launch URI construction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedVipServer {
    /// Extracted Roblox Place ID, if present in the URL or redirect target.
    pub place_id: Option<u64>,
    /// Extracted `privateServerLinkCode` parameter.
    pub private_server_link_code: Option<String>,
    /// Optional `accessCode` extracted from a direct VIP listing or redirect.
    pub access_code: Option<String>,
}

/// Account privacy setting for private server invitations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrivateServerInvitePrivacy {
    /// Roblox setting value (e.g., `"AllUsers"`, `"Friends"`, `"NoOne"`).
    #[serde(rename = "privateServerInvitePrivacy", default)]
    pub setting: String,
}

/// Resolves classic and shortened share VIP server links and verifies invite-privacy settings.
pub struct VipServerLinkResolver {
    accountsettings_base_url: String,
}

impl VipServerLinkResolver {
    /// Creates a resolver targeting `accountsettings_base_url`.
    pub fn new(accountsettings_base_url: impl Into<String>) -> Self {
        Self {
            accountsettings_base_url: accountsettings_base_url
                .into()
                .trim_end_matches('/')
                .to_owned(),
        }
    }

    /// Parses a VIP server URL directly without network calls when `privateServerLinkCode` or
    /// `accessCode` is already embedded in the link.
    pub fn parse_direct_url(raw_url: &str) -> SamResult<ResolvedVipServer> {
        let parsed = Url::parse(raw_url.trim())
            .map_err(|err| SamError::invalid_input(format!("Invalid VIP server URL: {err}")))?;

        let mut link_code = None;
        let mut access_code = None;
        let mut query_place_id = None;

        for (key, value) in parsed.query_pairs() {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                continue;
            }
            if key.eq_ignore_ascii_case("privateServerLinkCode") || key.eq_ignore_ascii_case("linkCode") {
                link_code = Some(trimmed.to_owned());
            } else if key.eq_ignore_ascii_case("accessCode") {
                access_code = Some(trimmed.to_owned());
            } else if key.eq_ignore_ascii_case("placeId") {
                query_place_id = trimmed.parse::<u64>().ok();
            }
        }

        let path_place_id = extract_place_id_from_path(parsed.path());
        let place_id = path_place_id.or(query_place_id);

        Ok(ResolvedVipServer {
            place_id,
            private_server_link_code: link_code,
            access_code,
        })
    }

    /// Resolves a VIP server link, following HTTP redirect `Location` headers when given a
    /// shortened `roblox.com/share?code=...&type=Server` URL.
    pub async fn resolve_url<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        raw_url: &str,
        account_id: Option<Uuid>,
        security_token: Option<SecretString>,
    ) -> SamResult<ResolvedVipServer> {
        let direct = Self::parse_direct_url(raw_url)?;
        if direct.private_server_link_code.is_some() || direct.access_code.is_some() {
            return Ok(direct);
        }

        let mut req = PipelineRequest::new(Method::GET, raw_url.trim());
        req.account_id = account_id;
        req.security_token = security_token;
        let resp = pipeline.execute(&req).await?;

        if let Some(location) = resp.headers.get("location") {
            let resolved = Self::parse_direct_url(location)?;
            if resolved.private_server_link_code.is_some() || resolved.access_code.is_some() {
                return Ok(resolved);
            }
        }

        // Also inspect HTML/JSON body fallback for embedded `privateServerLinkCode=` URLs.
        if let Some(idx) = resp.body.find("privateServerLinkCode=") {
            let tail = &resp.body[idx + "privateServerLinkCode=".len()..];
            let code: String = tail
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .collect();
            if !code.is_empty() {
                return Ok(ResolvedVipServer {
                    place_id: direct.place_id,
                    private_server_link_code: Some(code),
                    access_code: None,
                });
            }
        }

        Err(SamError::roblox_api(
            "Unable to extract privateServerLinkCode or accessCode from VIP link",
        ))
    }

    /// Checks whether the authenticated account allows private server invites.
    pub async fn fetch_invite_privacy<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        account_id: Option<Uuid>,
        security_token: SecretString,
    ) -> SamResult<PrivateServerInvitePrivacy> {
        let mut req = PipelineRequest::new(
            Method::GET,
            format!(
                "{}/v1/private-server-invite-privacy",
                self.accountsettings_base_url
            ),
        );
        req.account_id = account_id;
        req.security_token = Some(security_token);

        let resp = pipeline.execute(&req).await?;
        if resp.status != 200 {
            return Err(SamError::roblox_api(format!(
                "Failed to fetch private-server-invite-privacy (HTTP {})",
                resp.status
            )));
        }
        serde_json::from_str(&resp.body).map_err(|err| {
            SamError::roblox_api(format!("Invalid invite privacy JSON response: {err}"))
        })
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
                    exit_ip: "128.199.1.1".to_owned(),
                    country_code: "SG".to_owned(),
                    country_name: None,
                    provider: "mock".to_owned(),
                },
                used_one_time_override: false,
            })
        }
    }

    #[tokio::test]
    async fn parses_direct_vip_links_and_follows_share_redirects()
    -> Result<(), Box<dyn std::error::Error>> {
        let direct = VipServerLinkResolver::parse_direct_url(
            "https://www.roblox.com/games/2753915549/Blox-Fruits?privateServerLinkCode=998877665544",
        )?;
        assert_eq!(direct.place_id, Some(2_753_915_549));
        assert_eq!(
            direct.private_server_link_code.as_deref(),
            Some("998877665544")
        );

        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/share"))
            .respond_with(ResponseTemplate::new(200).set_body_string(
                r#"<html><meta content="https://www.roblox.com/games/2753915549?privateServerLinkCode=REDIRECTCODE77"/></html>"#,
            ))
            .mount(&server)
            .await;

        let pipeline = RobloxHttpPipeline::new(
            Arc::new(ProxyAssignmentResolver::new(
                ProxyRoutingPolicy::AllowDirectFallback,
            )),
            Arc::new(ReqwestTransportFactory::new(5_000)),
            Arc::new(AllowAll),
            server.uri(),
            server.uri(),
        );
        let resolver = VipServerLinkResolver::new(server.uri());
        let resolved = resolver
            .resolve_url(
                &pipeline,
                &format!("{}/share?code=abc123&type=Server", server.uri()),
                None,
                None,
            )
            .await?;
        assert_eq!(
            resolved.private_server_link_code.as_deref(),
            Some("REDIRECTCODE77")
        );
        Ok(())
    }
}
