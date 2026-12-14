//! Typed Tauri commands for Outfit Viewer, Batch Account Avatar Inspector, and 4-Step Outfit Equip.
//!
//! @version 1.0.4
//! Changelog:
//! - 1.0.4 (2026-12-14): Pace servers_inspect_users_batch (concurrency=2) and retry transient outfit lookup errors once so outfits never silently drop to empty under Roblox rate limiting.
//! - 1.0.3 (2026-12-14): Enforce require_authenticated_live before 4-step outfit equip.
//! - 1.0.2 (2026-12-14): Add created_utc and is_banned to lookup DTOs and implement concurrent order-preserving batch account inspection (`servers_inspect_users_batch`).
//! - 1.0.1 (2026-12-14): Accept either Roblox username or numeric user ID in servers_fetch_user_outfits via UsernameResolver and return resolved identity fields.
//! - 1.0.0 (2026-12-14): Split outfit lookup and 4-step equip commands from servers_commands.rs.

use crate::state::{SamAppState, SamCommandResponse};
use sam_core::error::SamError;
use sam_core::roblox_api::auth::UsernameResolver;
use sam_core::storage::VaultRepository;
use sam_core::tools::{
    AvatarInspectorTool, AvatarSnapshot, OutfitEquipReport, OutfitViewerAndEquipTool,
    UserOutfitSummary,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tauri::State;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use uuid::Uuid;

/// Combined user outfit listing plus currently worn avatar snapshot (always available even with 0 saved outfits).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserOutfitsLookupDto {
    /// Resolved numeric Roblox user ID.
    pub resolved_user_id: u64,
    /// Resolved canonical Roblox username when available.
    pub resolved_username: String,
    /// Resolved Roblox display name when available.
    pub resolved_display_name: String,
    /// ISO-8601 account creation timestamp (`created`).
    pub created_utc: Option<String>,
    /// True when Roblox reports `isBanned: true`.
    pub is_banned: bool,
    /// Saved Roblox outfits belonging to the user.
    pub outfits: Vec<UserOutfitSummary>,
    /// Currently worn avatar rig, asset IDs, and 420x420 headshot URL.
    pub current_avatar: Option<AvatarSnapshot>,
}

/// Single row in a batch multi-account inspection result.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchUserInspectItemDto {
    /// Original query token entered by the user (username or numeric ID).
    pub query: String,
    /// True when the account resolved successfully.
    pub ok: bool,
    /// Optional error detail when the query could not be resolved.
    pub error: Option<String>,
    /// Resolved numeric Roblox user ID (`0` when unresolved).
    pub resolved_user_id: u64,
    /// Resolved canonical Roblox username.
    pub resolved_username: String,
    /// Resolved Roblox display name.
    pub resolved_display_name: String,
    /// ISO-8601 account creation timestamp (`created`).
    pub created_utc: Option<String>,
    /// True when Roblox reports `isBanned: true`.
    pub is_banned: bool,
    /// Saved Roblox outfits belonging to the user.
    pub outfits: Vec<UserOutfitSummary>,
    /// Currently worn avatar rig, asset IDs, and 420x420 headshot URL.
    pub current_avatar: Option<AvatarSnapshot>,
}

async fn inspector_urls(state: &SamAppState) -> (String, String, String, String) {
    let cfg = state.config.read().await;
    (
        cfg.get_str("roblox.users_base_url")
            .unwrap_or("https://users.roblox.com")
            .to_owned(),
        cfg.get_str("roblox.avatar_base_url")
            .unwrap_or("https://avatar.roblox.com")
            .to_owned(),
        cfg.get_str("roblox.economy_base_url")
            .unwrap_or("https://economy.roblox.com")
            .to_owned(),
        cfg.get_str("roblox.thumbnails_base_url")
            .unwrap_or("https://thumbnails.roblox.com")
            .to_owned(),
    )
}

