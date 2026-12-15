//! `TwoFactorConfigTool`: manages Authenticator TOTP, Email, SMS, and Passkey 2FA configuration.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-15): Propagate InteractiveChallengeRequired on enable-verify and disable_method and surface exact Roblox error details.
//! - 1.0.1 (2026-12-13): Delegate 2FA metadata and JSON DTO parsing to two_factor_models.
//! - 1.0.0 (2026-12-13): Initial TwoFactorConfigTool supporting Authenticator enable+verify, disable, and Passkey status check.

use crate::account::AccountRecord;
use crate::diagnostics::StructuredAuditLogger;
use crate::error::ErrorCode;
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::{
    PipelineRequest, RobloxHttpPipeline, extract_roblox_error_detail,
};
use crate::security::SecretString;
use crate::storage::VaultRepository;
use crate::tools::two_factor_models::{
    EnableAuthSetupJson, TWO_FACTOR_CONFIG_META, TwoFactorConfigSummary, parse_two_factor_summary,
};
use crate::tools::{AccountPinGuard, ToolOutcome, enforce_credential_requirement};
use crate::totp::TotpOrBackupResolver;
use reqwest::Method;
use serde_json::json;

/// Manages 2FA configuration with automatic PIN unlock and vault secret persistence.
pub struct TwoFactorConfigTool {
    twostep_base_url: String,
    pin_guard: AccountPinGuard,
}

impl TwoFactorConfigTool {
    /// Creates a new `TwoFactorConfigTool` targeting `twostep_base_url` and `auth_base_url`.
    pub fn new(twostep_base_url: impl Into<String>, auth_base_url: impl Into<String>) -> Self {
        Self {
            twostep_base_url: twostep_base_url.into().trim_end_matches('/').to_owned(),
            pin_guard: AccountPinGuard::new(auth_base_url),
        }
    }

