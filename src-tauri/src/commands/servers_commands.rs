//! Typed Tauri commands for Public/VIP Server Explorer, Region Ping, Player Finder, and Universe Sub-Places.
//!
//! @version 1.0.7
//! Changelog:
//! - 1.0.7 (2026-12-15): Compact helper lookup in servers_resolve_join_link to stay comfortably below the 300-line ceiling.
//! - 1.0.6 (2026-12-15): Wire 4-tier ShareLinkResolver (`POST /sharelinks/v1/resolve-link`) for both VIP Server links and Experience Invite links via servers_resolve_join_link and upgraded servers_resolve_vip_link.
//! - 1.0.5 (2026-12-14): Enforce require_authenticated_live before probing game server region & ping.
//! - 1.0.4 (2026-12-14): Allow Player Finder to accept either a Roblox username or numeric user ID via UsernameResolver.
//! - 1.0.3 (2026-12-14): Split outfit lookup and 4-step equip commands into outfit_commands.rs.
//! - 1.0.2 (2026-12-14): Return both saved outfits and live currently-worn avatar + headshot in servers_fetch_user_outfits so users with 0 saved outfits still inspect cleanly.
//! - 1.0.1 (2026-12-13): Align UniversePlacesTool::list_places pagination and credential arguments.
//! - 1.0.0 (2026-12-13): Initial servers_commands wiring ServerListClient, VipServerLinkResolver, ServerRegionPingProbe, PlayerFinderScanner, UniversePlacesTool, and OutfitViewerAndEquipTool.

use crate::state::{SamAppState, SamCommandResponse};
use sam_core::error::SamError;
use sam_core::roblox_api::auth::UsernameResolver;
use sam_core::roblox_api::games::{
    PlayerFinderMatch, PlayerFinderScanner, ResolvedJoinLink, ResolvedVipServer, ServerListClient,
    ServerListPage, ServerListingKind, ServerRegionPingProbe, ServerRegionProbeResult,
    ServerSortOrder, ShareLinkResolver,
};
use sam_core::storage::VaultRepository;
use sam_core::tools::{UniversePlacesTool, UniverseSubPlace};
use tauri::State;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

/// Lists Public or VIP servers for `place_id`.
#[tauri::command]
pub async fn servers_fetch_list(
    state: State<'_, SamAppState>,
    place_id: u64,
    vip: bool,
    ascending: bool,
    exclude_full: bool,
    cursor: Option<String>,
    account_id: Option<Uuid>,
) -> Result<SamCommandResponse<ServerListPage>, ()> {
    let games_url = state
        .config
        .read()
        .await
        .get_str("roblox.games_base_url")
        .unwrap_or("https://games.roblox.com")
        .to_owned();
    let cookie = if let Some(aid) = account_id
        && let Ok(store) = state.require_vault().await
    {
        store
            .get(aid)
            .await
            .ok()
            .flatten()
            .and_then(|a| a.security_token)
    } else {
        None
    };

    let client = ServerListClient::new(games_url);
    let kind = if vip {
        ServerListingKind::Vip
    } else {
        ServerListingKind::Public
    };
    let sort = if ascending {
        ServerSortOrder::Ascending
    } else {
        ServerSortOrder::Descending
    };
    let res = client
        .list_page(
            &state.pipeline,
            place_id,
            kind,
            sort,
            50,
            cursor.as_deref(),
            exclude_full,
            account_id,
            cookie,
        )
        .await;
    Ok(SamCommandResponse::from_result(res))
}

