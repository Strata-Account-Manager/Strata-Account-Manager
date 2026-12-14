//! `ChangeDisplayNameTool`: updates Roblox account display name (supporting batch template variables) and persists to vault.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-14): Propagate InteractiveChallengeRequired with Roblox account info fallback URL.
//! - 1.0.1 (2026-12-14): Integrate DisplayNameTemplate variable expansion for batch renaming, auto-resolve missing user_id via users/authenticated, and return detailed Roblox API error reasons.
//! - 1.0.0 (2026-12-13): Initial ChangeDisplayNameTool invoking PATCH users/v1/users/{id}/display-names.

use crate::account::AccountRecord;
use crate::diagnostics::StructuredAuditLogger;
use crate::error::ErrorCode;
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::{PipelineRequest, RobloxHttpPipeline};
use crate::storage::VaultRepository;
use crate::tools::{
    CredentialRequirement, DisplayNameTemplate, ToolCategory, ToolMetadata, ToolOutcome,
    enforce_credential_requirement,
};
use reqwest::Method;
use serde::Deserialize;
use serde_json::json;

/// Static metadata for `ChangeDisplayNameTool`.
pub const CHANGE_DISPLAY_NAME_META: ToolMetadata = ToolMetadata {
    id: "change_display_name",
    name: "Change Display Name",
    description: "Batch-renames public Roblox display names with dynamic variables like [random_char], [random_num], [random_word], and [index].",
    category: ToolCategory::AccountSecurity,
    supports_batch: true,
    credential_requirement: CredentialRequirement::RequiresCookie,
};

#[derive(Debug, Deserialize)]
struct AuthMeJson {
    id: u64,
}

#[derive(Debug, Deserialize)]
struct RobloxErrBody {
    #[serde(default)]
    errors: Vec<RobloxErrItem>,
}

#[derive(Debug, Deserialize)]
struct RobloxErrItem {
    #[serde(default)]
    message: String,
    #[serde(rename = "userFacingMessage", default)]
    user_facing_message: String,
}

/// Updates an account's display name through [`RobloxHttpPipeline`].
pub struct ChangeDisplayNameTool {
    users_base_url: String,
}

impl ChangeDisplayNameTool {
    /// Creates a new `ChangeDisplayNameTool` targeting `users_base_url`.
    pub fn new(users_base_url: impl Into<String>) -> Self {
        Self {
            users_base_url: users_base_url.into().trim_end_matches('/').to_owned(),
        }
    }

    /// Patches the display name for `account` using a literal name or template string (`batch_index = 1`).
    pub async fn execute<R: RegionLoginGate, V: VaultRepository>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        vault: Option<&V>,
        audit_logger: Option<&StructuredAuditLogger>,
        account: &mut AccountRecord,
        new_display_name: &str,
    ) -> ToolOutcome {
        self.execute_with_index(pipeline, vault, audit_logger, account, new_display_name, 1)
            .await
    }

    /// Patches the display name for `account`, expanding `[random_char]`, `[random_num]`, `[index]`, etc.
    pub async fn execute_with_index<R: RegionLoginGate, V: VaultRepository>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        vault: Option<&V>,
        audit_logger: Option<&StructuredAuditLogger>,
        account: &mut AccountRecord,
        template_or_name: &str,
        batch_index: usize,
    ) -> ToolOutcome {
        if let Err(popup) =
            enforce_credential_requirement(&CHANGE_DISPLAY_NAME_META, account, audit_logger)
        {
            return ToolOutcome::WarningPopup(popup);
        }

        let resolved_name =
            match DisplayNameTemplate::render(template_or_name, &account.username, batch_index) {
                Ok(n) => n,
                Err(err) => {
                    return ToolOutcome::Failed {
                        reason: err.message().to_owned(),
                    };
                }
            };

        let uid = match account.user_id {
            Some(id) if id > 0 => id,
            _ => match self.resolve_authenticated_uid(pipeline, account).await {
                Some(id) => {
                    account.user_id = Some(id);
                    id
                }
                None => {
                    return ToolOutcome::Failed {
                        reason: "Could not resolve account user_id; run Check Live first".to_owned(),
                    };
                }
            },
        };

        let mut req = PipelineRequest::new(
            Method::PATCH,
            format!("{}/v1/users/{uid}/display-names", self.users_base_url),
        );
        req.account_id = Some(account.account_id);
        req.user_id = Some(uid);
        req.security_token = account.security_token.clone();
        req.totp_secret = account.totp_secret.clone();
        req.json_body = Some(json!({ "newDisplayName": resolved_name }));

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
            let reason_detail = extract_roblox_error(&resp.body);
            return ToolOutcome::Failed {
                reason: match reason_detail {
                    Some(msg) => format!("HTTP {} for '{resolved_name}': {msg}", resp.status),
                    None => format!(
                        "Display name update to '{resolved_name}' rejected with HTTP {}",
                        resp.status
                    ),
                },
            };
        }

        account.display_name = Some(resolved_name.clone());
        if let Some(store) = vault
            && let Err(err) = store.upsert_atomic(account.clone()).await
        {
            return ToolOutcome::Failed {
                reason: format!("Display name updated to '{resolved_name}' but failed saving vault: {}", err.message()),
            };
        }

        ToolOutcome::Success {
            summary: format!("Display name updated to '{resolved_name}'"),
            data: Some(json!({ "display_name": resolved_name })),
        }
    }

    async fn resolve_authenticated_uid<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        account: &AccountRecord,
    ) -> Option<u64> {
        let mut req = PipelineRequest::new(
            Method::GET,
            format!("{}/v1/users/authenticated", self.users_base_url),
        );
        req.account_id = Some(account.account_id);
        req.security_token = account.security_token.clone();
        let resp = pipeline.execute(&req).await.ok()?;
        if resp.status != 200 {
            return None;
        }
        serde_json::from_str::<AuthMeJson>(&resp.body).ok().map(|u| u.id)
    }
}

fn extract_roblox_error(body: &str) -> Option<String> {
    let parsed = serde_json::from_str::<RobloxErrBody>(body).ok()?;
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