    /// Reads active 2FA methods including Authenticator, Email, SMS, and Passkey/SecurityKey.
    pub async fn fetch_configuration<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        audit_logger: Option<&StructuredAuditLogger>,
        account: &AccountRecord,
    ) -> Result<TwoFactorConfigSummary, ToolOutcome> {
        if let Err(popup) =
            enforce_credential_requirement(&TWO_FACTOR_CONFIG_META, account, audit_logger)
        {
            return Err(ToolOutcome::WarningPopup(popup));
        }
        let Some(uid) = account.user_id else {
            return Err(ToolOutcome::Failed {
                reason: "Account user_id is missing; run Check Live first".to_owned(),
            });
        };

        let mut req = PipelineRequest::new(
            Method::GET,
            format!("{}/v1/users/{uid}/configuration", self.twostep_base_url),
        );
        req.account_id = Some(account.account_id);
        req.user_id = Some(uid);
        req.security_token = account.security_token.clone();

        let resp = pipeline
            .execute(&req)
            .await
            .map_err(|err| ToolOutcome::Failed {
                reason: err.message().to_owned(),
            })?;
        if resp.status != 200 {
            return Err(ToolOutcome::Failed {
                reason: format!("2FA configuration lookup returned HTTP {}", resp.status),
            });
        }

        parse_two_factor_summary(&resp.body).map_err(|reason| ToolOutcome::Failed { reason })
    }

    /// Enables Authenticator 2FA (`enable` -> `enable-verify`) and atomically saves the new
    /// Base32 `totp_secret` into `vault`. Automatically unlocks the account PIN if provided.
    pub async fn enable_authenticator<R: RegionLoginGate, V: VaultRepository>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        vault: Option<&V>,
        audit_logger: Option<&StructuredAuditLogger>,
        account: &mut AccountRecord,
        account_pin: Option<&SecretString>,
    ) -> ToolOutcome {
        if let Err(popup) =
            enforce_credential_requirement(&TWO_FACTOR_CONFIG_META, account, audit_logger)
        {
            return ToolOutcome::WarningPopup(popup);
        }
        let Some(uid) = account.user_id else {
            return ToolOutcome::Failed {
                reason: "Account user_id is missing; run Check Live first".to_owned(),
            };
        };

        if let Some(pin) = account_pin
            && let Err(err) = self.pin_guard.unlock(pipeline, account, pin).await
        {
            return ToolOutcome::Failed {
                reason: format!("Failed to unlock account PIN: {}", err.message()),
            };
        }

        let mut enable_req = PipelineRequest::new(
            Method::POST,
            format!(
                "{}/v1/users/{uid}/configuration/authenticator/enable",
                self.twostep_base_url
            ),
        );
        enable_req.account_id = Some(account.account_id);
        enable_req.user_id = Some(uid);
        enable_req.security_token = account.security_token.clone();
        enable_req.totp_secret = account.totp_secret.clone();
        enable_req.json_body = Some(json!({}));

        let enable_resp = match pipeline.execute(&enable_req).await {
            Ok(r) => r,
            Err(err) if err.code() == ErrorCode::InteractiveChallengeRequired => {
                return ToolOutcome::InteractiveChallengeRequired {
                    reason: err.message().to_owned(),
                    fallback_url: Some("https://www.roblox.com/my/account#!/security".to_owned()),
                };
            }
            Err(err) => {
                return ToolOutcome::Failed {
                    reason: err.message().to_owned(),
                };
            }
        };
        if enable_resp.status != 200 {
            let detail = extract_roblox_error_detail(&enable_resp.body)
                .map(|d| format!(" — {d}"))
                .unwrap_or_default();
            return ToolOutcome::Failed {
                reason: format!(
                    "Authenticator enable request rejected (HTTP {}){detail}",
                    enable_resp.status
                ),
            };
        }

        let setup: EnableAuthSetupJson = match serde_json::from_str(&enable_resp.body) {
            Ok(s) => s,
            Err(err) => {
                return ToolOutcome::Failed {
                    reason: format!("Invalid authenticator setup JSON: {err}"),
                };
            }
        };
        let (Some(setup_token), Some(manual_key)) = (setup.setup_token, setup.manual_entry_key)
        else {
            return ToolOutcome::Failed {
                reason: "Authenticator enable response omitted setupToken or manualEntryKey"
                    .to_owned(),
            };
        };

        let new_secret = SecretString::new(manual_key);
        let code = match TotpOrBackupResolver::resolve(&new_secret) {
            Ok(resolved) => resolved.code,
            Err(err) => {
                return ToolOutcome::Failed {
                    reason: format!("Generated TOTP verification code failed: {}", err.message()),
                };
            }
        };

        let mut verify_req = PipelineRequest::new(
            Method::POST,
            format!(
                "{}/v1/users/{uid}/configuration/authenticator/enable-verify",
                self.twostep_base_url
            ),
        );
        verify_req.account_id = Some(account.account_id);
        verify_req.user_id = Some(uid);
        verify_req.security_token = account.security_token.clone();
        verify_req.json_body = Some(json!({
            "setupToken": setup_token,
            "code": code,
        }));

        let verify_resp = match pipeline.execute(&verify_req).await {
            Ok(r) => r,
            Err(err) if err.code() == ErrorCode::InteractiveChallengeRequired => {
                return ToolOutcome::InteractiveChallengeRequired {
                    reason: err.message().to_owned(),
                    fallback_url: Some("https://www.roblox.com/my/account#!/security".to_owned()),
                };
            }
            Err(err) => {
                return ToolOutcome::Failed {
                    reason: err.message().to_owned(),
                };
            }
        };
        if verify_resp.status != 200 {
            let detail = extract_roblox_error_detail(&verify_resp.body)
                .map(|d| format!(" — {d}"))
                .unwrap_or_default();
            return ToolOutcome::Failed {
                reason: format!(
                    "Authenticator enable-verify rejected (HTTP {}){detail}",
                    verify_resp.status
                ),
            };
        }

        account.totp_secret = Some(new_secret);
        if let Some(store) = vault
            && let Err(err) = store.upsert_atomic(account.clone()).await
        {
            return ToolOutcome::Failed {
                reason: format!(
                    "Enabled Authenticator 2FA on Roblox but failed saving new secret to vault: {}",
                    err.message()
                ),
            };
        }

        ToolOutcome::Success {
            summary: "Authenticator 2FA enabled and TOTP secret saved to vault".to_owned(),
            data: Some(json!({ "authenticator_enabled": true })),
        }
    }

    /// Disables the specified 2FA method (`"authenticator"`, `"email"`, or `"sms"`).
    pub async fn disable_method<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        audit_logger: Option<&StructuredAuditLogger>,
        account: &AccountRecord,
        method_segment: &str,
    ) -> ToolOutcome {
        if let Err(popup) =
            enforce_credential_requirement(&TWO_FACTOR_CONFIG_META, account, audit_logger)
        {
            return ToolOutcome::WarningPopup(popup);
        }
        let Some(uid) = account.user_id else {
            return ToolOutcome::Failed {
                reason: "Account user_id is missing; run Check Live first".to_owned(),
            };
        };

        let mut req = PipelineRequest::new(
            Method::POST,
            format!(
                "{}/v1/users/{uid}/configuration/{method_segment}/disable",
                self.twostep_base_url
            ),
        );
        req.account_id = Some(account.account_id);
        req.user_id = Some(uid);
        req.security_token = account.security_token.clone();
        req.totp_secret = account.totp_secret.clone();
        req.json_body = Some(json!({}));

        match pipeline.execute(&req).await {
            Ok(resp) if resp.status == 200 => ToolOutcome::Success {
                summary: format!("Disabled '{method_segment}' two-step verification"),
                data: Some(json!({ "disabled": method_segment })),
            },
            Ok(resp) => {
                let detail = extract_roblox_error_detail(&resp.body)
                    .map(|d| format!(" — {d}"))
                    .unwrap_or_default();
                ToolOutcome::Failed {
                    reason: format!("Disable 2FA returned HTTP {}{detail}", resp.status),
                }
            }
            Err(err) if err.code() == ErrorCode::InteractiveChallengeRequired => {
                ToolOutcome::InteractiveChallengeRequired {
                    reason: err.message().to_owned(),
                    fallback_url: Some("https://www.roblox.com/my/account#!/security".to_owned()),
                }
            }
            Err(err) => ToolOutcome::Failed {
                reason: err.message().to_owned(),
            },
        }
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
    async fn unlocks_pin_enables_totp_and_saves_secret_to_vault()
    -> Result<(), Box<dyn std::error::Error>> {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/account/pin/unlock"))
            .respond_with(ResponseTemplate::new(200).set_body_string(r#"{"unlockedUntil":300}"#))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/v1/users/101/configuration/authenticator/enable"))
            .respond_with(ResponseTemplate::new(200).set_body_string(
                r#"{"setupToken":"setup-xyz","manualEntryKey":"JBSWY3DPEHPK3PXP"}"#,
            ))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/v1/users/101/configuration/authenticator/enable-verify"))
            .respond_with(ResponseTemplate::new(200).set_body_string("{}"))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v1/users/101/configuration"))
            .respond_with(ResponseTemplate::new(200).set_body_string(
                r#"{"primaryMediaType":"Authenticator","methods":[{"mediaType":"Authenticator","enabled":true},{"mediaType":"SecurityKey","enabled":true}]}"#,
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
        let dir = tempdir()?;
        let store = AtomicVaultStore::open_or_create(
            dir.path().join("vault.samv"),
            VaultUnlockKey::OsKeyringDek(Zeroizing::new([0x12u8; 32])),
            true,
            6,
        )?;
        let mut acc = AccountRecord::new("sec_user", AccountLoginSource::Cookie);
        acc.user_id = Some(101);
        acc.security_token = Some(SecretString::new("cookie-sec"));

        let tool = TwoFactorConfigTool::new(server.uri(), server.uri());
        let pin = SecretString::new("1234");
        let outcome = tool
            .enable_authenticator(&pipeline, Some(&store), None, &mut acc, Some(&pin))
            .await;
        assert!(outcome.is_success());
        assert_eq!(
            acc.totp_secret.as_ref().map(SecretString::expose_secret),
            Some("JBSWY3DPEHPK3PXP")
        );

        let cfg = tool
            .fetch_configuration(&pipeline, None, &acc)
            .await
            .map_err(|e| format!("{e:?}"))?;
        assert!(cfg.authenticator_enabled);
        assert!(cfg.passkey_enabled);
        Ok(())
    }
}
