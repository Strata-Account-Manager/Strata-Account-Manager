//! `CookieRefreshService`: RAM-grade cookie longevity with gentle keep-alive and >20-day rotation.
//!
//! Honors each account's `no_cookie_refresh` opt-out flag, keeps active sessions warm without
//! invalidating other logins, rotates aging cookies (>20 days with 7-day retry cooldown) via
//! Roblox's official `signoutfromallsessionsandreauthenticate` endpoint, and never demotes valid
//! accounts on transient network errors.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-15): Implement RAM-compatible >20-day cookie rotation (`signoutfromallsessionsandreauthenticate` with `logoutfromallsessionsandreauthenticate` fallback), 7-day retry cooldown, gentle sliding-session keep-alive, and transient-error protection.
//! - 1.0.0 (2026-12-14): Initial CookieRefreshService for continuous background cookie maintenance.

use crate::account::{AccountHealthStatus, AccountRecord, CookieAgingStage};
use crate::diagnostics::{AuditLevel, StructuredAuditLogger};
use crate::region::RegionLoginGate;
use crate::roblox_api::auth::SessionAuthenticator;
use crate::roblox_api::pipeline::{PipelineRequest, RobloxHttpPipeline};
use crate::security::SecretString;
use crate::storage::VaultRepository;
use chrono::{DateTime, Duration, Utc};
use reqwest::Method;
use serde::{Deserialize, Serialize};

const DEFAULT_WWW_BASE_URL: &str = "https://www.roblox.com";
const DEFAULT_KEEP_ALIVE_REFERER: &str = "https://www.roblox.com/games/4924922222/Brookhaven-RP";
const RETRY_COOLDOWN_DAYS: i64 = 7;
const KEEP_ALIVE_MIN_INTERVAL_HOURS: i64 = 4;

/// Summary produced by a single background cookie refresh pass.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CookieRefreshReport {
    /// Total accounts inspected in this cycle.
    pub inspected: usize,
    /// Accounts whose cookie was kept warm, rotated, or recovered cleanly.
    pub refreshed: usize,
    /// Accounts skipped because `no_cookie_refresh` was set, within cooldown, or not eligible.
    pub skipped: usize,
    /// Accounts whose refresh encountered a terminal rejection or 401 expiry.
    pub failed: usize,
}

/// Keeps Roblox session cookies alive across weeks following proven >20-day rotation discipline.
pub struct CookieRefreshService {
    auth_base_url: String,
    www_base_url: String,
    authenticator: SessionAuthenticator,
}

impl CookieRefreshService {
    /// Creates a new refresh service targeting `auth_base_url` and `users_base_url`.
    pub fn new(auth_base_url: impl Into<String>, users_base_url: impl Into<String>) -> Self {
        let auth = auth_base_url.into().trim_end_matches('/').to_owned();
        Self {
            authenticator: SessionAuthenticator::new(auth.clone(), users_base_url),
            auth_base_url: auth,
            www_base_url: DEFAULT_WWW_BASE_URL.to_owned(),
        }
    }

    /// Overrides `www.roblox.com` base URL (used for deterministic mock tests).
    pub fn with_www_base_url(mut self, www_base_url: impl Into<String>) -> Self {
        self.www_base_url = www_base_url.into().trim_end_matches('/').to_owned();
        self
    }

