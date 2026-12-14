//! Account health evaluator cross-checking authenticated identity and ban status.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-14): Classify HTTP 404 on users/{id} as BannedPermanent and 200+isBanned=true as BannedTemporary by default.
//! - 1.0.0 (2026-12-13): Initial AccountHealthEvaluator verifying users/authenticated plus users/{id} isBanned check.

use crate::account::{AccountHealthStatus, AccountRecord};
use crate::error::{SamError, SamResult};
use crate::region::{ContinueAnywayOnceToken, LoginTouchpoint, RegionLoginGate};
use crate::roblox_api::pipeline::{PipelineRequest, RobloxHttpPipeline};
use reqwest::Method;
use serde::{Deserialize, Serialize};

/// Verified Roblox identity returned by `users/v1/users/authenticated`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthenticatedUserProfile {
    /// Numeric Roblox user ID.
    pub user_id: u64,
    /// Canonical Roblox username.
    pub username: String,
    /// Roblox display name.
    pub display_name: String,
}

/// Complete outcome produced by [`AccountHealthEvaluator::evaluate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountHealthReport {
    /// Evaluated health status (distinguishes valid, expired, temporary ban, permanent ban).
    pub status: AccountHealthStatus,
    /// Verified profile metadata when the session authenticated.
    pub profile: Option<AuthenticatedUserProfile>,
    /// Redacted English diagnostic detail.
    pub detail: String,
}

#[derive(Debug, Deserialize)]
struct AuthenticatedUserJson {
    id: u64,
    name: String,
    #[serde(rename = "displayName", default)]
    display_name: String,
}

#[derive(Debug, Deserialize)]
struct PublicUserInfoJson {
    #[serde(rename = "isBanned", default)]
    is_banned: bool,
    #[serde(rename = "banType", default)]
    ban_type: Option<String>,
}

/// Evaluates session validity and moderation ban state through [`RobloxHttpPipeline`].
pub struct AccountHealthEvaluator {
    users_base_url: String,
}

impl AccountHealthEvaluator {
    /// Creates a new evaluator targeting `users_base_url` (e.g., `https://users.roblox.com`).
    pub fn new(users_base_url: impl Into<String>) -> Self {
        Self {
            users_base_url: users_base_url.into().trim_end_matches('/').to_owned(),
        }
    }

    /// Evaluates cookie health and cross-checks `users/v1/users/{id}` so banned accounts are
    /// never misclassified as [`AccountHealthStatus::Valid`].
    pub async fn evaluate<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        account: &AccountRecord,
        touchpoint: Option<LoginTouchpoint>,
        vn_override: Option<ContinueAnywayOnceToken>,
    ) -> SamResult<AccountHealthReport> {
        let Some(cookie) = account.security_token.clone() else {
            return Ok(AccountHealthReport {
                status: AccountHealthStatus::InvalidCredentials,
                profile: None,
                detail: "Account has no stored .ROBLOSECURITY session cookie".to_owned(),
            });
        };

        let mut auth_req = PipelineRequest::new(
            Method::GET,
            format!("{}/v1/users/authenticated", self.users_base_url),
        );
        auth_req.account_id = Some(account.account_id);
        auth_req.user_id = account.user_id;
        auth_req.security_token = Some(cookie.clone());
        auth_req.totp_secret = account.totp_secret.clone();
        auth_req.login_touchpoint = touchpoint;
        auth_req.vietnam_override = vn_override;

        let auth_resp = pipeline.execute(&auth_req).await?;
        match auth_resp.status {
            401 => {
                return Ok(AccountHealthReport {
                    status: AccountHealthStatus::InvalidCredentials,
                    profile: None,
                    detail: "Session cookie expired or rejected (HTTP 401)".to_owned(),
                });
            }
            429 => {
                return Ok(AccountHealthReport {
                    status: AccountHealthStatus::RateLimited,
                    profile: None,
                    detail: "Roblox rate-limited authentication check (HTTP 429)".to_owned(),
                });
            }
            200 => {}
            other => {
                return Ok(AccountHealthReport {
                    status: AccountHealthStatus::Error,
                    profile: None,
                    detail: format!("Unexpected HTTP {other} from users/authenticated"),
                });
            }
        }

        let user: AuthenticatedUserJson = serde_json::from_str(&auth_resp.body).map_err(|err| {
            SamError::roblox_api(format!("Failed to parse users/authenticated JSON: {err}"))
        })?;
        let profile = AuthenticatedUserProfile {
            user_id: user.id,
            username: user.name,
            display_name: user.display_name,
        };

        // Cross-check public user profile so banned accounts never revert to Valid.
        let mut info_req = PipelineRequest::new(
            Method::GET,
            format!("{}/v1/users/{}", self.users_base_url, profile.user_id),
        );
        info_req.account_id = Some(account.account_id);
        info_req.user_id = Some(profile.user_id);
        info_req.security_token = Some(cookie);

        let info_resp = pipeline.execute(&info_req).await?;
        if info_resp.status == 404 {
            return Ok(AccountHealthReport {
                status: AccountHealthStatus::BannedPermanent,
                profile: Some(profile),
                detail: "Account is permanently terminated (users profile returned HTTP 404)"
                    .to_owned(),
            });
        }
        if info_resp.status == 200
            && let Ok(info) = serde_json::from_str::<PublicUserInfoJson>(&info_resp.body)
            && info.is_banned
        {
            let status = classify_ban_type(info.ban_type.as_deref());
            return Ok(AccountHealthReport {
                status,
                profile: Some(profile),
                detail: match status {
                    AccountHealthStatus::BannedTemporary => {
                        "Account is temporarily moderated".to_owned()
                    }
                    _ => "Account is permanently terminated".to_owned(),
                },
            });
        }

        Ok(AccountHealthReport {
            status: AccountHealthStatus::Valid,
            profile: Some(profile),
            detail: "Session is healthy and active".to_owned(),
        })
    }
}

fn classify_ban_type(raw: Option<&str>) -> AccountHealthStatus {
    match raw.unwrap_or_default().trim().to_ascii_lowercase().as_str() {
        "permanent" | "terminated" | "deleted" | "accountdeleted" => {
            AccountHealthStatus::BannedPermanent
        }
        _ => AccountHealthStatus::BannedTemporary,
    }
}
