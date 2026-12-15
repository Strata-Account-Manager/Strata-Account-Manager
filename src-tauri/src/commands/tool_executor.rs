//! Unified 25-tool executor shared by single-account, batch, and challenge-replay Tauri commands.
//!
//! @version 1.0.11
//! Changelog:
//! - 1.0.11 (2026-12-15): Default check_live and get_cookies auto_relogin to false (preventing surprise proofofwork lockouts) and always refresh last_used_utc on successful live Roblox tool executions matching RAM.
//! - 1.0.10 (2026-12-15): Compact tool dispatch arms to stay cleanly below 300 production lines.
//! - 1.0.9 (2026-12-15): Forward optional current_password override to AddOrChangeMailTool and initialize last_used_utc on successful live Roblox operations.
//! - 1.0.8 (2026-12-15): Stamp last_checked_utc on HTTP 401 auto-demotion so Multi-Device Sync deterministically propagates Live -> Die transitions.
//! - 1.0.7 (2026-12-14): Allow local vault copy tools (copy_username, copy_password, copy_credentials) on accounts with expired cookies while keeping strict UserPass+password guards.
//! - 1.0.6 (2026-12-14): Auto-demote stale accounts returning HTTP 401 to InvalidCredentials in vault with clear Open Browser recovery guidance.
//! - 1.0.5 (2026-12-14): Register copy_full_credentials (25th tool), unlock check_live/get_cookies for any account status, wire batch Change Password with template & old-password overrides, wire BuyGamepass users_url, and add capture_pending_challenge helper.
//! - 1.0.4 (2026-12-14): Enforce enforce_authenticated_live_account across live-session tools.
//! - 1.0.3 (2026-12-14): Pass per-account `_batch_index` into ChangeDisplayNameTool::execute_with_index for template variable expansion.
//! - 1.0.2 (2026-12-14): Allow outfit_viewer_and_equip tool to resolve either username or numeric user ID via UsernameResolver.
//! - 1.0.1 (2026-12-14): Delegate ToolEndpoints and parameter/URL parsing to tool_params.rs.
//! - 1.0.0 (2026-12-14): Centralize all 24 canonical ToolRegistry handlers with URL ID extraction, Vietnam guard override forwarding, and exhaustive registry coverage test.

pub use crate::commands::tool_params::{ToolEndpoints, extract_override_token, parse_id_param};
use crate::commands::tool_params::{opt_u64_param, str_param};
use sam_core::account::{AccountHealthStatus, AccountRecord};
use sam_core::diagnostics::StructuredAuditLogger;
use sam_core::region::{ContinueAnywayOnceToken, VietnamLoginGuard};
use sam_core::roblox_api::auth::UsernameResolver;
use sam_core::roblox_api::pipeline::RobloxHttpPipeline;
use sam_core::security::SecretString;
use sam_core::storage::{AtomicVaultStore, VaultRepository};
use sam_core::tools::{
    AddOrChangeMailTool, AutoAvatarBundleTool, AvatarInspectorTool, BuyGamepassTool,
    BuyPaidGameTool, ChangeBirthdayTool, ChangeDisplayNameTool, ChangePasswordTool, CheckLiveTool,
    CheckRobuxTool, CookieExportFormat, CopyCredentialsTool, CopyFullCredentialsTool,
    CopyPasswordTool, CopyUsernameTool, CreateGamepassTool, FormattedTextExportTool,
    GameAccessFilter, GetCookiesTool, OutfitViewerAndEquipTool, PrivacyAndSocialTool,
    PublishGameTool, ReadMailTool, SignOutOtherSessionsTool, TextExportFormat, ToolOutcome,
    TwoFactorConfigTool, UniversePlacesTool, UserGamesListingTool,
    enforce_authenticated_live_account,
};
use serde_json::{Value, json};
use std::sync::Arc;

/// Canonical list of every tool ID implemented by [`execute_tool_for_account`].
pub const SUPPORTED_TOOL_IDS: &[&str] = &[
    "check_live", "check_robux", "get_cookies", "copy_password", "copy_credentials",
    "copy_full_credentials", "copy_username", "formatted_text_export", "read_mail",
    "add_or_change_mail", "change_password", "signout_other_sessions", "change_birthday",
    "change_display_name", "two_factor_config", "privacy_and_social", "avatar_inspector",
    "auto_avatar_bundle", "outfit_viewer_and_equip", "universe_places", "user_games_listing",
    "publish_game", "create_gamepass", "buy_gamepass", "buy_paid_game",
];

