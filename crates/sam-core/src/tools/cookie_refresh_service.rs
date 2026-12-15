//! `CookieRefreshService`: RAM-faithful >20-day cookie longevity with HBA BAT signing and VPN-Jump Guard.
//!
//! Never sends background keep-alive requests on fresh `< 20 day` sessions. Rotates idle `Valid`
//! accounts strictly after `age_threshold_days` (default 20) with a 7-day retry cooldown, spaces
//! requests by 5 seconds, attaches `x-bound-auth-token` for HBA-bound sessions, and defers background
//! rotation on unbound raw cookies when the exit VPN country differs from the session's origin country.
//!
//! @version 1.0.3
//! Changelog:
//! - 1.0.3 (2026-12-15): Eliminate destructive <20d background authentication-ticket pings, add VPN-Jump Guard for unbound raw cookies, sign HBA rotations with x-bound-auth-token, space rotations by 5s, and never demote accounts on transient failures.
//! - 1.0.2 (2026-12-15): Compact request builders to keep cookie_refresh_service cleanly under 300 production lines.
//! - 1.0.1 (2026-12-15): Implement >20-day cookie rotation (`signoutfromallsessionsandreauthenticate` with `logoutfromallsessionsandreauthenticate` fallback), 7-day retry cooldown, gentle sliding-session keep-alive, and transient-error protection.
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
const RETRY_COOLDOWN_DAYS: i64 = 7;
const DEFAULT_INTER_ACCOUNT_DELAY_MS: u64 = 5_000;

/// Summary produced by a single background cookie refresh pass.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CookieRefreshReport {
    /// Total accounts actively inspected for >20-day rotation in this cycle.
    pub inspected: usize,
    /// Accounts whose cookie was rotated or recovered cleanly.
    pub refreshed: usize,
    /// Accounts skipped because `< 20d` fresh, `no_cookie_refresh`, cooldown active, or VPN-Jump Guard deferred.
    pub skipped: usize,
    /// Accounts whose refresh encountered a confirmed HTTP 401 expiry.
    pub failed: usize,
}

