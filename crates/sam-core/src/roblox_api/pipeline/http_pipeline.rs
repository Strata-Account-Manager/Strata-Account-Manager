//! Single choke-point Roblox HTTP pipeline enforcing proxy routing, region gate, CSRF, and 2FA replay.
//!
//! @version 1.0.5
//! Changelog:
//! - 1.0.5 (2026-12-15): Maintain per-account SessionCookieJar, pin dedicated LiveChallengeSession (keep-alive client + 403 cookies + CSRF) across interactive 2FA verification and replay, and supply default Origin/Referer/Accept headers on mutating Roblox requests.
//! - 1.0.4 (2026-12-14): Store last InteractiveChallengeSignal and support staged one-shot ChallengeReplayHeaders per account for global interactive 2FA replay, plus forward extra_cookies / capture non-secret response_cookies.
//! - 1.0.3 (2026-12-14): Reset CSRF retry budget after challenge resolution and add execute_bytes for binary downloads through ProxyRouter.
//! - 1.0.2 (2026-12-13): Support raw binary/multipart bodies in PipelineRequest::raw_body.
//! - 1.0.1 (2026-12-13): Extract PipelineRequest, PipelineResponse, and cookie extractor into pipeline/types.rs.
//! - 1.0.0 (2026-12-13): Initial RobloxHttpPipeline with proxy enforcement, region gate, CSRF retry, 2FA replay, and cookie capture.

use crate::error::{ErrorCode, SamError, SamResult};
use crate::proxy::{ProxyRouter, ReqwestTransportFactory};
use crate::region::{RegionLoginGate, RegionVerdict};
use crate::roblox_api::pipeline::types::{extract_non_secret_cookies, extract_rotated_roblosecurity};
use crate::roblox_api::pipeline::{
    ChallengeEnvelopeParser, ChallengeReplayHeaders, ChallengeResolution, CsrfTokenCache,
    InteractiveChallengeSignal, LiveChallengeSession, MAX_CHALLENGE_ATTEMPTS, PipelineRequest,
    PipelineResponse, RateLimitBackoffPolicy, SessionCookieJar, TwoStepAutoSolver,
};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use uuid::Uuid;

/// Unified HTTP execution pipeline enforcing proxy routing, region checks, CSRF, and 2FA replay.
pub struct RobloxHttpPipeline<R: RegionLoginGate> {
    proxy_router: Arc<dyn ProxyRouter>,
    transport_factory: Arc<ReqwestTransportFactory>,
    region_gate: Arc<R>,
    csrf_cache: Arc<CsrfTokenCache>,
    rate_limit: RateLimitBackoffPolicy,
    two_step_solver: TwoStepAutoSolver,
    last_interactive_challenges: RwLock<HashMap<Uuid, InteractiveChallengeSignal>>,
    last_challenge_sessions: RwLock<HashMap<Uuid, Arc<LiveChallengeSession>>>,
    staged_replay_headers: RwLock<HashMap<Uuid, ChallengeReplayHeaders>>,
    staged_challenge_sessions: RwLock<HashMap<Uuid, Arc<LiveChallengeSession>>>,
    account_cookie_jars: RwLock<HashMap<Uuid, Arc<SessionCookieJar>>>,
}

impl<R: RegionLoginGate> RobloxHttpPipeline<R> {
    /// Creates a pipeline wired to a [`ProxyRouter`], [`ReqwestTransportFactory`], and [`RegionLoginGate`].
    pub fn new(
        proxy_router: Arc<dyn ProxyRouter>,
        transport_factory: Arc<ReqwestTransportFactory>,
        region_gate: Arc<R>,
        twostep_base_url: impl Into<String>,
        apis_base_url: impl Into<String>,
    ) -> Self {
        Self {
            proxy_router,
            transport_factory,
            region_gate,
            csrf_cache: Arc::new(CsrfTokenCache::new()),
            rate_limit: RateLimitBackoffPolicy::default(),
            two_step_solver: TwoStepAutoSolver::new(twostep_base_url, apis_base_url),
            last_interactive_challenges: RwLock::new(HashMap::new()),
            last_challenge_sessions: RwLock::new(HashMap::new()),
            staged_replay_headers: RwLock::new(HashMap::new()),
            staged_challenge_sessions: RwLock::new(HashMap::new()),
            account_cookie_jars: RwLock::new(HashMap::new()),
        }
    }