/// Lists saved outfits AND currently worn avatar snapshot for a single Roblox username or numeric user ID.
#[tauri::command]
pub async fn servers_fetch_user_outfits(
    state: State<'_, SamAppState>,
    user_query: String,
    account_id: Option<Uuid>,
) -> Result<SamCommandResponse<UserOutfitsLookupDto>, ()> {
    let (users_url, avatar_url, econ_url, thumb_url) = inspector_urls(&state).await;
    let resolved = match UsernameResolver::new(users_url)
        .resolve(&state.pipeline, &user_query, account_id)
        .await
    {
        Ok(u) => u,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let tool = OutfitViewerAndEquipTool::new(avatar_url.clone(), econ_url);
    let outfits = match tool
        .list_user_outfits_for(&state.pipeline, resolved.user_id, account_id)
        .await
    {
        Ok(list) => list,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let current_avatar = AvatarInspectorTool::new(avatar_url)
        .with_thumbnails_url(thumb_url)
        .inspect_public_user(&state.pipeline, resolved.user_id, account_id)
        .await
        .ok();
    Ok(SamCommandResponse::success(UserOutfitsLookupDto {
        resolved_user_id: resolved.user_id,
        resolved_username: resolved.username,
        resolved_display_name: resolved.display_name,
        created_utc: resolved.created_utc,
        is_banned: resolved.is_banned,
        outfits,
        current_avatar,
    }))
}

/// Inspects multiple Roblox accounts delimited by `,`, `;`, `/`, spaces, or newlines concurrently,
/// returning username, user ID, creation date, ban state, currently worn avatar, and saved outfits per account.
#[tauri::command]
pub async fn servers_inspect_users_batch(
    state: State<'_, SamAppState>,
    raw_queries: String,
    account_id: Option<Uuid>,
) -> Result<SamCommandResponse<Vec<BatchUserInspectItemDto>>, ()> {
    let queries = UsernameResolver::parse_batch_queries(&raw_queries);
    if queries.is_empty() {
        return Ok(SamCommandResponse::failure(SamError::invalid_input(
            "Enter one or more Roblox usernames or User IDs separated by comma, semicolon, slash, space, or newline",
        )));
    }
    let (users_url, avatar_url, econ_url, thumb_url) = inspector_urls(&state).await;
    let sem = Arc::new(Semaphore::new(2));
    let mut join_set: JoinSet<(usize, BatchUserInspectItemDto)> = JoinSet::new();

    for (idx, query) in queries.into_iter().enumerate() {
        let permit_sem = Arc::clone(&sem);
        let pipeline = Arc::clone(&state.pipeline);
        let u_url = users_url.clone();
        let a_url = avatar_url.clone();
        let e_url = econ_url.clone();
        let t_url = thumb_url.clone();
        join_set.spawn(async move {
            let _permit = permit_sem.acquire_owned().await;
            let resolved = match UsernameResolver::new(u_url)
                .resolve(&pipeline, &query, account_id)
                .await
            {
                Ok(u) => u,
                Err(err) => {
                    return (
                        idx,
                        BatchUserInspectItemDto {
                            query,
                            ok: false,
                            error: Some(err.message().to_owned()),
                            resolved_user_id: 0,
                            resolved_username: String::new(),
                            resolved_display_name: String::new(),
                            created_utc: None,
                            is_banned: false,
                            outfits: Vec::new(),
                            current_avatar: None,
                        },
                    );
                }
            };
            let outfit_tool = OutfitViewerAndEquipTool::new(a_url.clone(), e_url);
            let avatar_tool = AvatarInspectorTool::new(a_url).with_thumbnails_url(t_url);
            let avatar_res = avatar_tool.inspect_public_user(&pipeline, resolved.user_id, account_id).await;
            let mut outfits_res = outfit_tool.list_user_outfits_for(&pipeline, resolved.user_id, account_id).await;
            if outfits_res.is_err() {
                tokio::time::sleep(std::time::Duration::from_millis(350)).await;
                outfits_res = outfit_tool.list_user_outfits_for(&pipeline, resolved.user_id, account_id).await;
            }
            (
                idx,
                BatchUserInspectItemDto {
                    query,
                    ok: true,
                    error: None,
                    resolved_user_id: resolved.user_id,
                    resolved_username: resolved.username,
                    resolved_display_name: resolved.display_name,
                    created_utc: resolved.created_utc,
                    is_banned: resolved.is_banned,
                    outfits: outfits_res.unwrap_or_default(),
                    current_avatar: avatar_res.ok(),
                },
            )
        });
    }

    let mut ordered = Vec::new();
    while let Some(joined) = join_set.join_next().await {
        if let Ok(pair) = joined {
            ordered.push(pair);
        }
    }
    ordered.sort_by_key(|(idx, _)| *idx);
    let results = ordered.into_iter().map(|(_, item)| item).collect();
    Ok(SamCommandResponse::success(results))
}

/// Equips `outfit_id` onto `account_id` in 4 steps and returns any unowned assets with Robux pricing.
#[tauri::command]
pub async fn servers_equip_outfit(
    state: State<'_, SamAppState>,
    account_id: Uuid,
    outfit_id: u64,
) -> Result<SamCommandResponse<OutfitEquipReport>, ()> {
    let store = match state.require_vault().await {
        Ok(s) => s,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let Some(rec) = store.get(account_id).await.ok().flatten() else {
        return Ok(SamCommandResponse::failure(SamError::invalid_input(
            "Account not found",
        )));
    };
    if let Err(err) = rec.require_authenticated_live("Equip Outfit") {
        return Ok(SamCommandResponse::failure(err));
    }
    let (avatar_url, econ_url) = {
        let cfg = state.config.read().await;
        (
            cfg.get_str("roblox.avatar_base_url")
                .unwrap_or("https://avatar.roblox.com")
                .to_owned(),
            cfg.get_str("roblox.economy_base_url")
                .unwrap_or("https://economy.roblox.com")
                .to_owned(),
        )
    };
    let tool = OutfitViewerAndEquipTool::new(avatar_url, econ_url);
    match tool
        .equip_outfit(&state.pipeline, Some(state.audit_logger.as_ref()), &rec, outfit_id)
        .await
    {
        Ok(rep) => Ok(SamCommandResponse::success(rep)),
        Err(outcome) => Ok(SamCommandResponse::failure(SamError::roblox_api(format!(
            "Outfit equip failed: {outcome:?}"
        )))),
    }
}
