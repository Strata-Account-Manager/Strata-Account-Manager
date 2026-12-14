//! `CookieRefreshService`: proactive background cookie validation, rotation capture, and 401 recovery.
//!
//! Honors each account's `no_cookie_refresh` opt-out flag and refreshes sessions whose cookie
//! age exceeds the configured threshold (default 20 days) or whose status requires recovery.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-14): Initial CookieRefreshService for continuous background cookie maintenance.

use crate::account::{AccountHealthStatus, AccountRecord, CookieAgingStage};
use crate::diagnostics::{AuditLevel, StructuredAuditLogger};
use crate::region::RegionLoginGate;
use crate::roblox_api::auth::SessionAuthenticator;
use crate::roblox_api::pipeline::{PipelineRequest, RobloxHttpPipeline};
use crate::storage::VaultRepository;
use chrono::Utc;
use reqwest::Method;
use serde::{Deserialize, Serialize};

/// Summary produced by a single background cookie refresh pass.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CookieRefreshReport {
    /// Total accounts inspected in this cycle.
    pub inspected: usize,
    /// Accounts whose cookie was verified, rotated, or recovered cleanly.
    pub refreshed: usize,
    /// Accounts skipped because `no_cookie_refresh` was set or cookie is still fresh.
    pub skipped: usize,
    /// Accounts whose refresh encountered an error or required interactive login.
    pub failed: usize,
}

/// Keeps Roblox session cookies fresh in the background without touching opted-out accounts.
pub struct CookieRefreshService {
    auth_base_url: String,
    authenticator: SessionAuthenticator,
}

impl CookieRefreshService {
    /// Creates a new refresh service targeting `auth_base_url` and `users_base_url`.
    pub fn new(auth_base_url: impl Into<String>, users_base_url: impl Into<String>) -> Self {
        let auth = auth_base_url.into().trim_end_matches('/').to_owned();
        Self {
            authenticator: SessionAuthenticator::new(auth.clone(), users_base_url),
            auth_base_url: auth,
        }
    }

    /// Evaluates every account in `vault`, refreshing aging or expired sessions and persisting updates.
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
            let aging = acc.cookie_aging_stage(now, age_threshold_days, age_threshold_days.saturating_mul(3));
            let needs_refresh = matches!(
                aging,
                CookieAgingStage::Warning { .. } | CookieAgingStage::Critical { .. }
            ) || acc.status == AccountHealthStatus::InvalidCredentials;

            if !needs_refresh {
                report.skipped += 1;
                continue;
            }

            report.inspected += 1;
            acc.last_refresh_attempt_utc = Some(Utc::now());

            // Touch lightweight authentication endpoint first to capture any server-issued Set-Cookie rotation.
            let rotated = self.probe_cookie_rotation(pipeline, &mut acc).await;
            match self
                .authenticator
                .verify_or_relogin(pipeline, &mut acc, auto_relogin_on_401, None)
                .await
            {
                Ok(health) => {
                    if health.status == AccountHealthStatus::Valid {
                        acc.last_used_utc = Some(Utc::now());
                        report.refreshed += 1;
                        if let Some(logger) = audit_logger {
                            let _ = logger.log(
                                AuditLevel::Info,
                                "cookie_refresh",
                                &format!(
                                    "Refreshed session cookie for @{} (rotated: {rotated})",
                                    acc.username
                                ),
                                Some(acc.account_id.to_string()),
                            );
                        }
                    } else {
                        report.failed += 1;
                    }
                    let _ = vault.upsert_atomic(acc).await;
                }
                Err(_) => {
                    report.failed += 1;
                    let _ = vault.upsert_atomic(acc).await;
                }
            }
        }
        report
    }

    async fn probe_cookie_rotation<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        account: &mut AccountRecord,
    ) -> bool {
        let mut req = PipelineRequest::new(
            Method::POST,
            format!("{}/v1/authentication-ticket", self.auth_base_url),
        );
        req.account_id = Some(account.account_id);
        req.user_id = account.user_id;
        req.security_token = account.security_token.clone();
        req.extra_headers
            .push(("Referer".to_owned(), "https://www.roblox.com/".to_owned()));

        if let Ok(resp) = pipeline.execute(&req).await
            && let Some(new_cookie) = resp.rotated_security_token
        {
            account.security_token = Some(new_cookie);
            return true;
        }
        false
    }
}