/// Executes any of the 25 built-in `ToolRegistry` tools for a single `AccountRecord`.
#[allow(clippy::too_many_arguments)]
pub async fn execute_tool_for_account(
    tool_id: &str,
    pipeline: &Arc<RobloxHttpPipeline<VietnamLoginGuard>>,
    store: &Arc<AtomicVaultStore>,
    audit: Option<&StructuredAuditLogger>,
    ep: &ToolEndpoints,
    rec: &mut AccountRecord,
    params: &Value,
    vn_override: Option<ContinueAnywayOnceToken>,
) -> ToolOutcome {
    if !matches!(
        tool_id,
        "check_live" | "get_cookies" | "copy_username" | "copy_password" | "copy_credentials"
    )
        && let Err(popup) = enforce_authenticated_live_account(tool_id, tool_id, rec, audit)
    {
        return ToolOutcome::WarningPopup(popup);
    }
    let outcome = match tool_id {
        "check_live" => {
            let auto_relogin = params.get("auto_relogin").and_then(Value::as_bool).unwrap_or(false);
            CheckLiveTool::new(&ep.auth, &ep.users, auto_relogin).execute(pipeline, Some(store.as_ref()), rec, vn_override).await
        }
        "check_robux" => CheckRobuxTool::new(&ep.economy).with_users_url(&ep.users).execute(pipeline, Some(store.as_ref()), audit, rec).await,
        "copy_password" => map_clip_copy(CopyPasswordTool::execute(rec, audit)),
        "copy_credentials" => map_clip_copy(CopyCredentialsTool::execute(rec, audit)),
        "copy_full_credentials" => map_clip_copy(CopyFullCredentialsTool::execute(rec, audit)),
        "copy_username" => match CopyUsernameTool::execute(rec) {
            Ok(u) => ToolOutcome::Success { summary: format!("Copied username @{u}"), data: Some(json!({ "clipboard_text": u })) },
            Err(popup) => ToolOutcome::WarningPopup(popup),
        },
        "formatted_text_export" => {
            let fmt = match str_param(params, "format").to_ascii_lowercase().as_str() {
                "csv" => TextExportFormat::Csv,
                "json" => TextExportFormat::Json,
                _ => TextExportFormat::FiveLineReport,
            };
            let inc_pw = params.get("include_passwords").and_then(Value::as_bool).unwrap_or(false);
            let inc_ck = params.get("include_cookies").and_then(Value::as_bool).unwrap_or(false);
            let out = FormattedTextExportTool::export(std::slice::from_ref(rec), fmt, inc_pw, inc_ck, audit);
            if let Some(first_warn) = out.warnings.into_iter().next() {
                return ToolOutcome::WarningPopup(first_warn);
            }
            ToolOutcome::Success {
                summary: format!("Exported account @{} ({fmt:?})", rec.username),
                data: Some(json!({ "clipboard_text": out.payload.expose_secret() })),
            }
        }
        "get_cookies" => {
            let fmt = if str_param(params, "format").eq_ignore_ascii_case("user_cookie") {
                CookieExportFormat::UsernameAndCookie
            } else {
                CookieExportFormat::CookieOnly
            };
            let auto_relogin = params.get("auto_relogin").and_then(Value::as_bool).unwrap_or(false);
            match GetCookiesTool::new(&ep.auth, &ep.users)
                .execute(pipeline, Some(store.as_ref()), rec, fmt, auto_relogin, vn_override)
                .await
            {
                Ok(exp) => ToolOutcome::Success {
                    summary: exp.summary,
                    data: Some(json!({ "clipboard_text": exp.value.expose_secret() })),
                },
                Err(e) => e,
            }
        }
        "read_mail" => ReadMailTool::new(&ep.settings).execute(pipeline, Some(store.as_ref()), audit, rec).await,
        "add_or_change_mail" | "add_mail" => {
            let email = str_param(params, "email");
            let skip = params.get("skip_verification").and_then(Value::as_bool).unwrap_or(false);
            let old_pw = params.get("current_password").and_then(Value::as_str).filter(|s| !s.is_empty()).map(SecretString::new);
            AddOrChangeMailTool::new(&ep.settings)
                .execute_with_password(pipeline, Some(store.as_ref()), audit, rec, &email, skip, old_pw.as_ref())
                .await
        }
        "change_password" => {
            let new_pw_tpl = str_param(params, "new_password");
            let idx = opt_u64_param(params, "_batch_index").unwrap_or(1) as usize;
            let acc_key = rec.account_id.to_string();
            let old_override = params.get("current_passwords").and_then(Value::as_object)
                .and_then(|m| m.get(&acc_key)).and_then(Value::as_str).filter(|s| !s.is_empty())
                .or_else(|| params.get("current_password").and_then(Value::as_str).filter(|s| !s.is_empty()))
                .map(SecretString::new);
            ChangePasswordTool::new(&ep.auth)
                .execute_with_options(pipeline, Some(store.as_ref()), audit, rec, &new_pw_tpl, old_override.as_ref(), idx)
                .await
        }
        "signout_other_sessions" => SignOutOtherSessionsTool::new(&ep.auth).execute(pipeline, Some(store.as_ref()), audit, rec).await,
        "change_birthday" => {
            let (y, m, d) = (opt_u64_param(params, "year").unwrap_or(2000) as u16, opt_u64_param(params, "month").unwrap_or(1) as u8, opt_u64_param(params, "day").unwrap_or(15) as u8);
            ChangeBirthdayTool::new(&ep.users).execute(pipeline, audit, rec, y, m, d).await
        }
        "change_display_name" => {
            let name = str_param(params, "display_name");
            let idx = opt_u64_param(params, "_batch_index").unwrap_or(1) as usize;
            ChangeDisplayNameTool::new(&ep.users).execute_with_index(pipeline, Some(store.as_ref()), audit, rec, &name, idx).await
        }
        "two_factor_config" => run_two_factor(pipeline, store, audit, ep, rec, params).await,
        "privacy_and_social" | "privacy_social" => {
            let tool = PrivacyAndSocialTool::new(&ep.settings, &ep.friends).with_apis_url(&ep.apis);
            match str_param(params, "action").to_ascii_lowercase().as_str() {
                "friend_request" => tool.send_friend_request(pipeline, audit, rec, parse_id_param(params, &["target_user_id"])).await,
                "follow_privacy" => tool.set_follow_privacy(pipeline, audit, rec, &str_param(params, "privacy_level")).await,
                _ => tool.unblock_everyone(pipeline, audit, rec).await,
            }
        }
        "avatar_inspector" => match AvatarInspectorTool::new(&ep.avatar)
            .with_thumbnails_url(&ep.thumbnails)
            .inspect(pipeline, audit, rec)
            .await
        {
            Ok(snap) => ToolOutcome::Success {
                summary: format!("Avatar {} — {} equipped asset(s)", snap.avatar_type, snap.wearing_asset_ids.len()),
                data: serde_json::to_value(snap).ok(),
            },
            Err(e) => e,
        },
        "auto_avatar_bundle" => {
            AutoAvatarBundleTool::new(&ep.catalog, &ep.avatar)
                .equip_bundle(pipeline, audit, rec, parse_id_param(params, &["bundle_id"]))
                .await
        }
        "outfit_viewer_and_equip" => {
            let tool = OutfitViewerAndEquipTool::new(&ep.avatar, &ep.economy);
            let oid = parse_id_param(params, &["outfit_id"]);
            if oid > 0 {
                match tool.equip_outfit(pipeline, audit, rec, oid).await {
                    Ok(rep) => ToolOutcome::Success {
                        summary: format!("Equipped {} asset(s) ({} unowned)", rep.equipped_assets, rep.missing_assets.len()),
                        data: serde_json::to_value(rep).ok(),
                    },
                    Err(e) => e,
                }
            } else {
                let raw_q = str_param(params, "target_user");
                let raw_q = if raw_q.is_empty() { str_param(params, "target_user_id") } else { raw_q };
                let uid = if !raw_q.trim().is_empty() {
                    match UsernameResolver::new(&ep.users).resolve(pipeline, &raw_q, Some(rec.account_id)).await {
                        Ok(u) => u.user_id,
                        Err(err) => return ToolOutcome::Failed { reason: err.message().to_owned() },
                    }
                } else {
                    rec.user_id.unwrap_or(0)
                };
                match tool.list_user_outfits_for(pipeline, uid, Some(rec.account_id)).await {
                    Ok(list) => ToolOutcome::Success {
                        summary: format!("Found {} saved outfit(s) for user {uid}", list.len()),
                        data: serde_json::to_value(list).ok(),
                    },
                    Err(err) => ToolOutcome::Failed { reason: err.message().to_owned() },
                }
            }
        }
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
        "publish_game" => PublishGameTool::new(&ep.develop).execute(pipeline, audit, rec, parse_id_param(params, &["universe_id"])).await,
        "create_gamepass" => {
            CreateGamepassTool::new(&ep.users, &ep.apis, &ep.economy)
                .with_develop_url(&ep.develop)
                .execute(pipeline, audit, rec, parse_id_param(params, &["universe_id"]), &str_param(params, "name"), &str_param(params, "description"), opt_u64_param(params, "price").unwrap_or(10))
                .await
        }
        "buy_gamepass" => {
            let gid = parse_id_param(params, &["gamepass_id", "gamepass_url", "product_id"]);
            let max_price = opt_u64_param(params, "max_price").or_else(|| opt_u64_param(params, "expected_price")).filter(|&v| v > 0);
            BuyGamepassTool::new(&ep.economy).with_apis_and_inventory(&ep.apis, &ep.inventory).with_users_url(&ep.users).execute(pipeline, audit, rec, gid, max_price).await
        }
        "buy_paid_game" => {
            let pid = parse_id_param(params, &["place_id", "game_url"]);
            let max_price = opt_u64_param(params, "max_price").or_else(|| opt_u64_param(params, "expected_price")).filter(|&v| v > 0);
            BuyPaidGameTool::new(&ep.economy, &ep.inventory).execute(pipeline, audit, rec, pid, max_price).await
        }
        other => ToolOutcome::Failed { reason: format!("Unknown tool identifier '{other}'") },
    };
    if let ToolOutcome::Success { .. } = outcome
        && !matches!(tool_id, "copy_username" | "copy_password" | "copy_credentials" | "copy_full_credentials" | "formatted_text_export")
        && rec.status == AccountHealthStatus::Valid
    {
        rec.last_used_utc = Some(chrono::Utc::now());
        let _ = store.upsert_atomic(rec.clone()).await;
    }
    if let ToolOutcome::Failed { ref reason } = outcome
        && (reason.contains("HTTP 401") || reason.to_ascii_lowercase().contains("not authenticated"))
    {
        rec.status = AccountHealthStatus::InvalidCredentials;
        rec.status_detail = "Session expired (HTTP 401) — click Open Browser or Check Live to sign in again".to_owned();
        rec.last_checked_utc = Some(chrono::Utc::now());
        let _ = store.upsert_atomic(rec.clone()).await;
        return ToolOutcome::Failed {
            reason: format!("{reason} — session cookie expired; click Open Browser to re-login"),
        };
    }
    outcome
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
            let pin = params.get("pin").and_then(Value::as_str).filter(|s| !s.is_empty()).map(SecretString::new);
            tool.enable_authenticator(pipeline, Some(store.as_ref()), audit, rec, pin.as_ref()).await
        }
        "disable" => tool.disable_method(pipeline, audit, rec, &str_param(params, "method")).await,
        _ => match tool.fetch_configuration(pipeline, audit, rec).await {
            Ok(s) => ToolOutcome::Success {
                summary: format!("Primary 2FA: {} (TOTP={}, Email={}, Passkey={})", s.primary_media_type, s.authenticator_enabled, s.email_enabled, s.passkey_enabled),
                data: serde_json::to_value(s).ok(),
            },
            Err(e) => e,
        },
    }
}

fn map_clip_copy(res: Result<sam_core::tools::SensitiveClipboardExport, sam_core::tools::ToolWarningPopup>) -> ToolOutcome {
    match res {
        Ok(exp) => ToolOutcome::Success { summary: exp.summary, data: Some(json!({ "clipboard_text": exp.value.expose_secret() })) },
        Err(popup) => ToolOutcome::WarningPopup(popup),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_core::tools::ToolRegistry;

    #[test]
    fn every_builtin_registry_tool_is_wired_in_executor() {
        let reg = ToolRegistry::with_builtin_tools();
        assert_eq!(reg.len(), 25);
        for meta in reg.list_all() {
            assert!(
                SUPPORTED_TOOL_IDS.contains(&meta.id),
                "Registry tool '{}' is missing from SUPPORTED_TOOL_IDS",
                meta.id
            );
        }
        assert_eq!(
            parse_id_param(&json!({"gamepass_url": "https://www.roblox.com/game-pass/1984863458/VIP-Pass"}), &["gamepass_url"]),
            1984863458
        );
        assert_eq!(
            parse_id_param(&json!({"game_url": "https://www.roblox.com/games/2753915549/Blox-Fruits"}), &["game_url"]),
            2753915549
        );
    }
}
