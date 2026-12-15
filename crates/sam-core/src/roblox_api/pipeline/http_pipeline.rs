//! Single choke-point Roblox HTTP pipeline enforcing proxy routing, region gate, HBA BAT signing, CSRF, and 2FA replay.
//!
//! @version 1.0.10
//! Changelog:
//! - 1.0.10 (2026-12-15): Use ErrorCode::NetworkFailure for stale keep-alive fallback and prefix unused transport parameter with underscore.
//! - 1.0.9 (2026-12-15): Reuse original VPN/proxy-aware client inside LiveChallengeSession, match staged replay headers by challenged (method, url), and add automatic 1-time fresh-client recovery on stale keep-alive sockets.
//! - 1.0.8 (2026-12-15): Integrate PipelineSessionHooks for automatic per-account x-bound-auth-token + companion cookie injection across all tools and global passive Set-Cookie rotation persistence.
//! - 1.0.7 (2026-12-15): Delegate per-account session maps to PipelineSessionStore in challenge_session.rs to stay well below 300 production lines.
//! - 1.0.6 (2026-12-15): Delegate single-shot request assembly to pipeline_dispatch.rs to stay cleanly below 300 production lines.
//! - 1.0.5 (2026-12-15): Maintain per-account SessionCookieJar, pin dedicated LiveChallengeSession (keep-alive client + 403 cookies + CSRF) across interactive 2FA verification and replay, and supply default Origin/Referer/Accept headers on mutating Roblox requests.
//! - 1.0.4 (2026-12-14): Store last InteractiveChallengeSignal and support staged one-shot ChallengeReplayHeaders per account for global interactive 2FA replay, plus forward extra_cookies / capture non-secret response_cookies.
//! - 1.0.3 (2026-12-14): Reset CSRF retry budget after challenge resolution and add execute_bytes for binary downloads through ProxyRouter.
//! - 1.0.2 (2026-12-13): Support raw binary/multipart bodies in PipelineRequest::raw_body.
//! - 1.0.1 (2026-12-13): Extract PipelineRequest, PipelineResponse, and cookie extractor into pipeline/types.rs.
//! - 1.0.0 (2026-12-13): Initial RobloxHttpPipeline with proxy enforcement, region gate, CSRF retry, 2FA replay, and cookie capture.

use crate::error::{ErrorCode, SamError, SamResult};
use crate::proxy::{ProxyRouter, ReqwestTransportFactory};
use crate::region::{RegionLoginGate, RegionVerdict};
use crate::roblox_api::pipeline::challenge_session::PipelineSessionStore;
use crate::roblox_api::pipeline::pipeline_dispatch::{
    finalize_pipeline_response, header_str, send_single_request,
};
use crate::roblox_api::pipeline::{
    ChallengeEnvelopeParser, ChallengeReplayHeaders, ChallengeResolution, CsrfTokenCache,
    InteractiveChallengeSignal, LiveChallengeSession, MAX_CHALLENGE_ATTEMPTS, PipelineRequest,
    PipelineResponse, PipelineSessionHooks, RateLimitBackoffPolicy, SessionCookieJar,
    TwoStepAutoSolver,
};
use std::sync::Arc;
use uuid::Uuid;