    /// Stages one-shot challenge continuation headers for the next request of `account_id`.
    pub fn stage_replay_headers(&self, account_id: Uuid, headers: ChallengeReplayHeaders) {
        if let Ok(mut map) = self.staged_replay_headers.write() { map.insert(account_id, headers); }
    }

    /// Stages a pinned [`LiveChallengeSession`] so the immediate tool replay reuses the exact
    /// same keep-alive connection and session cookies used during 2FA verification.
    pub fn stage_challenge_session(&self, account_id: Uuid, session: Arc<LiveChallengeSession>) {
        if let Ok(mut map) = self.staged_challenge_sessions.write() {
            map.insert(account_id, session);
        }
    }

    /// Pops the latest interactive challenge signal recorded for `account_id`, if any.
    pub fn take_last_interactive_challenge(&self, account_id: Option<Uuid>) -> Option<InteractiveChallengeSignal> {
        let key = account_id.unwrap_or_else(Uuid::nil);
        self.last_interactive_challenges.write().ok().and_then(|mut map| map.remove(&key))
    }

    /// Pops the live persistent HTTP challenge session captured for `account_id`, if any.
    pub fn take_last_challenge_session(&self, account_id: Option<Uuid>) -> Option<Arc<LiveChallengeSession>> {
        let key = account_id.unwrap_or_else(Uuid::nil);
        self.last_challenge_sessions.write().ok().and_then(|mut map| map.remove(&key))
    }

    fn take_staged_replay(&self, account_id: Option<Uuid>) -> Option<ChallengeReplayHeaders> {
        let key = account_id?;
        self.staged_replay_headers.write().ok().and_then(|mut map| map.remove(&key))
    }

    fn take_staged_session(&self, account_id: Option<Uuid>) -> Option<Arc<LiveChallengeSession>> {
        let key = account_id?;
        self.staged_challenge_sessions.write().ok().and_then(|mut map| map.remove(&key))
    }

    fn cookie_jar_for(&self, account_id: Option<Uuid>) -> Arc<SessionCookieJar> {
        let key = account_id.unwrap_or_else(Uuid::nil);
        if let Ok(map) = self.account_cookie_jars.read()
            && let Some(jar) = map.get(&key)
        {
            return Arc::clone(jar);
        }
        let fresh = Arc::new(SessionCookieJar::new());
        if let Ok(mut map) = self.account_cookie_jars.write() {
            map.insert(key, Arc::clone(&fresh));
        }
        fresh
    }

    fn record_interactive_challenge(
        &self,
        account_id: Option<Uuid>,
        signal: InteractiveChallengeSignal,
        session: Arc<LiveChallengeSession>,
    ) {
        let key = account_id.unwrap_or_else(Uuid::nil);
        if let Ok(mut map) = self.last_interactive_challenges.write() { map.insert(key, signal); }
        if let Ok(mut map) = self.last_challenge_sessions.write() { map.insert(key, session); }
    }

    /// Overrides the HTTP 429 retry/backoff policy (useful for tuning or fast tests).
    pub fn with_rate_limit(mut self, policy: RateLimitBackoffPolicy) -> Self {
        self.rate_limit = policy;
        self
    }

    /// Returns a shared handle to the per-account CSRF token cache.
    pub fn csrf_cache(&self) -> Arc<CsrfTokenCache> {
        Arc::clone(&self.csrf_cache)
    }

    /// Executes `request` through the resolved proxy, evaluating region guard, CSRF, and 2FA replay.
    pub async fn execute(&self, request: &PipelineRequest) -> SamResult<PipelineResponse> {
        let transport = self.proxy_router.resolve_for_account(request.account_id)?;
        let resolved_proxy_id = transport.proxy_id().map(str::to_owned);

        if let Some(touchpoint) = request.login_touchpoint {
            let probe_transport = transport.to_probe_transport();
            let verdict = self
                .region_gate
                .evaluate_before_login(
                    touchpoint,
                    &probe_transport,
                    request.vietnam_override.as_ref(),
                )
                .await?;
            if let RegionVerdict::VietnamWarning(advisory) = verdict {
                return Err(SamError::new(
                    ErrorCode::VietnamRegionBlocked,
                    format!("{}: {}", advisory.title, advisory.body),
                ));
            }
        }

        if let Some(staged) = self.take_staged_session(request.account_id) {
            return self.execute_on_session(&staged, request).await;
        }

        let client = self.transport_factory.client_for(&transport)?;
        let jar = self.cookie_jar_for(request.account_id);
        if let Some(pid) = resolved_proxy_id.as_deref() { self.proxy_router.acquire_lease(pid); }
        let result = self
            .execute_with_client(&client, &jar, Some(&transport), request, resolved_proxy_id.clone())
            .await;
        if let Some(pid) = resolved_proxy_id.as_deref() { self.proxy_router.release_lease(pid); }
        self.proxy_router.record_request_dispatched();
        result
    }