/// Keeps Roblox session cookies alive across months using >20-day rotation, HBA signing, and VPN-Jump protection.
pub struct CookieRefreshService {
    auth_base_url: String,
    www_base_url: String,
    inter_account_delay_ms: u64,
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
            inter_account_delay_ms: DEFAULT_INTER_ACCOUNT_DELAY_MS,
        }
    }

    /// Overrides `www.roblox.com` base URL (used for deterministic mock tests).
    pub fn with_www_base_url(mut self, www_base_url: impl Into<String>) -> Self {
        self.www_base_url = www_base_url.into().trim_end_matches('/').to_owned();
        self
    }

    /// Overrides the spacing delay between consecutive rotated accounts (defaults to 5000ms).
    pub fn with_inter_account_delay_ms(mut self, delay_ms: u64) -> Self {
        self.inter_account_delay_ms = delay_ms;
        self
    }

    /// Runs a background cookie maintenance pass without a country hint.
    pub async fn run_cycle<R: RegionLoginGate, V: VaultRepository>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        vault: &V,
        audit_logger: Option<&StructuredAuditLogger>,
        age_threshold_days: u64,
        auto_relogin_on_401: bool,
    ) -> CookieRefreshReport {
        self.run_cycle_with_country(pipeline, vault, audit_logger, age_threshold_days, auto_relogin_on_401, None).await
    }

    /// Evaluates every account in `vault`: leaves `< age_threshold_days` sessions completely untouched,
    /// defers unbound raw cookies if `current_ip_country` differs from `session_ip_country`,
    /// and rotates eligible `> age_threshold_days` sessions with a 7-day retry cooldown.
    pub async fn run_cycle_with_country<R: RegionLoginGate, V: VaultRepository>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        vault: &V,
        audit_logger: Option<&StructuredAuditLogger>,
        age_threshold_days: u64,
        auto_relogin_on_401: bool,
        current_ip_country: Option<&str>,
    ) -> CookieRefreshReport {
        let mut report = CookieRefreshReport::default();
        let Ok(accounts) = vault.list().await else { return report; };
        let now = Utc::now();
        let thresh = age_threshold_days.max(1);
        let mut dispatched_any = false;

        for mut acc in accounts {
            if acc.no_cookie_refresh || acc.security_token.is_none() || is_non_refreshable_status(acc.status) {
                report.skipped += 1;
                continue;
            }
            let is_aging = matches!(
                acc.cookie_aging_stage(now, thresh, thresh.saturating_mul(3)),
                CookieAgingStage::Warning { .. } | CookieAgingStage::Critical { .. }
            );
            let cooldown_ready = is_retry_cooldown_elapsed(acc.last_refresh_attempt_utc, now);

            if acc.status == AccountHealthStatus::Valid && !is_aging {
                report.skipped += 1;
                continue;
            }
            if acc.status == AccountHealthStatus::Valid && is_aging {
                if !cooldown_ready {
                    report.skipped += 1;
                    continue;
                }
                if should_defer_for_vpn_jump(&acc, current_ip_country) {
                    log_refresh(
                        audit_logger,
                        AuditLevel::Info,
                        &acc,
                        &format!(
                            "Deferred >{thresh}d refresh for raw cookie @{} (VPN country {} != origin {})",
                            acc.username,
                            current_ip_country.unwrap_or("?"),
                            acc.session_ip_country.as_deref().unwrap_or("?"),
                        ),
                    );
                    report.skipped += 1;
                    continue;
                }
                if dispatched_any && self.inter_account_delay_ms > 0 {
                    tokio::time::sleep(std::time::Duration::from_millis(self.inter_account_delay_ms)).await;
                }
                dispatched_any = true;
                report.inspected += 1;
                acc.last_refresh_attempt_utc = Some(now);

                match self.rotate_session_cookie(pipeline, &acc).await {
                    RotationOutcome::Rotated(fresh_cookie, companions) => {
                        acc.apply_fresh_cookie(fresh_cookie, None, &companions, current_ip_country.map(str::to_owned));
                        acc.status = AccountHealthStatus::Valid;
                        acc.status_detail = format!("Session cookie proactively rotated (>{thresh}d maintenance)");
                        pipeline.session_hooks().register_account(&acc);
                        report.refreshed += 1;
                        log_refresh(audit_logger, AuditLevel::Info, &acc, &format!("Proactively rotated >{thresh}d session cookie for @{}", acc.username));
                        let _ = vault.upsert_atomic(acc).await;
                    }
                    RotationOutcome::Unauthorized401 => {
                        self.handle_confirmed_401(pipeline, vault, audit_logger, &mut acc, auto_relogin_on_401, &mut report).await;
                    }
                    RotationOutcome::NoChangeOrTransient => {
                        let _ = vault.upsert_atomic(acc).await;
                        report.skipped += 1;
                    }
                }
                continue;
            }

            if acc.status == AccountHealthStatus::InvalidCredentials
                && auto_relogin_on_401
                && acc.password.as_ref().is_some_and(|p| !p.is_empty())
                && cooldown_ready
            {
                report.inspected += 1;
                acc.last_refresh_attempt_utc = Some(now);
                self.handle_confirmed_401(pipeline, vault, audit_logger, &mut acc, true, &mut report).await;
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
        if !auto_relogin {
            acc.status = AccountHealthStatus::InvalidCredentials;
            acc.status_detail = "Session expired (HTTP 401 during >20d rotation) — click Open Browser to sign in".to_owned();
            acc.last_checked_utc = Some(Utc::now());
            report.failed += 1;
            let _ = vault.upsert_atomic(acc.clone()).await;
            return;
        }
        match self.authenticator.verify_or_relogin(pipeline, acc, true, None).await {
            Ok(health) if health.status == AccountHealthStatus::Valid => {
                acc.last_used_utc = Some(Utc::now());
                pipeline.session_hooks().register_account(acc);
                report.refreshed += 1;
                log_refresh(audit_logger, AuditLevel::Info, acc, &format!("Recovered expired session cookie for @{}", acc.username));
            }
            Ok(_) | Err(_) => report.failed += 1,
        }
        let _ = vault.upsert_atomic(acc.clone()).await;
    }

    async fn rotate_session_cookie<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        account: &AccountRecord,
    ) -> RotationOutcome {
        let mut www_req = build_auth_post(format!("{}/authentication/signoutfromallsessionsandreauthenticate", self.www_base_url), account, "https://www.roblox.com/");
        www_req.raw_body = Some(("application/x-www-form-urlencoded".to_owned(), Vec::new()));
        match pipeline.execute(&www_req).await {
            Ok(resp) if (200..300).contains(&resp.status) => {
                if let Some(fresh) = resp.rotated_security_token { return RotationOutcome::Rotated(fresh, resp.response_cookies); }
            }
            Ok(resp) if resp.status == 401 => return RotationOutcome::Unauthorized401,
            Ok(_) | Err(_) => {}
        }
        let mut auth_req = build_auth_post(format!("{}/v1/logoutfromallsessionsandreauthenticate", self.auth_base_url), account, "https://www.roblox.com/my/account#!/security");
        auth_req.json_body = Some(serde_json::json!({}));
        match pipeline.execute(&auth_req).await {
            Ok(resp) if (200..300).contains(&resp.status) => resp
                .rotated_security_token
                .map_or(RotationOutcome::NoChangeOrTransient, |f| RotationOutcome::Rotated(f, resp.response_cookies)),
            Ok(resp) if resp.status == 401 => RotationOutcome::Unauthorized401,
            Ok(_) | Err(_) => RotationOutcome::NoChangeOrTransient,
        }
    }
}