    /// Evaluates every account in `vault`:
    /// 1. Keeps fresh `Valid` sessions warm via lightweight CSRF/ticket touch (passive rotation capture).
    /// 2. Rotates `Valid` sessions older than `age_threshold_days` (default 20d) with a 7-day cooldown.
    /// 3. Optionally recovers `InvalidCredentials` accounts with stored password (7-day cooldown).
    pub async fn run_cycle<R: RegionLoginGate, V: VaultRepository>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        vault: &V,
        audit_logger: Option<&StructuredAuditLogger>,
        age_threshold_days: u64,
        auto_relogin_on_401: bool,
    ) -> CookieRefreshReport {
        let mut report = CookieRefreshReport::default();
        let Ok(accounts) = vault.list().await else {
            return report;
        };

        let now = Utc::now();
        for mut acc in accounts {
            if acc.no_cookie_refresh || acc.security_token.is_none() {
                report.skipped += 1;
                continue;
            }
            if matches!(
                acc.status,
                AccountHealthStatus::BannedPermanent
                    | AccountHealthStatus::BannedTemporary
                    | AccountHealthStatus::CaptchaRequired
                    | AccountHealthStatus::SecurityCheck
            ) {
                report.skipped += 1;
                continue;
            }

            let aging = acc.cookie_aging_stage(
                now,
                age_threshold_days.max(1),
                age_threshold_days.max(1).saturating_mul(3),
            );
            let is_aging = matches!(
                aging,
                CookieAgingStage::Warning { .. } | CookieAgingStage::Critical { .. }
            );
            let cooldown_ready = is_retry_cooldown_elapsed(acc.last_refresh_attempt_utc, now);

            // Tier A: >20-day active cookie rotation (mirrors RAM's AccountManager + Account.Refresh).
            if is_aging && acc.status == AccountHealthStatus::Valid {
                if !cooldown_ready {
                    report.skipped += 1;
                    continue;
                }
                report.inspected += 1;
                acc.last_refresh_attempt_utc = Some(now);
                match self.rotate_session_cookie(pipeline, &acc).await {
                    RotationOutcome::Rotated(fresh_cookie) => {
                        acc.security_token = Some(fresh_cookie);
                        acc.last_used_utc = Some(Utc::now());
                        acc.last_checked_utc = Some(Utc::now());
                        acc.status = AccountHealthStatus::Valid;
                        acc.status_detail = "Session cookie proactively rotated (>20d keep-alive)".to_owned();
                        report.refreshed += 1;
                        log_refresh(
                            audit_logger,
                            AuditLevel::Info,
                            &acc,
                            &format!("Proactively rotated >{age_threshold_days}d session cookie for @{}", acc.username),
                        );
                        let _ = vault.upsert_atomic(acc).await;
                    }
                    RotationOutcome::Unauthorized401 => {
                        self.handle_confirmed_401(
                            pipeline,
                            vault,
                            audit_logger,
                            &mut acc,
                            auto_relogin_on_401,
                            &mut report,
                        )
                        .await;
                    }
                    RotationOutcome::NoChangeOrTransient => {
                        // Never demote a valid cookie on transient errors or 2FA-gated rotation.
                        let _ = self.keep_alive_touch(pipeline, &mut acc).await;
                        let _ = vault.upsert_atomic(acc).await;
                        report.skipped += 1;
                    }
                }
                continue;
            }

            // Tier B: Fresh Valid cookie -> gentle rolling keep-alive (at most every 4h).
            if acc.status == AccountHealthStatus::Valid {
                let needs_touch = acc
                    .last_checked_utc
                    .is_none_or(|ts| now - ts >= Duration::hours(KEEP_ALIVE_MIN_INTERVAL_HOURS));
                if !needs_touch {
                    report.skipped += 1;
                    continue;
                }
                report.inspected += 1;
                match self.keep_alive_touch(pipeline, &mut acc).await {
                    KeepAliveOutcome::Healthy { passive_rotated } => {
                        acc.last_checked_utc = Some(Utc::now());
                        if passive_rotated {
                            acc.last_used_utc = Some(Utc::now());
                            log_refresh(
                                audit_logger,
                                AuditLevel::Info,
                                &acc,
                                &format!("Captured passive Roblox cookie rotation for @{}", acc.username),
                            );
                        }
                        report.refreshed += 1;
                        let _ = vault.upsert_atomic(acc).await;
                    }
                    KeepAliveOutcome::Unauthorized401 => {
                        self.handle_confirmed_401(
                            pipeline,
                            vault,
                            audit_logger,
                            &mut acc,
                            auto_relogin_on_401,
                            &mut report,
                        )
                        .await;
                    }
                    KeepAliveOutcome::TransientError => {
                        // Preserve Valid status across temporary Wi-Fi / 4G / Roblox hiccups.
                        report.skipped += 1;
                    }
                }
                continue;
            }

            // Tier C: Expired (InvalidCredentials) account -> retry recovery only once per 7-day cooldown.
            if acc.status == AccountHealthStatus::InvalidCredentials
                && auto_relogin_on_401
                && acc.password.as_ref().is_some_and(|p| !p.is_empty())
                && cooldown_ready
            {
                report.inspected += 1;
                acc.last_refresh_attempt_utc = Some(now);
                self.handle_confirmed_401(pipeline, vault, audit_logger, &mut acc, true, &mut report)
                    .await;
            } else {
                report.skipped += 1;
            }
        }
        report
    }

    async fn handle_confirmed_401<R: RegionLoginGate, V: VaultRepository>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        vault: &V,
        audit_logger: Option<&StructuredAuditLogger>,
        acc: &mut AccountRecord,
        auto_relogin: bool,
        report: &mut CookieRefreshReport,
    ) {
        match self
            .authenticator
            .verify_or_relogin(pipeline, acc, auto_relogin, None)
            .await
        {
            Ok(health) if health.status == AccountHealthStatus::Valid => {
                acc.last_used_utc = Some(Utc::now());
                report.refreshed += 1;
                log_refresh(
                    audit_logger,
                    AuditLevel::Info,
                    acc,
                    &format!("Recovered expired session cookie for @{}", acc.username),
                );
            }
            Ok(_) | Err(_) => {
                report.failed += 1;
            }
        }
        let _ = vault.upsert_atomic(acc.clone()).await;
    }

    /// Touches `POST /v1/authentication-ticket` (non-destructive) to keep Roblox's sliding session
    /// active and capture any server-rotated `.ROBLOSECURITY` without signing out other devices.
    async fn keep_alive_touch<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        account: &mut AccountRecord,
    ) -> KeepAliveOutcome {
        let mut req = PipelineRequest::new(
            Method::POST,
            format!("{}/v1/authentication-ticket", self.auth_base_url),
        );
        req.account_id = Some(account.account_id);
        req.user_id = account.user_id;
        req.security_token = account.security_token.clone();
        req.extra_headers
            .push(("Origin".to_owned(), "https://www.roblox.com".to_owned()));
        req.extra_headers
            .push(("Referer".to_owned(), DEFAULT_KEEP_ALIVE_REFERER.to_owned()));

        match pipeline.execute(&req).await {
            Ok(resp) if (200..300).contains(&resp.status) => {
                let rotated = resp.rotated_security_token.is_some();
                if let Some(fresh) = resp.rotated_security_token {
                    account.security_token = Some(fresh);
                }
                KeepAliveOutcome::Healthy {
                    passive_rotated: rotated,
                }
            }
            Ok(resp) if resp.status == 401 => KeepAliveOutcome::Unauthorized401,
            Ok(_) | Err(_) => KeepAliveOutcome::TransientError,
        }
    }

    /// Performs true >20-day `.ROBLOSECURITY` rotation using Roblox's official
    /// `signoutfromallsessionsandreauthenticate` endpoint (with `auth/v1/logoutfromallsessionsandreauthenticate` fallback).
    async fn rotate_session_cookie<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        account: &AccountRecord,
    ) -> RotationOutcome {
        // Primary RAM-compatible endpoint: POST www.roblox.com/authentication/signoutfromallsessionsandreauthenticate
        let mut www_req = PipelineRequest::new(
            Method::POST,
            format!(
                "{}/authentication/signoutfromallsessionsandreauthenticate",
                self.www_base_url
            ),
        );
        www_req.account_id = Some(account.account_id);
        www_req.user_id = account.user_id;
        www_req.security_token = account.security_token.clone();
        www_req.totp_secret = account.totp_secret.clone();
        www_req
            .extra_headers
            .push(("Origin".to_owned(), "https://www.roblox.com".to_owned()));
        www_req
            .extra_headers
            .push(("Referer".to_owned(), "https://www.roblox.com/".to_owned()));
        www_req.raw_body = Some((
            "application/x-www-form-urlencoded".to_owned(),
            Vec::new(),
        ));

        match pipeline.execute(&www_req).await {
            Ok(resp) if (200..300).contains(&resp.status) => {
                if let Some(fresh) = resp.rotated_security_token {
                    return RotationOutcome::Rotated(fresh);
                }
            }
            Ok(resp) if resp.status == 401 => return RotationOutcome::Unauthorized401,
            Ok(_) | Err(_) => {}
        }

        // Secondary endpoint: POST auth.roblox.com/v1/logoutfromallsessionsandreauthenticate
        let mut auth_req = PipelineRequest::new(
            Method::POST,
            format!(
                "{}/v1/logoutfromallsessionsandreauthenticate",
                self.auth_base_url
            ),
        );
        auth_req.account_id = Some(account.account_id);
        auth_req.user_id = account.user_id;
        auth_req.security_token = account.security_token.clone();
        auth_req.totp_secret = account.totp_secret.clone();
        auth_req
            .extra_headers
            .push(("Origin".to_owned(), "https://www.roblox.com".to_owned()));
        auth_req
            .extra_headers
            .push(("Referer".to_owned(), "https://www.roblox.com/my/account#!/security".to_owned()));
        auth_req.json_body = Some(serde_json::json!({}));

        match pipeline.execute(&auth_req).await {
            Ok(resp) if (200..300).contains(&resp.status) => match resp.rotated_security_token {
                Some(fresh) => RotationOutcome::Rotated(fresh),
                None => RotationOutcome::NoChangeOrTransient,
            },
            Ok(resp) if resp.status == 401 => RotationOutcome::Unauthorized401,
            Ok(_) | Err(_) => RotationOutcome::NoChangeOrTransient,
        }
    }
}

