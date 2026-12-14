//! `CheckRobuxTool`: fetches current and pending Robux balances through `RobloxHttpPipeline`.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-14): Auto-resolve missing user_id via users/authenticated so pending Robux is always queried.
//! - 1.0.0 (2026-12-13): Initial CheckRobuxTool querying economy currency and pending transaction summaries.

use crate::account::AccountRecord;
use crate::diagnostics::StructuredAuditLogger;
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::{PipelineRequest, RobloxHttpPipeline};
use crate::storage::VaultRepository;
use crate::tools::{
    CredentialRequirement, ToolCategory, ToolMetadata, ToolOutcome, enforce_credential_requirement,
};
use reqwest::Method;
use serde::Deserialize;
use serde_json::json;

/// Static metadata for `CheckRobuxTool`.
pub const CHECK_ROBUX_META: ToolMetadata = ToolMetadata {
    id: "check_robux",
    name: "Check Robux Balance",
    description: "Fetches available and pending Robux balances and saves them to the vault.",
    category: ToolCategory::InspectionAndExport,
    supports_batch: true,
    credential_requirement: CredentialRequirement::RequiresCookie,
};

#[derive(Debug, Deserialize)]
struct CurrencyResponse {
    robux: u64,
}

#[derive(Debug, Deserialize)]
struct PendingSummaryResponse {
    #[serde(rename = "pendingRobuxTotal", default)]
    pending_robux_total: u64,
}

#[derive(Debug, Deserialize)]
struct AuthUserJson {
    id: u64,
}

/// Queries Robux and pending Robux balances strictly through [`RobloxHttpPipeline`].
pub struct CheckRobuxTool {
    economy_base_url: String,
    users_base_url: Option<String>,
}

impl CheckRobuxTool {
    /// Creates a new `CheckRobuxTool` targeting `economy_base_url`.
    pub fn new(economy_base_url: impl Into<String>) -> Self {
        Self {
            economy_base_url: economy_base_url.into().trim_end_matches('/').to_owned(),
            users_base_url: None,
        }
    }

    /// Configures `users.roblox.com` base URL to resolve missing `user_id` before pending-Robux lookup.
    pub fn with_users_url(mut self, users_base_url: impl Into<String>) -> Self {
        self.users_base_url = Some(users_base_url.into().trim_end_matches('/').to_owned());
        self
    }

    /// Queries available and pending Robux for `account` and atomically updates `vault`.
    pub async fn execute<R: RegionLoginGate, V: VaultRepository>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        vault: Option<&V>,
        audit_logger: Option<&StructuredAuditLogger>,
        account: &mut AccountRecord,
    ) -> ToolOutcome {
        if let Err(popup) = enforce_credential_requirement(&CHECK_ROBUX_META, account, audit_logger)
        {
            return ToolOutcome::WarningPopup(popup);
        }

        let mut req = PipelineRequest::new(
            Method::GET,
            format!("{}/v1/user/currency", self.economy_base_url),
        );
        req.account_id = Some(account.account_id);
        req.user_id = account.user_id;
        req.security_token = account.security_token.clone();

        let resp = match pipeline.execute(&req).await {
            Ok(r) => r,
            Err(err) => {
                return ToolOutcome::Failed {
                    reason: err.message().to_owned(),
                };
            }
        };

        if resp.status != 200 {
            return ToolOutcome::Failed {
                reason: format!("Economy currency API returned HTTP {}", resp.status),
            };
        }

        let parsed: CurrencyResponse = match serde_json::from_str(&resp.body) {
            Ok(p) => p,
            Err(err) => {
                return ToolOutcome::Failed {
                    reason: format!("Invalid currency response JSON: {err}"),
                };
            }
        };

        if account.user_id.is_none()
            && let Some(users_base) = &self.users_base_url
        {
            let mut who = PipelineRequest::new(
                Method::GET,
                format!("{users_base}/v1/users/authenticated"),
            );
            who.account_id = Some(account.account_id);
            who.security_token = account.security_token.clone();
            if let Ok(w_resp) = pipeline.execute(&who).await
                && w_resp.status == 200
                && let Ok(u) = serde_json::from_str::<AuthUserJson>(&w_resp.body)
            {
                account.user_id = Some(u.id);
            }
        }

        let mut pending = account.pending_robux;
        if let Some(uid) = account.user_id {
            let mut pending_req = PipelineRequest::new(
                Method::GET,
                format!(
                    "{}/v2/users/{uid}/transaction-totals?timeFrame=Month&transactionType=summary",
                    self.economy_base_url
                ),
            );
            pending_req.account_id = Some(account.account_id);
            pending_req.user_id = Some(uid);
            pending_req.security_token = account.security_token.clone();
            if let Ok(p_resp) = pipeline.execute(&pending_req).await
                && p_resp.status == 200
                && let Ok(summary) = serde_json::from_str::<PendingSummaryResponse>(&p_resp.body)
            {
                pending = Some(summary.pending_robux_total);
            }
        }

        account.robux_balance = Some(parsed.robux);
        account.pending_robux = pending;

        if let Some(store) = vault
            && let Err(err) = store.upsert_atomic(account.clone()).await
        {
            return ToolOutcome::Failed {
                reason: format!("Fetched Robux but failed saving vault: {}", err.message()),
            };
        }

        ToolOutcome::Success {
            summary: format!(
                "Robux: {} (Pending: {})",
                parsed.robux,
                pending.unwrap_or(0)
            ),
            data: Some(json!({
                "robux": parsed.robux,
                "pending_robux": pending.unwrap_or(0),
            })),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::AccountLoginSource;
    use crate::proxy::{ProxyAssignmentResolver, ProxyRoutingPolicy, ReqwestTransportFactory};
    use crate::region::{
        ContinueAnywayOnceToken, GeoIpObservation, LoginTouchpoint, ProbeTransport, RegionLoginGate,
        RegionVerdict,
    };
    use crate::security::{SecretString, VaultUnlockKey};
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
    async fn fetches_robux_and_pending_and_persists_to_vault()
    -> Result<(), Box<dyn std::error::Error>> {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/user/currency"))
            .respond_with(ResponseTemplate::new(200).set_body_string(r#"{"robux":4200}"#))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v2/users/777/transaction-totals"))
            .respond_with(
                ResponseTemplate::new(200).set_body_string(r#"{"pendingRobuxTotal":350}"#),
            )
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

        let dir = tempdir()?;
        let store = AtomicVaultStore::open_or_create(
            dir.path().join("vault.samv"),
            VaultUnlockKey::OsKeyringDek(Zeroizing::new([0x33u8; 32])),
            true,
            6,
        )?;

        let mut acc = AccountRecord::new("rich_player", AccountLoginSource::Cookie);
        acc.user_id = Some(777);
        acc.security_token = Some(SecretString::new("valid-cookie-value"));

        let tool = CheckRobuxTool::new(server.uri());
        let outcome = tool.execute(&pipeline, Some(&store), None, &mut acc).await;
        assert!(outcome.is_success());
        assert_eq!(acc.robux_balance, Some(4_200));
        assert_eq!(acc.pending_robux, Some(350));

        let saved = store.get(acc.account_id).await?.ok_or("expected saved account")?;
        assert_eq!(saved.robux_balance, Some(4_200));
        Ok(())
    }
}