    /// Executes `request` strictly over an active [`LiveChallengeSession`] (reusing its pinned
    /// keep-alive connection pool, accumulated session cookies, and resolved proxy lease).
    pub async fn execute_on_session(
        &self,
        session: &LiveChallengeSession,
        request: &PipelineRequest,
    ) -> SamResult<PipelineResponse> {
        if let Some(pid) = session.resolved_proxy_id.as_deref() {
            self.proxy_router.acquire_lease(pid);
        }
        let result = self
            .execute_with_client(
                &session.client,
                &session.cookie_jar,
                None,
                request,
                session.resolved_proxy_id.clone(),
            )
            .await;
        if let Some(pid) = session.resolved_proxy_id.as_deref() {
            self.proxy_router.release_lease(pid);
        }
        self.proxy_router.record_request_dispatched();
        result
    }

    /// Executes a binary GET/POST request strictly through the resolved proxy and returns `(status, bytes)`.
    pub async fn execute_bytes(&self, request: &PipelineRequest) -> SamResult<(u16, Vec<u8>)> {
        let transport = self.proxy_router.resolve_for_account(request.account_id)?;
        let resolved_proxy_id = transport.proxy_id().map(str::to_owned);
        let client = self.transport_factory.client_for(&transport)?;
        let jar = self.cookie_jar_for(request.account_id);
        if let Some(pid) = resolved_proxy_id.as_deref() { self.proxy_router.acquire_lease(pid); }

        let res = match self.send_single(&client, &jar, request, None).await {
            Ok(resp) => {
                let status = resp.status().as_u16();
                resp.bytes()
                    .await
                    .map(|b| (status, b.to_vec()))
                    .map_err(|err| SamError::network(format!("Failed reading binary body: {err}")))
            }
            Err(err) => Err(err),
        };

        if let Some(pid) = resolved_proxy_id.as_deref() { self.proxy_router.release_lease(pid); }
        self.proxy_router.record_request_dispatched();
        res
    }

