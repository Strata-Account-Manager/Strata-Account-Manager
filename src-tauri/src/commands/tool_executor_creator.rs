//! Creator, Economy, and Two-Factor tool dispatch helpers extracted from `tool_executor.rs`.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-15): Initial creator/economy/2FA tool executor supporting Email/SMS 2FA enablement, optional custom gamepass icon upload, auto_publish flag, and zero deprecated Account PIN inputs.

use crate::commands::tool_params::{ToolEndpoints, opt_u64_param, parse_id_param, str_param};
use sam_core::account::AccountRecord;
use sam_core::diagnostics::StructuredAuditLogger;
use sam_core::region::VietnamLoginGuard;
use sam_core::roblox_api::pipeline::RobloxHttpPipeline;
use sam_core::security::SecretString;
use sam_core::storage::AtomicVaultStore;
use sam_core::tools::{
    BuyGamepassTool, BuyPaidGameTool, CreateGamepassTool, GameAccessFilter, PublishGameTool,
    ToolOutcome, TwoFactorConfigTool, UniversePlacesTool, UserGamesListingTool,
};
use serde_json::Value;
use std::sync::Arc;

/// Dispatches `two_factor_config`, `universe_places`, `user_games_listing`, `publish_game`,
/// `create_gamepass`, `buy_gamepass`, and `buy_paid_game`. Returns `None` for other tool IDs.
pub async fn execute_creator_or_2fa_tool(
    tool_id: &str,
    pipeline: &Arc<RobloxHttpPipeline<VietnamLoginGuard>>,
    store: &Arc<AtomicVaultStore>,
    audit: Option<&StructuredAuditLogger>,
    ep: &ToolEndpoints,
    rec: &mut AccountRecord,
    params: &Value,
) -> Option<ToolOutcome> {
    let out = match tool_id {
        "two_factor_config" => run_two_factor(pipeline, store, audit, ep, rec, params).await,
        "universe_places" => {
            let uid = parse_id_param(params, &["universe_id"]);
            match UniversePlacesTool::new(&ep.develop)
                .list_places(pipeline, uid, 5, Some(rec.account_id), rec.security_token.clone())
                .await
            {
                Ok(places) => ToolOutcome::Success {
                    summary: format!("Loaded {} sub-place(s) in Universe {uid}", places.len()),
                    data: serde_json::to_value(places).ok(),
                },
                Err(err) => ToolOutcome::Failed { reason: err.message().to_owned() },
            }
        }
        "user_games_listing" | "user_games" => match UserGamesListingTool::new(&ep.games)
            .with_develop_url(&ep.develop)
            .list_games(pipeline, audit, rec, GameAccessFilter::All)
            .await
        {
            Ok(games) => ToolOutcome::Success {
                summary: format!("Loaded {} creator experience(s)", games.len()),
                data: serde_json::to_value(games).ok(),
            },
            Err(e) => e,
        },
        "publish_game" => {
            PublishGameTool::new(&ep.develop)
                .execute(pipeline, audit, rec, parse_id_param(params, &["universe_id"]))
                .await
        }
        "create_gamepass" => run_create_gamepass(pipeline, audit, ep, rec, params).await,
        "buy_gamepass" => {
            let gid = parse_id_param(params, &["gamepass_id", "gamepass_url", "product_id"]);
            let max_price = opt_u64_param(params, "max_price")
                .or_else(|| opt_u64_param(params, "expected_price"))
                .filter(|&v| v > 0);
            BuyGamepassTool::new(&ep.economy)
                .with_apis_and_inventory(&ep.apis, &ep.inventory)
                .with_users_url(&ep.users)
                .execute(pipeline, audit, rec, gid, max_price)
                .await
        }
        "buy_paid_game" => {
            let pid = parse_id_param(params, &["place_id", "game_url"]);
            let max_price = opt_u64_param(params, "max_price")
                .or_else(|| opt_u64_param(params, "expected_price"))
                .filter(|&v| v > 0);
            BuyPaidGameTool::new(&ep.economy, &ep.inventory)
                .execute(pipeline, audit, rec, pid, max_price)
                .await
        }
        _ => return None,
    };
    Some(out)
}

async fn run_create_gamepass(
    pipeline: &Arc<RobloxHttpPipeline<VietnamLoginGuard>>,
    audit: Option<&StructuredAuditLogger>,
    ep: &ToolEndpoints,
    rec: &mut AccountRecord,
    params: &Value,
) -> ToolOutcome {
    let uid = parse_id_param(params, &["universe_id"]);
    let name = str_param(params, "name");
    let description = str_param(params, "description");
    let price = opt_u64_param(params, "price").unwrap_or(10);
    let auto_publish = params
        .get("auto_publish")
        .and_then(Value::as_bool)
        .unwrap_or(true);

    let icon_bytes: Option<Vec<u8>> = params.get("icon_bytes").and_then(Value::as_array).and_then(|arr| {
        if arr.is_empty() || arr.len() > 5 * 1024 * 1024 {
            return None;
        }
        let bytes: Vec<u8> = arr
            .iter()
            .filter_map(|v| v.as_u64().and_then(|n| u8::try_from(n).ok()))
            .collect();
        if bytes.len() == arr.len() { Some(bytes) } else { None }
    });
    let icon_mime = str_param(params, "icon_mime");
    let mime_ref = if icon_mime.trim().is_empty() { "image/png" } else { icon_mime.trim() };
    let icon_arg = icon_bytes.as_deref().map(|b| (b, mime_ref));

    CreateGamepassTool::new(&ep.users, &ep.apis, &ep.economy)
        .with_develop_url(&ep.develop)
        .execute_with_options(
            pipeline,
            audit,
            rec,
            uid,
            &name,
            &description,
            price,
            auto_publish,
            icon_arg,
        )
        .await
}

async fn run_two_factor(
    pipeline: &Arc<RobloxHttpPipeline<VietnamLoginGuard>>,
    store: &Arc<AtomicVaultStore>,
    audit: Option<&StructuredAuditLogger>,
    ep: &ToolEndpoints,
    rec: &mut AccountRecord,
    params: &Value,
) -> ToolOutcome {
    let tool = TwoFactorConfigTool::new(&ep.twostep, &ep.auth);
    match str_param(params, "action").to_ascii_lowercase().as_str() {
        "enable_totp" => {
            let pw = params
                .get("password")
                .or_else(|| params.get("current_password"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(SecretString::new);
            tool.enable_authenticator(pipeline, Some(store.as_ref()), audit, rec, pw.as_ref())
                .await
        }
        "enable_email" => tool.enable_simple_method(pipeline, audit, rec, "email").await,
        "enable_sms" => tool.enable_simple_method(pipeline, audit, rec, "sms").await,
        "disable" => {
            let method = str_param(params, "method");
            let clean = if method.trim().is_empty() { "authenticator" } else { method.trim() };
            tool.disable_method(pipeline, audit, rec, clean).await
        }
        _ => match tool.fetch_configuration(pipeline, audit, rec).await {
            Ok(s) => ToolOutcome::Success {
                summary: format!(
                    "Primary 2FA: {} (TOTP={}, Email={}, SMS={}, Passkey={})",
                    s.primary_media_type,
                    s.authenticator_enabled,
                    s.email_enabled,
                    s.sms_enabled,
                    s.passkey_enabled
                ),
                data: serde_json::to_value(s).ok(),
            },
            Err(e) => e,
        },
    }
}
