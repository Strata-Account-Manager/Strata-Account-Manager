//! `AvatarInspectorTool`: fetches active avatar rig type, worn assets, and 420x420 headshot URL.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-14): Split AvatarInspectorTool and AvatarSnapshot into a dedicated single-responsibility module.

use crate::account::AccountRecord;
use crate::diagnostics::StructuredAuditLogger;
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::{PipelineRequest, RobloxHttpPipeline};
use crate::tools::{
    CredentialRequirement, ToolCategory, ToolMetadata, ToolOutcome, enforce_credential_requirement,
};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Static metadata for `AvatarInspectorTool`.
pub const AVATAR_INSPECTOR_META: ToolMetadata = ToolMetadata {
    id: "avatar_inspector",
    name: "Inspect Avatar",
    description: "Fetches currently worn avatar asset IDs, avatar type, and thumbnail URLs.",
    category: ToolCategory::SocialAndAvatar,
    supports_batch: true,
    credential_requirement: CredentialRequirement::RequiresCookie,
};

/// Snapshot of an account's currently worn avatar items.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AvatarSnapshot {
    /// Avatar rig type (`"R6"` or `"R15"`).
    pub avatar_type: String,
    /// List of currently worn asset IDs.
    pub wearing_asset_ids: Vec<u64>,
    /// Optional 420x420 PNG headshot thumbnail URL from `thumbnails.roblox.com`.
    pub headshot_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct AvatarDetailJson {
    #[serde(rename = "playerAvatarType", default)]
    player_avatar_type: String,
    #[serde(default)]
    assets: Vec<AvatarAssetJson>,
}

#[derive(Debug, Deserialize)]
struct AvatarAssetJson {
    id: u64,
}

#[derive(Debug, Deserialize)]
struct ThumbnailBatchJson {
    #[serde(default)]
    data: Vec<ThumbnailEntryJson>,
}

#[derive(Debug, Deserialize)]
struct ThumbnailEntryJson {
    #[serde(rename = "imageUrl", default)]
    image_url: Option<String>,
}

/// Inspects an account's active avatar configuration and headshot thumbnail.
pub struct AvatarInspectorTool {
    avatar_base_url: String,
    thumbnails_base_url: String,
}

impl AvatarInspectorTool {
    /// Creates a new `AvatarInspectorTool` targeting `avatar_base_url`.
    pub fn new(avatar_base_url: impl Into<String>) -> Self {
        Self {
            avatar_base_url: avatar_base_url.into().trim_end_matches('/').to_owned(),
            thumbnails_base_url: "https://thumbnails.roblox.com".to_owned(),
        }
    }

    /// Overrides the thumbnails API base URL used for headshot lookups.
    pub fn with_thumbnails_url(mut self, thumbnails_base_url: impl Into<String>) -> Self {
        self.thumbnails_base_url = thumbnails_base_url.into().trim_end_matches('/').to_owned();
        self
    }

    /// Fetches the active avatar rig type, worn asset IDs, and headshot URL for `account`.
    pub async fn inspect<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        audit_logger: Option<&StructuredAuditLogger>,
        account: &AccountRecord,
    ) -> Result<AvatarSnapshot, ToolOutcome> {
        if let Err(popup) =
            enforce_credential_requirement(&AVATAR_INSPECTOR_META, account, audit_logger)
        {
            return Err(ToolOutcome::WarningPopup(popup));
        }
        let mut req = PipelineRequest::new(Method::GET, format!("{}/v1/avatar", self.avatar_base_url));
        req.account_id = Some(account.account_id);
        req.security_token = account.security_token.clone();

        let resp = pipeline.execute(&req).await.map_err(|err| ToolOutcome::Failed {
            reason: err.message().to_owned(),
        })?;
        if resp.status != 200 {
            return Err(ToolOutcome::Failed {
                reason: format!("Avatar inspection returned HTTP {}", resp.status),
            });
        }
        let parsed: AvatarDetailJson = serde_json::from_str(&resp.body).map_err(|err| {
            ToolOutcome::Failed {
                reason: format!("Invalid avatar JSON: {err}"),
            }
        })?;
        let headshot_url = match account.user_id {
            Some(uid) => self.fetch_headshot(pipeline, uid, Some(account.account_id)).await,
            None => None,
        };
        Ok(AvatarSnapshot {
            avatar_type: parsed.player_avatar_type,
            wearing_asset_ids: parsed.assets.into_iter().map(|a| a.id).collect(),
            headshot_url,
        })
    }

    /// Inspects any public user's currently worn avatar (`GET /v1/users/{id}/avatar`) + headshot URL.
    pub async fn inspect_public_user<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        target_user_id: u64,
        account_id: Option<Uuid>,
    ) -> Result<AvatarSnapshot, ToolOutcome> {
        let mut req = PipelineRequest::new(
            Method::GET,
            format!("{}/v1/users/{target_user_id}/avatar", self.avatar_base_url),
        );
        req.account_id = account_id;
        let resp = pipeline.execute(&req).await.map_err(|err| ToolOutcome::Failed {
            reason: err.message().to_owned(),
        })?;
        if resp.status != 200 {
            return Err(ToolOutcome::Failed {
                reason: format!("Public avatar lookup returned HTTP {}", resp.status),
            });
        }
        let parsed: AvatarDetailJson = serde_json::from_str(&resp.body).map_err(|err| {
            ToolOutcome::Failed {
                reason: format!("Invalid public avatar JSON: {err}"),
            }
        })?;
        let headshot_url = self.fetch_headshot(pipeline, target_user_id, account_id).await;
        Ok(AvatarSnapshot {
            avatar_type: parsed.player_avatar_type,
            wearing_asset_ids: parsed.assets.into_iter().map(|a| a.id).collect(),
            headshot_url,
        })
    }

    async fn fetch_headshot<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        user_id: u64,
        account_id: Option<Uuid>,
    ) -> Option<String> {
        let mut req = PipelineRequest::new(
            Method::GET,
            format!(
                "{}/v1/users/avatar-headshot?userIds={user_id}&size=420x420&format=Png&isCircular=false",
                self.thumbnails_base_url
            ),
        );
        req.account_id = account_id;
        let resp = pipeline.execute(&req).await.ok()?;
        if resp.status != 200 {
            return None;
        }
        serde_json::from_str::<ThumbnailBatchJson>(&resp.body)
            .ok()?
            .data
            .into_iter()
            .find_map(|d| d.image_url.filter(|u| !u.is_empty()))
    }
}
