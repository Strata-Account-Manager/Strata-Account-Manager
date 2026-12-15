//! Typed Tauri commands for loading an account's Creator Experiences and current birth date.
//!
//! Powers the shared `ExperiencePicker` in `Publish Experience`, `Create Gamepass`, and
//! `Universe Places`, as well as pre-populating the `Change Birthday` modal.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-15): Convert CreatorGameSummary.root_place_id (u64) to Option<u64> when mapping fallback UserGamesListingTool results.
//! - 1.0.0 (2026-12-15): Initial tools_list_account_experiences and tools_fetch_account_birthdate commands.

use crate::commands::tool_params::ToolEndpoints;
use crate::state::{SamAppState, SamCommandResponse};
use sam_core::error::SamError;
use sam_core::storage::VaultRepository;
use sam_core::tools::{
    ChangeBirthdayTool, CreatorExperienceInfo, CurrentBirthdate, GameAccessFilter,
    UserGamesListingTool, list_creator_experiences,
};
use tauri::State;
use uuid::Uuid;

/// Lists all experiences owned by `account_id` (both Public and Private) for `ExperiencePicker`.
/// Falls back to `games.roblox.com/v2/users/{uid}/games` if `develop/v1/user/universes` is empty.
#[tauri::command]
pub async fn tools_list_account_experiences(
    state: State<'_, SamAppState>,
    account_id: Uuid,
) -> Result<SamCommandResponse<Vec<CreatorExperienceInfo>>, ()> {
    let store = match state.require_vault().await {
        Ok(s) => s,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let rec = match store.get(account_id).await {
        Ok(Some(r)) => r,
        Ok(None) => {
            return Ok(SamCommandResponse::failure(SamError::invalid_input(
                "Account not found",
            )));
        }
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    if let Err(err) = rec.require_authenticated_live("List Experiences") {
        return Ok(SamCommandResponse::failure(err));
    }

    let ep = {
        let cfg = state.config.read().await;
        ToolEndpoints::from_config(&cfg)
    };

    if let Ok(list) = list_creator_experiences(&state.pipeline, &ep.develop, &rec).await
        && !list.is_empty()
    {
        return Ok(SamCommandResponse::success(list));
    }

    // Fallback: query games/v2 + develop merge via UserGamesListingTool.
    match UserGamesListingTool::new(&ep.games)
        .with_develop_url(&ep.develop)
        .list_games(
            &state.pipeline,
            Some(state.audit_logger.as_ref()),
            &rec,
            GameAccessFilter::All,
        )
        .await
    {
        Ok(games) => {
            let mapped = games
                .into_iter()
                .map(|g| CreatorExperienceInfo {
                    universe_id: g.universe_id,
                    root_place_id: (g.root_place_id > 0).then_some(g.root_place_id),
                    name: g.name,
                    privacy_type: if g.is_public {
                        "Public".to_owned()
                    } else {
                        "Private".to_owned()
                    },
                    is_public: g.is_public,
                })
                .collect();
            Ok(SamCommandResponse::success(mapped))
        }
        Err(_) => Ok(SamCommandResponse::success(Vec::new())),
    }
}

/// Fetches the current birth date configured on `account_id` via `GET users/v1/birthdate`.
#[tauri::command]
pub async fn tools_fetch_account_birthdate(
    state: State<'_, SamAppState>,
    account_id: Uuid,
) -> Result<SamCommandResponse<CurrentBirthdate>, ()> {
    let store = match state.require_vault().await {
        Ok(s) => s,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let rec = match store.get(account_id).await {
        Ok(Some(r)) => r,
        Ok(None) => {
            return Ok(SamCommandResponse::failure(SamError::invalid_input(
                "Account not found",
            )));
        }
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    if let Err(err) = rec.require_authenticated_live("Fetch Birthdate") {
        return Ok(SamCommandResponse::failure(err));
    }

    let ep = {
        let cfg = state.config.read().await;
        ToolEndpoints::from_config(&cfg)
    };
    let res = ChangeBirthdayTool::new(&ep.users)
        .fetch_current(&state.pipeline, &rec)
        .await;
    Ok(SamCommandResponse::from_result(res))
}
