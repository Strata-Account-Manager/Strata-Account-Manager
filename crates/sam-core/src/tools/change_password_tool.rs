//! `ChangePasswordTool`: changes account password with 2FA replay, cookie capture, and login-source guard.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-14): Mark ChangePasswordTool as single-account only for safe per-account password updates.
//! - 1.0.0 (2026-12-13): Initial ChangePasswordTool enforcing password login-source warning popup and atomic vault persistence.

use crate::account::AccountRecord;
use crate::diagnostics::StructuredAuditLogger;
use crate::error::ErrorCode;
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::{PipelineRequest, RobloxHttpPipeline};
use crate::security::SecretString;
use crate::storage::VaultRepository;
use crate::tools::{
    CredentialRequirement, ToolCategory, ToolMetadata, ToolOutcome, enforce_credential_requirement,
};
use reqwest::Method;
use serde_json::json;

/// Static metadata for `ChangePasswordTool`.
pub const CHANGE_PASSWORD_META: ToolMetadata = ToolMetadata {
    id: "change_password",
    name: "Change Password",
    description: "Changes the account password, replays 2FA challenges, and atomically saves both the new password and rotated cookie.",
    category: ToolCategory::AccountSecurity,
    supports_batch: false,
    credential_requirement: CredentialRequirement::RequiresUserPassPassword,
};

/// Updates an account's password via `POST /v2/user/passwords/change` and persists rotated secrets.
pub struct ChangePasswordTool {
    auth_base_url: String,
}

impl ChangePasswordTool {
    /// Creates a new `ChangePasswordTool` targeting `auth_base_url`.
    pub fn new(auth_base_url: impl Into<String>) -> Self {
        Self {
            auth_base_url: auth_base_url.into().trim_end_matches('/').to_owned(),
        }
    }

    /// Changes `account`'s password to `new_password` and persists both the new password and the
    /// newly rotated `.ROBLOSECURITY` cookie atomically into `vault`.
    pub async fn execute<R: RegionLoginGate, V: VaultRepository>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        vault: Option<&V>,
        audit_logger: Option<&StructuredAuditLogger>,
        account: &mut AccountRecord,
        new_password: &SecretString,
    ) -> ToolOutcome {
        if let Err(popup) =
            enforce_credential_requirement(&CHANGE_PASSWORD_META, account, audit_logger)
        {
            return ToolOutcome::WarningPopup(popup);
        }

        if new_password.len() < 8 {
            return ToolOutcome::Failed {
                reason: "New password must be at least 8 characters long".to_owned(),
            };
        }
        let Some(cookie) = account.security_token.clone() else {
            return ToolOutcome::Failed {
                reason: "Account requires an active .ROBLOSECURITY session cookie to change password"
                    .to_owned(),
            };
        };
        let Some(current_password) = account.password.as_ref() else {
            return ToolOutcome::Failed {
                reason: "Current password is missing".to_owned(),
            };
        };

        let mut req = PipelineRequest::new(
            Method::POST,
            format!("{}/v2/user/passwords/change", self.auth_base_url),
        );
        req.account_id = Some(account.account_id);
        req.user_id = account.user_id;
        req.security_token = Some(cookie);
        req.totp_secret = account.totp_secret.clone();
        req.json_body = Some(json!({
            "currentPassword": current_password.expose_secret(),
            "newPassword": new_password.expose_secret(),
        }));

        let resp = match pipeline.execute(&req).await {
            Ok(r) => r,
            Err(err) if err.code() == ErrorCode::InteractiveChallengeRequired => {
                return ToolOutcome::InteractiveChallengeRequired {
                    reason: err.message().to_owned(),
                    fallback_url: Some("https://www.roblox.com/my/account#!/info".to_owned()),
                };
            }
            Err(err) => {
                return ToolOutcome::Failed {
                    reason: err.message().to_owned(),
                };
            }
        };

        if resp.status != 200 {
            return ToolOutcome::Failed {
                reason: format!("Password change rejected with HTTP {}", resp.status),
            };
        }

        account.password = Some(new_password.clone());
        let cookie_rotated = resp.rotated_security_token.is_some();
        if let Some(new_cookie) = resp.rotated_security_token {
            account.security_token = Some(new_cookie);
        }

        if let Some(store) = vault
            && let Err(err) = store.upsert_atomic(account.clone()).await
        {
            return ToolOutcome::Failed {
                reason: format!(
                    "Password changed on Roblox but failed saving updated vault: {}",
                    err.message()
                ),
            };
        }

        ToolOutcome::Success {
            summary: format!(
                "Password changed successfully (session cookie rotated: {cookie_rotated})"
            ),
            data: Some(json!({ "cookie_rotated": cookie_rotated })),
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
    async fn warns_on_cookie_account_and_persists_new_password_and_rotated_cookie_for_userpass()
    -> Result<(), Box<dyn std::error::Error>> {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v2/user/passwords/change"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("set-cookie", ".ROBLOSECURITY=rotated-after-pw-change; Path=/")
                    .set_body_string("{}"),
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
            VaultUnlockKey::OsKeyringDek(Zeroizing::new([0x55u8; 32])),
            true,
            6,
        )?;
        let tool = ChangePasswordTool::new(server.uri());
        let new_pw = SecretString::new("BrandNewPass!2026");

        // Cookie-only account MUST trigger WarningPopup immediately.
        let mut cookie_acc = AccountRecord::new("cookie_user", AccountLoginSource::Cookie);
        cookie_acc.security_token = Some(SecretString::new("ck-1"));
        let warned = tool
            .execute(&pipeline, Some(&store), None, &mut cookie_acc, &new_pw)
            .await;
        assert!(warned.is_warning_popup());

        // UserPass account saves BOTH new password and rotated cookie atomically.
        let mut up_acc = AccountRecord::new("up_user", AccountLoginSource::UserPass);
        up_acc.password = Some(SecretString::new("OldPass!2025"));
        up_acc.security_token = Some(SecretString::new("old-cookie"));
        let ok = tool
            .execute(&pipeline, Some(&store), None, &mut up_acc, &new_pw)
            .await;
        assert!(ok.is_success());

        let persisted = store.get(up_acc.account_id).await?.ok_or("missing saved acc")?;
        assert_eq!(
            persisted.password.as_ref().map(SecretString::expose_secret),
            Some("BrandNewPass!2026")
        );
        assert_eq!(
            persisted
                .security_token
                .as_ref()
                .map(SecretString::expose_secret),
            Some("rotated-after-pw-change")
        );
        Ok(())
    }
}
