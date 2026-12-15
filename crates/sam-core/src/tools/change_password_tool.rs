//! `ChangePasswordTool`: batch-capable password changer supporting variable templates,
//! manual current-password prompts for cookie/session accounts, 2FA replay, and atomic persistence.
//!
//! @version 1.0.3
//! Changelog:
//! - 1.0.3 (2026-12-15): Stamp cookie_updated_utc and last_used_utc when password change rotates the session cookie so Multi-Device Sync propagates fresh credentials immediately.
//! - 1.0.2 (2026-12-14): Enable batch mode, integrate PasswordTemplate variables, allow current-password override for Cookie/QuickLogin accounts, and persist updated password + rotated cookie atomically.
//! - 1.0.1 (2026-12-14): Mark ChangePasswordTool as single-account only for safe per-account password updates.
//! - 1.0.0 (2026-12-13): Initial ChangePasswordTool enforcing password login-source warning popup and atomic vault persistence.

use crate::account::{AccountLoginSource, AccountRecord};
use crate::diagnostics::StructuredAuditLogger;
use crate::error::ErrorCode;
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::{PipelineRequest, RobloxHttpPipeline};
use crate::security::SecretString;
use crate::storage::VaultRepository;
use crate::tools::{
    CredentialRequirement, PasswordTemplate, ToolCategory, ToolMetadata, ToolOutcome,
    enforce_credential_requirement,
};
use reqwest::Method;
use serde::Deserialize;
use serde_json::json;

/// Static metadata for `ChangePasswordTool`.
pub const CHANGE_PASSWORD_META: ToolMetadata = ToolMetadata {
    id: "change_password",
    name: "Change Password",
    description: "Batch-changes passwords with dynamic variables, prompts for old password on cookie accounts, handles 2FA verification, and saves rotated credentials.",
    category: ToolCategory::AccountSecurity,
    supports_batch: true,
    credential_requirement: CredentialRequirement::RequiresCookie,
};

#[derive(Debug, Deserialize)]
struct RobloxErrEnvelope {
    #[serde(default)]
    errors: Vec<RobloxErrEntry>,
}

#[derive(Debug, Deserialize)]
struct RobloxErrEntry {
    #[serde(default)]
    message: String,
    #[serde(rename = "userFacingMessage", default)]
    user_facing_message: String,
}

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

    /// Changes `account`'s password to `new_password` using its stored password.
    pub async fn execute<R: RegionLoginGate, V: VaultRepository>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        vault: Option<&V>,
        audit_logger: Option<&StructuredAuditLogger>,
        account: &mut AccountRecord,
        new_password: &SecretString,
    ) -> ToolOutcome {
        self.execute_with_options(
            pipeline,
            vault,
            audit_logger,
            account,
            new_password.expose_secret(),
            None,
            1,
        )
        .await
    }

    /// Changes `account`'s password using a literal password or variable template (`batch_index`),
    /// accepting `current_password_override` when the account has no saved vault password.
    #[allow(clippy::too_many_arguments)]
    pub async fn execute_with_options<R: RegionLoginGate, V: VaultRepository>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        vault: Option<&V>,
        audit_logger: Option<&StructuredAuditLogger>,
        account: &mut AccountRecord,
        new_password_template: &str,
        current_password_override: Option<&SecretString>,
        batch_index: usize,
    ) -> ToolOutcome {
        if let Err(popup) =
            enforce_credential_requirement(&CHANGE_PASSWORD_META, account, audit_logger)
        {
            return ToolOutcome::WarningPopup(popup);
        }

        let resolved_new_pw = match PasswordTemplate::render(
            new_password_template,
            &account.username,
            batch_index,
        ) {
            Ok(p) => SecretString::new(p),
            Err(err) => {
                return ToolOutcome::Failed {
                    reason: err.message().to_owned(),
                };
            }
        };

        let Some(cookie) = account.security_token.clone() else {
            return ToolOutcome::Failed {
                reason: "Account requires an active .ROBLOSECURITY session cookie to change password"
                    .to_owned(),
            };
        };
        let current_password = current_password_override
            .filter(|p| !p.is_empty())
            .or_else(|| account.password.as_ref().filter(|p| !p.is_empty()));
        let Some(current_password) = current_password else {
            return ToolOutcome::Failed {
                reason: "Current password is required for accounts signed in without a saved password. Enter the current password and try again."
                    .to_owned(),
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
        req.extra_headers
            .push(("Origin".to_owned(), "https://www.roblox.com".to_owned()));
        req.extra_headers.push((
            "Referer".to_owned(),
            "https://www.roblox.com/my/account".to_owned(),
        ));
        req.json_body = Some(json!({
            "currentPassword": current_password.expose_secret(),
            "newPassword": resolved_new_pw.expose_secret(),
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
            let detail = extract_roblox_error(&resp.body);
            return ToolOutcome::Failed {
                reason: match detail {
                    Some(msg) => format!("Password change rejected (HTTP {}): {msg}", resp.status),
                    None => format!("Password change rejected with HTTP {}", resp.status),
                },
            };
        }

        account.password = Some(resolved_new_pw);
        if account.login_source != AccountLoginSource::UserPass {
            account.login_source = AccountLoginSource::UserPass;
        }
        let cookie_rotated = resp.rotated_security_token.is_some();
        if let Some(new_cookie) = resp.rotated_security_token {
            account.security_token = Some(new_cookie);
            let now = chrono::Utc::now();
            account.cookie_updated_utc = Some(now);
            account.last_used_utc = Some(now);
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
                "Password changed and saved to vault (session cookie rotated: {cookie_rotated})"
            ),
            data: Some(json!({ "cookie_rotated": cookie_rotated })),
        }
    }
}

fn extract_roblox_error(body: &str) -> Option<String> {
    let parsed = serde_json::from_str::<RobloxErrEnvelope>(body).ok()?;
    parsed.errors.into_iter().find_map(|e| {
        if !e.user_facing_message.is_empty() {
            Some(e.user_facing_message)
        } else if !e.message.is_empty() {
            Some(e.message)
        } else {
            None
        }
    })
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

        // Cookie-only account without current_password_override fails clearly asking for old password,
        // and succeeds when current_password_override is supplied, persisting the new password into vault.
        let mut cookie_acc = AccountRecord::new("cookie_user", AccountLoginSource::Cookie);
        cookie_acc.security_token = Some(SecretString::new("ck-1"));
        let missing_old = tool
            .execute(&pipeline, Some(&store), None, &mut cookie_acc, &new_pw)
            .await;
        assert!(!missing_old.is_success());

        let old_pw = SecretString::new("ManualOldPass!99");
        let cookie_ok = tool
            .execute_with_options(
                &pipeline,
                Some(&store),
                None,
                &mut cookie_acc,
                "NewTpl![random_num:4]",
                Some(&old_pw),
                1,
            )
            .await;
        assert!(cookie_ok.is_success());
        assert_eq!(cookie_acc.login_source, AccountLoginSource::UserPass);
        assert!(cookie_acc.password.is_some());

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