enum RotationOutcome { Rotated(SecretString, Vec<String>), Unauthorized401, NoChangeOrTransient }

fn is_non_refreshable_status(status: AccountHealthStatus) -> bool {
    matches!(
        status,
        AccountHealthStatus::BannedPermanent
            | AccountHealthStatus::BannedTemporary
            | AccountHealthStatus::CaptchaRequired
            | AccountHealthStatus::SecurityCheck
    )
}

fn should_defer_for_vpn_jump(account: &AccountRecord, current_ip_country: Option<&str>) -> bool {
    if account.has_hba_key() {
        return false;
    }
    let (Some(origin), Some(current)) = (
        account.session_ip_country.as_deref().map(str::trim).filter(|s| !s.is_empty()),
        current_ip_country.map(str::trim).filter(|s| !s.is_empty()),
    ) else {
        return false;
    };
    !origin.eq_ignore_ascii_case(current)
}

fn build_auth_post(url: String, account: &AccountRecord, referer: &str) -> PipelineRequest {
    let mut req = PipelineRequest::new(Method::POST, url).with_account(account);
    req.extra_headers.push(("Origin".to_owned(), "https://www.roblox.com".to_owned()));
    req.extra_headers.push(("Referer".to_owned(), referer.to_owned()));
    req
}

fn is_retry_cooldown_elapsed(last_attempt: Option<DateTime<Utc>>, now: DateTime<Utc>) -> bool {
    last_attempt.is_none_or(|ts| now - ts >= Duration::days(RETRY_COOLDOWN_DAYS))
}