/// Unified HTTP execution pipeline enforcing proxy routing, region checks, CSRF, and 2FA replay.
pub struct RobloxHttpPipeline<R: RegionLoginGate> {
    proxy_router: Arc<dyn ProxyRouter>,
    transport_factory: Arc<ReqwestTransportFactory>,
    region_gate: Arc<R>,
    csrf_cache: Arc<CsrfTokenCache>,
    rate_limit: RateLimitBackoffPolicy,
    two_step_solver: TwoStepAutoSolver,
    sessions: PipelineSessionStore,
    session_hooks: Arc<PipelineSessionHooks>,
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
            sessions: PipelineSessionStore::default(),
            session_hooks: Arc::new(PipelineSessionHooks::default()),
        }
    }

    /// Returns the shared HBA session-context & passive cookie-rotation hook registry.
    pub fn session_hooks(&self) -> Arc<PipelineSessionHooks> {
        Arc::clone(&self.session_hooks)
    }

    /// Stages one-shot challenge continuation headers for the next request of `account_id`.
    pub fn stage_replay_headers(&self, account_id: Uuid, headers: ChallengeReplayHeaders) {
        self.sessions.stage_replay(account_id, headers, None, None);
    }
    /// Stages one-shot challenge continuation headers scoped strictly to `(target_method, target_url)`.
    pub fn stage_replay_headers_for(&self, account_id: Uuid, headers: ChallengeReplayHeaders, target_method: Option<String>, target_url: Option<String>) {
        self.sessions.stage_replay(account_id, headers, target_method, target_url);
    }
    /// Stages a pinned [`LiveChallengeSession`] for the immediate tool replay.
    pub fn stage_challenge_session(&self, account_id: Uuid, session: Arc<LiveChallengeSession>) {
        self.sessions.stage_session(account_id, session);
    }
    /// Pops the latest interactive challenge signal recorded for `account_id`, if any.
    pub fn take_last_interactive_challenge(&self, account_id: Option<Uuid>) -> Option<InteractiveChallengeSignal> {
        self.sessions.take_last_signal(account_id)
    }
    /// Pops the live persistent HTTP challenge session captured for `account_id`, if any.
    pub fn take_last_challenge_session(&self, account_id: Option<Uuid>) -> Option<Arc<LiveChallengeSession>> {
        self.sessions.take_last_session(account_id)
    }
    /// Overrides the HTTP 429 retry/backoff policy (useful for tuning or fast tests).
    pub fn with_rate_limit(mut self, policy: RateLimitBackoffPolicy) -> Self { self.rate_limit = policy; self }
    /// Returns a shared handle to the per-account CSRF token cache.
    pub fn csrf_cache(&self) -> Arc<CsrfTokenCache> { Arc::clone(&self.csrf_cache) }

    /// Executes `request` through the resolved proxy, evaluating region guard, CSRF, and 2FA replay.
    pub async fn execute(&self, request: &PipelineRequest) -> SamResult<PipelineResponse> {
        let transport = self.proxy_router.resolve_for_account(request.account_id)?;
        let resolved_proxy_id = transport.proxy_id().map(str::to_owned);

        if let Some(touchpoint) = request.login_touchpoint {
            let probe_transport = transport.to_probe_transport();
            let verdict = self
                .region_gate
                .evaluate_before_login(touchpoint, &probe_transport, request.vietnam_override.as_ref())
                .await?;
            if let RegionVerdict::VietnamWarning(advisory) = verdict {
                return Err(SamError::new(
                    ErrorCode::VietnamRegionBlocked,
                    format!("{}: {}", advisory.title, advisory.body),
                ));
            }
        }

        if let Some(staged) =
            self.sessions
                .take_staged_session_for(request.account_id, request.method.as_str(), &request.url)
        {
            return self.execute_on_session(&staged, request).await;
        }

        let client = self.transport_factory.client_for(&transport)?;
        let jar = self.sessions.cookie_jar_for(request.account_id);
        if let Some(pid) = resolved_proxy_id.as_deref() { self.proxy_router.acquire_lease(pid); }
        let result = self
            .execute_with_client(&client, &jar, Some(&transport), request, resolved_proxy_id.clone())
            .await;
        if let Some(pid) = resolved_proxy_id.as_deref() { self.proxy_router.release_lease(pid); }
        self.proxy_router.record_request_dispatched();
        result
    }

    /// Executes `request` over an active [`LiveChallengeSession`], falling back once to a fresh
    /// transport-matched client preserving the same cookie jar if the idle socket dropped.
    pub async fn execute_on_session(
        &self,
        session: &LiveChallengeSession,
        request: &PipelineRequest,
    ) -> SamResult<PipelineResponse> {
        if let Some(pid) = session.resolved_proxy_id.as_deref() { self.proxy_router.acquire_lease(pid); }
        let mut result = self
            .execute_with_client(&session.client, &session.cookie_jar, None, request, session.resolved_proxy_id.clone())
            .await;
        if let Err(ref err) = result
            && err.code() == ErrorCode::NetworkFailure
            && let Ok(transport) = self.proxy_router.resolve_for_account(request.account_id)
            && let Ok(fresh_client) = self.transport_factory.build_fresh_client_for(&transport)
        {
            result = self
                .execute_with_client(&fresh_client, &session.cookie_jar, Some(&transport), request, session.resolved_proxy_id.clone())
                .await;
        }
        if let Some(pid) = session.resolved_proxy_id.as_deref() { self.proxy_router.release_lease(pid); }
        self.proxy_router.record_request_dispatched();
        result
    }

    /// Executes a binary GET/POST request strictly through the resolved proxy and returns `(status, bytes)`.
    pub async fn execute_bytes(&self, request: &PipelineRequest) -> SamResult<(u16, Vec<u8>)> {
        let transport = self.proxy_router.resolve_for_account(request.account_id)?;
        let resolved_proxy_id = transport.proxy_id().map(str::to_owned);
        let client = self.transport_factory.client_for(&transport)?;
        let jar = self.sessions.cookie_jar_for(request.account_id);
        if let Some(pid) = resolved_proxy_id.as_deref() { self.proxy_router.acquire_lease(pid); }

        let fallback_ctx = self.session_hooks.lookup(request.account_id);
        let res = match send_single_request(&client, &self.csrf_cache, &jar, request, None, fallback_ctx.as_ref()).await {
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
        _transport: Option<&crate::proxy::ResolvedTransport>,
        request: &PipelineRequest,
        resolved_proxy_id: Option<String>,
    ) -> SamResult<PipelineResponse> {
        let mut csrf_retried = false;
        let mut rate_limit_attempt = 0usize;
        let mut challenge_attempts = 0usize;
        let mut replay_headers = self.sessions.take_staged_replay_for(
            request.account_id,
            request.method.as_str(),
            &request.url,
        );

        let fallback_ctx = self.session_hooks.lookup(request.account_id);

        loop {
            let resp = send_single_request(
                client,
                &self.csrf_cache,
                cookie_jar,
                request,
                replay_headers.as_ref(),
                fallback_ctx.as_ref(),
            )
            .await?;
            let status = resp.status().as_u16();
            cookie_jar.absorb_headers(resp.headers());
            if let Some(new_csrf) = header_str(resp.headers(), "x-csrf-token") {
                self.csrf_cache.set(request.account_id, new_csrf);
            }

            if status == 429 {
                let retry_after = resp.headers().get("retry-after").and_then(|v| v.to_str().ok());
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
                // Preserve the exact live VPN/proxy-aware client pool that received the 403 challenge.
                let live_client = client.clone();
                let session_jar = Arc::new(cookie_jar.clone_snapshot());
                let live_session = Arc::new(LiveChallengeSession::with_target(
                    live_client,
                    Arc::clone(&session_jar),
                    resolved_proxy_id.clone(),
                    Some(request.method.as_str().to_owned()),
                    Some(request.url.clone()),
                ));

                match self.two_step_solver.resolve_challenge(
                    &live_session.client,
                    &self.csrf_cache,
                    &session_jar,
                    request.account_id,
                    request.user_id,
                    request.security_token.as_ref(),
                    request.totp_secret.as_ref(),
                    &envelope,
                ).await? {
                    ChallengeResolution::ReadyToReplay(headers) => {
                        cookie_jar.absorb_pairs(&session_jar.to_pairs());
                        replay_headers = Some(headers);
                        csrf_retried = false;
                        continue;
                    }
                    ChallengeResolution::InteractiveRequired(signal) => {
                        let reason = signal.reason.clone();
                        self.sessions.record_challenge(request.account_id, signal, live_session);
                        return Err(SamError::interactive_challenge(reason));
                    }
                }
            }

            if status == 403 && !csrf_retried && header_str(resp.headers(), "x-csrf-token").is_some() {
                csrf_retried = true;
                continue;
            }

            return finalize_pipeline_response(
                resp,
                status,
                request,
                &self.session_hooks,
                resolved_proxy_id,
            )
            .await;
        }
    }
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

    #[tokio::test]
    async fn attaches_hba_bat_header_and_fires_passive_cookie_rotation_hook()
    -> Result<(), Box<dyn std::error::Error>> {
        use crate::account::{AccountLoginSource, AccountRecord};
        use crate::security::HbaKeyPair;
        use std::sync::Mutex;

        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/users/authenticated"))
            .and(header_exists("x-bound-auth-token"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header(
                        "set-cookie",
                        ".ROBLOSECURITY=_|WARNING:-DO-NOT-SHARE-THIS.|_PASSIVE_ROTATED; Path=/; HttpOnly",
                    )
                    .set_body_string(r#"{"id":7,"name":"hba_user","displayName":"HBA"}"#),
            )
            .mount(&server)
            .await;

        let pipeline = RobloxHttpPipeline::new(
            Arc::new(ProxyAssignmentResolver::new(ProxyRoutingPolicy::AllowDirectFallback)),
            Arc::new(ReqwestTransportFactory::new(5_000)),
            Arc::new(AlwaysAllowGate),
            server.uri(),
            server.uri(),
        );
        let kp = HbaKeyPair::generate()?;
        let mut acc = AccountRecord::new("hba_user", AccountLoginSource::BrowserInteractive);
        acc.security_token = Some(SecretString::new("cookie-initial"));
        acc.hba_private_key_pkcs8 = Some(kp.to_pkcs8_base64());
        pipeline.session_hooks().register_account(&acc);

        let captured: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let cap_clone = Arc::clone(&captured);
        pipeline.session_hooks().set_cookie_rotation_callback(Arc::new(move |_id, fresh, _comp| {
            if let Ok(mut g) = cap_clone.lock() {
                *g = Some(fresh.expose_secret().to_owned());
            }
        }));

        let mut req = PipelineRequest::new(Method::GET, format!("{}/v1/users/authenticated", server.uri()));
        req.account_id = Some(acc.account_id);
        req.security_token = acc.security_token.clone();

        let resp = pipeline.execute(&req).await?;
        assert_eq!(resp.status, 200);
        let rotated = captured.lock().ok().and_then(|g| g.clone());
        assert_eq!(
            rotated.as_deref(),
            Some("_|WARNING:-DO-NOT-SHARE-THIS.|_PASSIVE_ROTATED")
        );
        Ok(())
    }
}