/// Resolves game server machine IP and measures live TCP RTT ping for a specific `job_id`.
#[tauri::command]
pub async fn servers_probe_region_ping(
    state: State<'_, SamAppState>,
    account_id: Uuid,
    place_id: u64,
    job_id: String,
    is_teleport: bool,
) -> Result<SamCommandResponse<ServerRegionProbeResult>, ()> {
    let store = match state.require_vault().await {
        Ok(s) => s,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let Some(rec) = store.get(account_id).await.ok().flatten() else {
        return Ok(SamCommandResponse::failure(SamError::invalid_input(
            "Account not found",
        )));
    };
    if let Err(err) = rec.require_authenticated_live("Server Region & Ping Probe") {
        return Ok(SamCommandResponse::failure(err));
    }
    let Some(cookie) = rec.security_token else {
        return Ok(SamCommandResponse::failure(SamError::invalid_input(
            "Select an authenticated account with a valid cookie to probe server region & ping",
        )));
    };
    let gamejoin_url = state
        .config
        .read()
        .await
        .get_str("roblox.gamejoin_base_url")
        .unwrap_or("https://gamejoin.roblox.com")
        .to_owned();
    let probe = ServerRegionPingProbe::new(gamejoin_url, 2_500);
    let res = probe
        .probe_server(
            &state.pipeline,
            place_id,
            &job_id,
            is_teleport,
            Some(account_id),
            cookie,
        )
        .await;
    Ok(SamCommandResponse::from_result(res))
}

/// Resolves any single-field VIP / Private Server link or Experience Invite link without requiring Place ID.
#[tauri::command]
pub async fn servers_resolve_join_link(
    state: State<'_, SamAppState>,
    raw_url: String,
    account_id: Option<Uuid>,
) -> Result<SamCommandResponse<ResolvedJoinLink>, ()> {
    let apis_url = state.config.read().await.get_str("roblox.apis_base_url").unwrap_or("https://apis.roblox.com").to_owned();
    let (resolved_aid, cookie) = match state.require_vault().await {
        Ok(store) if account_id.is_some() => {
            let ck = store.get(account_id.unwrap_or_default()).await.ok().flatten().and_then(|a| a.security_token);
            (account_id, ck)
        }
        Ok(store) => match store.list().await.unwrap_or_default().into_iter().find(|a| a.security_token.is_some()) {
            Some(acc) => (Some(acc.account_id), acc.security_token),
            None => (None, None),
        },
        Err(_) => (account_id, None),
    };
    let res = ShareLinkResolver::new(apis_url).resolve(&state.pipeline, &raw_url, resolved_aid, cookie).await;
    Ok(SamCommandResponse::from_result(res))
}

/// Parses and resolves a VIP / Private Server URL into `place_id`, `private_server_link_code`, and `access_code`.
#[tauri::command]
pub async fn servers_resolve_vip_link(
    state: State<'_, SamAppState>,
    raw_url: String,
) -> Result<SamCommandResponse<ResolvedVipServer>, ()> {
    let apis_url = state.config.read().await.get_str("roblox.apis_base_url").unwrap_or("https://apis.roblox.com").to_owned();
    match ShareLinkResolver::new(apis_url).resolve(&state.pipeline, &raw_url, None, None).await {
        Ok(link) => Ok(SamCommandResponse::success(ResolvedVipServer {
            place_id: link.place_id,
            private_server_link_code: link.private_server_link_code,
            access_code: link.access_code,
        })),
        Err(err) => Ok(SamCommandResponse::failure(err)),
    }
}

/// Scans public servers of `place_id` to locate `target_query` (username or numeric user ID) by matching 48x48 headshot tokens.
#[tauri::command]
pub async fn servers_player_finder_scan(
    state: State<'_, SamAppState>,
    place_id: u64,
    target_query: String,
) -> Result<SamCommandResponse<Option<PlayerFinderMatch>>, ()> {
    let (users_url, games_url, thumbs_url) = {
        let cfg = state.config.read().await;
        (
            cfg.get_str("roblox.users_base_url")
                .unwrap_or("https://users.roblox.com")
                .to_owned(),
            cfg.get_str("roblox.games_base_url")
                .unwrap_or("https://games.roblox.com")
                .to_owned(),
            cfg.get_str("roblox.thumbnails_base_url")
                .unwrap_or("https://thumbnails.roblox.com")
                .to_owned(),
        )
    };

    let resolved = match UsernameResolver::new(users_url)
        .resolve(&state.pipeline, &target_query, None)
        .await
    {
        Ok(u) => u,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };

    let list_client = ServerListClient::new(games_url);
    let page = match list_client
        .list_page(
            &state.pipeline,
            place_id,
            ServerListingKind::Public,
            ServerSortOrder::Descending,
            100,
            None,
            false,
            None,
            None,
        )
        .await
    {
        Ok(p) => p,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };

    let scanner = PlayerFinderScanner::new(thumbs_url);
    let target_url = match scanner
        .fetch_target_headshot_url(&state.pipeline, resolved.user_id)
        .await
    {
        Ok(u) => u,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };

    let cancel = CancellationToken::new();
    let res = scanner
        .scan_servers(&state.pipeline, &target_url, &page.data, &cancel)
        .await;
    Ok(SamCommandResponse::from_result(res))
}

/// Lists all sub-places belonging to `universe_id`.
#[tauri::command]
pub async fn servers_list_universe_places(
    state: State<'_, SamAppState>,
    universe_id: u64,
    account_id: Option<Uuid>,
) -> Result<SamCommandResponse<Vec<UniverseSubPlace>>, ()> {
    let develop_url = state
        .config
        .read()
        .await
        .get_str("roblox.develop_base_url")
        .unwrap_or("https://develop.roblox.com")
        .to_owned();
    let rec = if let Some(aid) = account_id
        && let Ok(store) = state.require_vault().await
    {
        store.get(aid).await.ok().flatten()
    } else {
        None
    };
    let tool = UniversePlacesTool::new(develop_url);
    match tool
        .list_places(
            &state.pipeline,
            universe_id,
            5,
            account_id,
            rec.and_then(|r| r.security_token),
        )
        .await
    {
        Ok(places) => Ok(SamCommandResponse::success(places)),
        Err(outcome) => Ok(SamCommandResponse::failure(SamError::roblox_api(format!(
            "Universe sub-place lookup failed: {outcome:?}"
        )))),
    }
}