fn log_refresh(logger: Option<&StructuredAuditLogger>, level: AuditLevel, acc: &AccountRecord, msg: &str) {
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
    use crate::security::{HbaKeyPair, VaultUnlockKey};
    use crate::storage::AtomicVaultStore;
    use std::sync::Arc;
    use tempfile::tempdir;
    use wiremock::matchers::{header_exists, method, path};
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
    async fn skips_fresh_accounts_defers_vpn_jumped_raw_cookie_and_rotates_hba_aging_cookie()
    -> Result<(), Box<dyn std::error::Error>> {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/authentication/signoutfromallsessionsandreauthenticate"))
            .and(header_exists("x-bound-auth-token"))
            .respond_with(
                ResponseTemplate::new(200).insert_header(
                    "set-cookie",
                    ".ROBLOSECURITY=_|WARNING:-DO-NOT-SHARE-THIS.|_ROTATED_HBA_21D; Path=/; HttpOnly",
                ),
            )
            .expect(1)
            .mount(&server)
            .await;

        let dir = tempdir()?;
        let store = AtomicVaultStore::open_or_create(
            dir.path().join("vault.samv"),
            VaultUnlockKey::OsKeyringDek(Zeroizing::new([0x44u8; 32])),
            false,
            6,
        )?;

        let kp = HbaKeyPair::generate()?;
        let mut hba_aging = AccountRecord::new("hba_aging", AccountLoginSource::BrowserInteractive);
        hba_aging.status = AccountHealthStatus::Valid;
        hba_aging.security_token = Some(SecretString::new("old-hba-cookie-25d"));
        hba_aging.hba_private_key_pkcs8 = Some(kp.to_pkcs8_base64());
        hba_aging.session_ip_country = Some("VN".to_owned());
        hba_aging.last_used_utc = Some(Utc::now() - Duration::days(25));
        store.upsert_atomic(hba_aging.clone()).await?;

        let mut raw_vpn_jumped = AccountRecord::new("raw_vpn_jumped", AccountLoginSource::Cookie);
        raw_vpn_jumped.status = AccountHealthStatus::Valid;
        raw_vpn_jumped.security_token = Some(SecretString::new("raw-cookie-vn"));
        raw_vpn_jumped.session_ip_country = Some("VN".to_owned());
        raw_vpn_jumped.last_used_utc = Some(Utc::now() - Duration::days(25));
        store.upsert_atomic(raw_vpn_jumped.clone()).await?;

        let mut cooled = AccountRecord::new("cooldown_acc", AccountLoginSource::Cookie);
        cooled.status = AccountHealthStatus::Valid;
        cooled.security_token = Some(SecretString::new("cookie-cooldown"));
        cooled.last_used_utc = Some(Utc::now() - Duration::days(25));
        cooled.last_refresh_attempt_utc = Some(Utc::now() - Duration::days(2));
        store.upsert_atomic(cooled.clone()).await?;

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
            .with_www_base_url(server.uri())
            .with_inter_account_delay_ms(0);
        // Simulate VPN jumped to Singapore ("SG"): HBA account rotates with BAT, raw VN cookie defers, fresh untouched!
        let report = svc.run_cycle_with_country(&pipeline, &store, None, 20, false, Some("SG")).await;

        assert_eq!(report.inspected, 1);
        assert_eq!(report.refreshed, 1);
        assert_eq!(report.skipped, 3);
        assert_eq!(report.failed, 0);

        let updated_hba = store.get(hba_aging.account_id).await?.ok_or("missing hba")?;
        assert_eq!(
            updated_hba.security_token.as_ref().map(SecretString::expose_secret),
            Some("_|WARNING:-DO-NOT-SHARE-THIS.|_ROTATED_HBA_21D")
        );
        assert!(updated_hba.cookie_updated_utc.is_some());

        let untouched_raw = store.get(raw_vpn_jumped.account_id).await?.ok_or("missing raw")?;
        assert_eq!(untouched_raw.status, AccountHealthStatus::Valid);
        assert_eq!(
            untouched_raw.security_token.as_ref().map(SecretString::expose_secret),
            Some("raw-cookie-vn")
        );
        let untouched_fresh = store.get(fresh.account_id).await?.ok_or("missing fresh")?;
        assert!(untouched_fresh.last_checked_utc.is_none());
        Ok(())
    }
}