    async fn execute_with_client(
        &self,
        client: &reqwest::Client,
        cookie_jar: &SessionCookieJar,
        transport: Option<&crate::proxy::ResolvedTransport>,
        request: &PipelineRequest,
        resolved_proxy_id: Option<String>,
    ) -> SamResult<PipelineResponse> {
        let mut csrf_retried = false;
        let mut rate_limit_attempt = 0usize;
        let mut challenge_attempts = 0usize;
        let mut replay_headers: Option<ChallengeReplayHeaders> =
            self.take_staged_replay(request.account_id);

        loop {
            let resp = self
                .send_single(client, cookie_jar, request, replay_headers.as_ref())
                .await?;
            let status = resp.status().as_u16();
            cookie_jar.absorb_headers(resp.headers());
            if let Some(new_csrf) = header_str(resp.headers(), "x-csrf-token") {
                self.csrf_cache.set(request.account_id, new_csrf);
            }

            if status == 429 {
                let retry_after = resp
                    .headers()
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok());
                if let Some(delay) = self.rate_limit.next_delay(rate_limit_attempt, retry_after) {
                    rate_limit_attempt += 1;
                    tokio::time::sleep(delay).await;
                    continue;
                }
            }

            if status == 403
                && let (Some(cid), Some(ctype), Some(cmeta)) = (
                    header_str(resp.headers(), "rblx-challenge-id"),
                    header_str(resp.headers(), "rblx-challenge-type"),
                    header_str(resp.headers(), "rblx-challenge-metadata"),
                )
            {
                if challenge_attempts >= MAX_CHALLENGE_ATTEMPTS {
                    return Err(SamError::roblox_api(format!(
                        "Challenge verification exceeded maximum attempts ({MAX_CHALLENGE_ATTEMPTS})"
                    )));
                }
                challenge_attempts += 1;

                let envelope = ChallengeEnvelopeParser::parse(&cid, &ctype, &cmeta)?;
                let live_client = match transport {
                    Some(t) => self
                        .transport_factory
                        .build_live_session_client(t)
                        .unwrap_or_else(|_| client.clone()),
                    None => client.clone(),
                };
                let session_jar = Arc::new(cookie_jar.clone_snapshot());
                let live_session = Arc::new(LiveChallengeSession::new(
                    live_client,
                    Arc::clone(&session_jar),
                    resolved_proxy_id.clone(),
                ));

                match self
                    .two_step_solver
                    .resolve_challenge(
                        &live_session.client,
                        &self.csrf_cache,
                        &session_jar,
                        request.account_id,
                        request.user_id,
                        request.security_token.as_ref(),
                        request.totp_secret.as_ref(),
                        &envelope,
                    )
                    .await?
                {
                    ChallengeResolution::ReadyToReplay(headers) => {
                        cookie_jar.absorb_pairs(&session_jar.to_pairs());
                        replay_headers = Some(headers);
                        csrf_retried = false;
                        continue;
                    }
                    ChallengeResolution::InteractiveRequired(signal) => {
                        let reason = signal.reason.clone();
                        self.record_interactive_challenge(
                            request.account_id,
                            signal,
                            live_session,
                        );
                        return Err(SamError::interactive_challenge(reason));
                    }
                }
            }

            if status == 403
                && !csrf_retried
                && header_str(resp.headers(), "x-csrf-token").is_some()
            {
                csrf_retried = true;
                continue;
            }

            let rotated_security_token = extract_rotated_roblosecurity(resp.headers());
            let response_cookies = extract_non_secret_cookies(resp.headers());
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

            return Ok(PipelineResponse {
                status,
                headers: headers_map,
                body,
                rotated_security_token,
                response_cookies,
                resolved_proxy_id,
            });
        }
    }

    async fn send_single(
        &self,
        client: &reqwest::Client,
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
        if let Some(csrf) = self.csrf_cache.get(request.account_id) {
            builder = builder.header("x-csrf-token", csrf);
        }
        if let Some(headers) = replay {
            builder = builder
                .header("rblx-challenge-id", &headers.challenge_id)
                .header("rblx-challenge-type", &headers.challenge_type)
                .header("rblx-challenge-metadata", &headers.challenge_metadata_b64);
        }
        let has_origin = request
            .extra_headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("origin"));
        let has_referer = request
            .extra_headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("referer"));
        let has_accept = request
            .extra_headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("accept"));
        if !has_accept {
            builder = builder.header(reqwest::header::ACCEPT, "application/json, text/plain, */*");
        }
        if request.method != reqwest::Method::GET
            && request.method != reqwest::Method::HEAD
            && request.url.contains(".roblox.com")
        {
            if !has_origin {
                builder = builder.header(reqwest::header::ORIGIN, "https://www.roblox.com");
            }
            if !has_referer {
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
}

fn header_str(headers: &reqwest::header::HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proxy::{ProxyAssignmentResolver, ProxyRoutingPolicy};
    use crate::region::{
        ContinueAnywayOnceToken, GeoIpObservation, GeoIpProber, LoginTouchpoint, ProbeTransport,
        VietnamLoginGuard,
    };
    use crate::security::SecretString;
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD as BASE64_STD;
    use reqwest::Method;
    use wiremock::matchers::{header, header_exists, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    struct AlwaysAllowGate;
    impl RegionLoginGate for AlwaysAllowGate {
        async fn evaluate_before_login(
            &self,
            _touchpoint: LoginTouchpoint,
            _transport: &ProbeTransport,
            _one_time_override: Option<&ContinueAnywayOnceToken>,
        ) -> SamResult<RegionVerdict> {
            Ok(RegionVerdict::Allowed {
                observation: GeoIpObservation {
                    exit_ip: "128.199.1.1".to_owned(),
                    country_code: "SG".to_owned(),
                    country_name: Some("Singapore".to_owned()),
                    provider: "mock".to_owned(),
                },
                used_one_time_override: false,
            })
        }
    }

    #[tokio::test]
    async fn resolves_csrf_then_2fa_challenge_and_captures_rotated_cookie_in_one_call()
    -> Result<(), Box<dyn std::error::Error>> {
        let server = MockServer::start().await;

        Mock::given(method("POST"))
            .and(path("/v2/user/passwords/change"))
            .respond_with(ResponseTemplate::new(403).insert_header("x-csrf-token", "csrf-fresh-1"))
            .up_to_n_times(1)
            .with_priority(3)
            .mount(&server)
            .await;

        let meta_obj = r#"{"userId":"999","challengeId":"inner-2fa","actionType":"PasswordChange","mediaType":"Authenticator"}"#;
        let meta_str = serde_json::to_string(meta_obj)?;
        let meta_b64 = BASE64_STD.encode(meta_str);
        Mock::given(method("POST"))
            .and(path("/v2/user/passwords/change"))
            .and(header("x-csrf-token", "csrf-fresh-1"))
            .respond_with(
                ResponseTemplate::new(403)
                    .insert_header("rblx-challenge-id", "outer-2fa")
                    .insert_header("rblx-challenge-type", "twostepverification")
                    .insert_header("rblx-challenge-metadata", meta_b64.as_str()),
            )
            .up_to_n_times(1)
            .with_priority(2)
            .mount(&server)
            .await;

        Mock::given(method("POST"))
            .and(path("/v1/users/999/challenges/authenticator/verify"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_string(r#"{"verificationToken":"vtok-12345"}"#),
            )
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/challenge/v1/continue"))
            .respond_with(ResponseTemplate::new(200).set_body_string("{}"))
            .mount(&server)
            .await;

        Mock::given(method("POST"))
            .and(path("/v2/user/passwords/change"))
            .and(header_exists("rblx-challenge-id"))
            .and(header_exists("rblx-challenge-metadata"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header(
                        "set-cookie",
                        ".ROBLOSECURITY=_|WARNING:-DO-NOT-SHARE-THIS.|_NEWCOOKIE999; Path=/; HttpOnly",
                    )
                    .set_body_string(r#"{"changed":true}"#),
            )
            .with_priority(1)
            .mount(&server)
            .await;

        let pipeline = RobloxHttpPipeline::new(
            Arc::new(ProxyAssignmentResolver::new(
                ProxyRoutingPolicy::AllowDirectFallback,
            )),
            Arc::new(ReqwestTransportFactory::new(5_000)),
            Arc::new(AlwaysAllowGate),
            server.uri(),
            server.uri(),
        );

        let mut req = PipelineRequest::new(
            Method::POST,
            format!("{}/v2/user/passwords/change", server.uri()),
        );
        req.account_id = Some(Uuid::new_v4());
        req.user_id = Some(999);
        req.security_token = Some(SecretString::new("old-cookie"));
        req.totp_secret = Some(SecretString::new("123456"));
        req.json_body = Some(serde_json::json!({"currentPassword":"a","newPassword":"b"}));

        let resp = pipeline.execute(&req).await?;
        assert_eq!(resp.status, 200);
        assert_eq!(
            resp.rotated_security_token
                .as_ref()
                .map(SecretString::expose_secret),
            Some("_|WARNING:-DO-NOT-SHARE-THIS.|_NEWCOOKIE999")
        );

        let vn_geo = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_string(r#"{"ip":"14.161.1.1","country":"VN"}"#),
            )
            .mount(&vn_geo)
            .await;
        let vn_guard = Arc::new(VietnamLoginGuard::new(
            Arc::new(GeoIpProber::new(vn_geo.uri(), vn_geo.uri(), 1_000, 300)),
            true,
        ));
        let guarded_pipeline = RobloxHttpPipeline::new(
            Arc::new(ProxyAssignmentResolver::new(
                ProxyRoutingPolicy::AllowDirectFallback,
            )),
            Arc::new(ReqwestTransportFactory::new(5_000)),
            vn_guard,
            server.uri(),
            server.uri(),
        );
        let mut login_req = PipelineRequest::new(Method::POST, format!("{}/v2/login", server.uri()));
        login_req.login_touchpoint = Some(LoginTouchpoint::PasswordLogin);
        let blocked = guarded_pipeline
            .execute(&login_req)
            .await
            .err()
            .ok_or("expected VietnamRegionBlocked")?;
        assert_eq!(blocked.code(), ErrorCode::VietnamRegionBlocked);
        Ok(())
    }
}