enum KeepAliveOutcome {
    Healthy { passive_rotated: bool },
    Unauthorized401,
    TransientError,
}

enum RotationOutcome {
    Rotated(SecretString),
    Unauthorized401,
    NoChangeOrTransient,
}

fn is_retry_cooldown_elapsed(last_attempt: Option<DateTime<Utc>>, now: DateTime<Utc>) -> bool {
    last_attempt.is_none_or(|ts| now - ts >= Duration::days(RETRY_COOLDOWN_DAYS))
}

fn log_refresh(
    logger: Option<&StructuredAuditLogger>,
    level: AuditLevel,
    acc: &AccountRecord,
    msg: &str,
) {
    if let Some(audit) = logger {
        let _ = audit.log(level, "cookie_refresh", msg, Some(acc.account_id.to_string()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::AccountLoginSource;
    use crate::proxy::{ProxyAssignmentResolver, ProxyRoutingPolicy, ReqwestTransportFactory};
    use crate::region::{
        ContinueAnywayOnceToken, GeoIpObservation, LoginTouchpoint, ProbeTransport, RegionVerdict,
    };
    use crate::security::VaultUnlockKey;
    use crate::storage::AtomicVaultStore;
    use std::sync::Arc;
    use tempfile::tempdir;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};
    use zeroize::Zeroizing;

    struct AllowAll;
    impl RegionLoginGate for AllowAll {
        async fn evaluate_before_login(
            &self,
            _t: LoginTouchpoint,
            _tr: &ProbeTransport,
            _ov: Option<&ContinueAnywayOnceToken>,
        ) -> crate::error::SamResult<RegionVerdict> {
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
    async fn rotates_aging_cookie_honors_7day_cooldown_and_keeps_fresh_cookie_warm()
    -> Result<(), Box<dyn std::error::Error>> {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/authentication/signoutfromallsessionsandreauthenticate"))
            .respond_with(
                ResponseTemplate::new(200).insert_header(
                    "set-cookie",
                    ".ROBLOSECURITY=_|WARNING:-DO-NOT-SHARE-THIS.|_ROTATED_21D; Path=/; HttpOnly",
                ),
            )
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/v1/authentication-ticket"))
            .respond_with(ResponseTemplate::new(200).insert_header("rbx-authentication-ticket", "tk-1"))
            .mount(&server)
            .await;

        let dir = tempdir()?;
        let store = AtomicVaultStore::open_or_create(
            dir.path().join("vault.samv"),
            VaultUnlockKey::OsKeyringDek(Zeroizing::new([0x44u8; 32])),
            false,
            6,
        )?;

        // 1) Aging 25-day cookie -> should rotate via signoutfromallsessionsandreauthenticate.
        let mut aging = AccountRecord::new("aging_acc", AccountLoginSource::Cookie);
        aging.status = AccountHealthStatus::Valid;
        aging.security_token = Some(SecretString::new("old-cookie-25d"));
        aging.last_used_utc = Some(Utc::now() - Duration::days(25));
        store.upsert_atomic(aging.clone()).await?;

        // 2) Aging 25-day cookie attempted 2 days ago -> must respect 7-day cooldown.
        let mut cooled = AccountRecord::new("cooldown_acc", AccountLoginSource::Cookie);
        cooled.status = AccountHealthStatus::Valid;
        cooled.security_token = Some(SecretString::new("cookie-cooldown"));
        cooled.last_used_utc = Some(Utc::now() - Duration::days(25));
        cooled.last_refresh_attempt_utc = Some(Utc::now() - Duration::days(2));
        store.upsert_atomic(cooled.clone()).await?;

        // 3) Fresh 3-day cookie -> should receive gentle keep-alive without rotation logout.
        let mut fresh = AccountRecord::new("fresh_acc", AccountLoginSource::Cookie);
        fresh.status = AccountHealthStatus::Valid;
        fresh.security_token = Some(SecretString::new("cookie-fresh-3d"));
        fresh.last_used_utc = Some(Utc::now() - Duration::days(3));
        store.upsert_atomic(fresh.clone()).await?;

        let pipeline = RobloxHttpPipeline::new(
            Arc::new(ProxyAssignmentResolver::new(ProxyRoutingPolicy::AllowDirectFallback)),
            Arc::new(ReqwestTransportFactory::new(5_000)),
            Arc::new(AllowAll),
            server.uri(),
            server.uri(),
        );
        let svc = CookieRefreshService::new(server.uri(), server.uri())
            .with_www_base_url(server.uri());
        let report = svc.run_cycle(&pipeline, &store, None, 20, true).await;

        assert_eq!(report.inspected, 2);
        assert_eq!(report.refreshed, 2);
        assert_eq!(report.skipped, 1);
        assert_eq!(report.failed, 0);

        let updated_aging = store.get(aging.account_id).await?.ok_or("missing aging")?;
        assert_eq!(
            updated_aging.security_token.as_ref().map(SecretString::expose_secret),
            Some("_|WARNING:-DO-NOT-SHARE-THIS.|_ROTATED_21D")
        );
        let untouched_cooled = store.get(cooled.account_id).await?.ok_or("missing cooled")?;
        assert_eq!(
            untouched_cooled.security_token.as_ref().map(SecretString::expose_secret),
            Some("cookie-cooldown")
        );
        let touched_fresh = store.get(fresh.account_id).await?.ok_or("missing fresh")?;
        assert_eq!(
            touched_fresh.security_token.as_ref().map(SecretString::expose_secret),
            Some("cookie-fresh-3d")
        );
        assert!(touched_fresh.last_checked_utc.is_some());
        Ok(())
    }
}
