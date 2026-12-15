//! `PublishGameTool`: checks activation eligibility and publishes a Universe with full 2FA replay.
//!
//! @version 1.0.3
//! Changelog:
//! - 1.0.3 (2026-12-15): Attach Creator Hub Origin/Referer headers on configuration PATCH fallback and surface Roblox error details cleanly.
//! - 1.0.2 (2026-12-14): Mark PublishGameTool as single-account only since universe publication is creator-specific.
//! - 1.0.1 (2026-12-14): Check maturityRated eligibility, link to live Creator Hub /experience-questionnaire, and send Origin/Referer headers.
//! - 1.0.0 (2026-12-13): Initial PublishGameTool handling activation-eligibility, activate POST, and PATCH configuration fallback.

use crate::account::AccountRecord;
use crate::diagnostics::StructuredAuditLogger;
use crate::error::ErrorCode;
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::{PipelineRequest, RobloxHttpPipeline};
use crate::tools::{
    CredentialRequirement, ToolCategory, ToolMetadata, ToolOutcome, enforce_credential_requirement,
};
use reqwest::Method;
use serde::Deserialize;
use serde_json::json;

/// Static metadata for `PublishGameTool`.
pub const PUBLISH_GAME_META: ToolMetadata = ToolMetadata {
    id: "publish_game",
    name: "Publish Experience (Public)",
    description: "Checks activation eligibility and publishes a Universe to Public with automatic 2FA replay.",
    category: ToolCategory::CreatorAndEconomy,
    supports_batch: false,
    credential_requirement: CredentialRequirement::RequiresCookie,
};

#[derive(Debug, Deserialize)]
struct EligibilityResponse {
    #[serde(rename = "isEligible", default = "default_true")]
    is_eligible: bool,
    #[serde(rename = "maturityRated", default)]
    maturity_rated: Option<bool>,
    #[serde(default)]
    reason: Option<String>,
}

const fn default_true() -> bool {
    true
}

/// Publishes a creator Universe to Public through [`RobloxHttpPipeline`].
pub struct PublishGameTool {
    develop_base_url: String,
}

impl PublishGameTool {
    /// Creates a new `PublishGameTool` targeting `develop_base_url`.
    pub fn new(develop_base_url: impl Into<String>) -> Self {
        Self {
            develop_base_url: develop_base_url.into().trim_end_matches('/').to_owned(),
        }
    }

    /// Publishes `universe_id`, checking eligibility and replaying 2FA across both `activate`
    /// and fallback `PATCH /configuration`.
    pub async fn execute<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        audit_logger: Option<&StructuredAuditLogger>,
        account: &AccountRecord,
        universe_id: u64,
    ) -> ToolOutcome {
        if let Err(popup) =
            enforce_credential_requirement(&PUBLISH_GAME_META, account, audit_logger)
        {
            return ToolOutcome::WarningPopup(popup);
        }

        // Step 1: Check activation eligibility if supported.
        let mut elig_req = PipelineRequest::new(
            Method::GET,
            format!(
                "{}/v1/universes/{universe_id}/activation-eligibility",
                self.develop_base_url
            ),
        );
        elig_req.account_id = Some(account.account_id);
        elig_req.user_id = account.user_id;
        elig_req.security_token = account.security_token.clone();

        if let Ok(elig_resp) = pipeline.execute(&elig_req).await
            && elig_resp.status == 200
            && let Ok(parsed) = serde_json::from_str::<EligibilityResponse>(&elig_resp.body)
            && (!parsed.is_eligible || parsed.maturity_rated == Some(false))
        {
            return ToolOutcome::InteractiveChallengeRequired {
                reason: parsed.reason.unwrap_or_else(|| {
                    "Experience requires Content Maturity questionnaire before Roblox allows publishing to Public".to_owned()
                }),
                fallback_url: Some(format!(
                    "https://create.roblox.com/dashboard/creations/experiences/{universe_id}/experience-questionnaire"
                )),
            };
        }

        // Step 2: Primary POST /activate (goes through pipeline with full CSRF + 2FA replay).
        let mut act_req = PipelineRequest::new(
            Method::POST,
            format!("{}/v1/universes/{universe_id}/activate", self.develop_base_url),
        );
        act_req.account_id = Some(account.account_id);
        act_req.user_id = account.user_id;
        act_req.security_token = account.security_token.clone();
        act_req.totp_secret = account.totp_secret.clone();
        act_req
            .extra_headers
            .push(("Origin".to_owned(), "https://create.roblox.com".to_owned()));
        act_req.extra_headers.push((
            "Referer".to_owned(),
            format!("https://create.roblox.com/dashboard/creations/experiences/{universe_id}/overview"),
        ));
        act_req.json_body = Some(json!({}));

        match pipeline.execute(&act_req).await {
            Ok(resp) if resp.status == 200 => {
                return ToolOutcome::Success {
                    summary: format!("Universe {universe_id} published to Public"),
                    data: Some(json!({ "universe_id": universe_id, "method": "activate" })),
                };
            }
            Err(err) if err.code() == ErrorCode::InteractiveChallengeRequired => {
                return ToolOutcome::InteractiveChallengeRequired {
                    reason: err.message().to_owned(),
                    fallback_url: Some(format!(
                        "https://create.roblox.com/dashboard/creations/experiences/{universe_id}/configure"
                    )),
                };
            }
            _ => {}
        }

        // Step 3: Fallback PATCH /configuration (also through pipeline with full CSRF + 2FA replay).
        let mut patch_req = PipelineRequest::new(
            Method::PATCH,
            format!(
                "{}/v2/universes/{universe_id}/configuration",
                self.develop_base_url
            ),
        );
        patch_req.account_id = Some(account.account_id);
        patch_req.user_id = account.user_id;
        patch_req.security_token = account.security_token.clone();
        patch_req.totp_secret = account.totp_secret.clone();
        patch_req
            .extra_headers
            .push(("Origin".to_owned(), "https://create.roblox.com".to_owned()));
        patch_req.extra_headers.push((
            "Referer".to_owned(),
            format!("https://create.roblox.com/dashboard/creations/experiences/{universe_id}/configure"),
        ));
        patch_req.json_body = Some(json!({ "privacyType": "Public" }));

        match pipeline.execute(&patch_req).await {
            Ok(resp) if resp.status == 200 => ToolOutcome::Success {
                summary: format!("Universe {universe_id} published via configuration PATCH"),
                data: Some(json!({ "universe_id": universe_id, "method": "patch_configuration" })),
            },
            Ok(resp) => ToolOutcome::Failed {
                reason: format!("Publish fallback PATCH rejected with HTTP {}", resp.status),
            },
            Err(err) if err.code() == ErrorCode::InteractiveChallengeRequired => {
                ToolOutcome::InteractiveChallengeRequired {
                    reason: err.message().to_owned(),
                    fallback_url: Some(format!(
                        "https://create.roblox.com/dashboard/creations/experiences/{universe_id}/configure"
                    )),
                }
            }
            Err(err) => ToolOutcome::Failed {
                reason: err.message().to_owned(),
            },
        }
    }
}
