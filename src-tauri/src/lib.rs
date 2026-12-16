//! Tauri v2 application shell library for Strata Account Manager (`SAM`).
//!
//! @version 1.0.24
//! Changelog:
//! - 1.0.24 (2026-12-16): Register launcher_batch_commands (batch launch/cancel, protocol handler, macOS/Linux slot management) and mobile_deep_link_commands (native Android/iOS deep-link & package detection).
//! - 1.0.23 (2026-12-16): Register extension_import_commands and per-extension enable/remove/folder-open IPC handlers.
//! - 1.0.22 (2026-12-16): Wire extension_profile_commands into invoke_handler.
//! - 1.0.21 (2026-12-16): Bootstrap SAMData/Extensions/README.txt on desktop startup and register extension_commands and external_chromium_commands.
//! - 1.0.20 (2026-12-15): Register media_commands (avatars + Top 20 playing), servers_resolve_join_link, mobile_dispatch_launch_target, system_check_update_notice, and system_open_external_url.
//! - 1.0.19 (2026-12-15): Register Email OTP sign-in, Open Multi-Browser (2+), 5-OS Export Accounts picker, Creator Experience Picker, and current Birthdate commands.
//! - 1.0.18 (2026-12-15): Register challenge_commands::challenge_refresh for live 2FA challenge renewal.
//! - 1.0.17 (2026-12-15): Restrict portable exe-adjacent SAMData folder to Windows/unpacked Linux so macOS .app bundles and Mobile always use OS app_data_dir, and register vault_import_accounts_bytes.
//! - 1.0.16 (2026-12-15): Register sync_confirm_peer_disconnect, sync_dismiss_disconnect_notice, and opt-in Debug Lab commands.
//! - 1.0.15 (2026-12-14): Register native mobile browser plugin on iOS/Android, spawn continuous 6h cookie refresh runtime, and register challenge queue + batch copy commands.
//! - 1.0.14 (2026-12-14): Pass `AppHandle` to `sync_runtime::spawn_device_sync_runtime` for live frontend pairing & vault merge event emission.
//! - 1.0.13 (2026-12-14): Register Android Multi-Instance package slot & mobile deep-link launch commands (`mobile_list_android_slots`, `mobile_upsert_android_slot`, `mobile_delete_android_slot`, `mobile_build_launch_uri`).
//! - 1.0.12 (2026-12-14): Invoke `sync_runtime::spawn_device_sync_runtime` after splitting background sync runtime from `sync_commands`.
//! - 1.0.11 (2026-12-14): Register Multi-Device E2E Sync commands and start LAN sync listener + background auto-sync loop on setup.
//! - 1.0.10 (2026-12-14): Register native OS Save As / Open File transfer commands (`vault_export_accounts_with_dialog`, `vault_import_accounts_with_dialog`).
//! - 1.0.9 (2026-12-14): Register 6-format account export/import and Exports folder commands from transfer_commands.rs.
//! - 1.0.8 (2026-12-14): Register batch multi-account avatar & profile inspector command (`servers_inspect_users_batch`).
//! - 1.0.7 (2026-12-14): Register explorer state persistence commands (system_load_explorer_state, system_save_explorer_state).
//! - 1.0.6 (2026-12-14): Route outfit lookup/equip commands through outfit_commands.rs.
//! - 1.0.5 (2026-12-14): Wire quick_login_commands (start/poll/cancel/approve), tools_run_batch_generic, and live audit stream mirror on setup.
//! - 1.0.4 (2026-12-13): Route desktop integration commands through desktop_integration_commands module.
//! - 1.0.3 (2026-12-13): Register direct login, external Chromium + CRX sync, Server Explorer, full 24-tool dispatcher, and Start with Windows commands.
//! - 1.0.2 (2026-12-13): Wire tools_batch_commands after splitting batch tool handlers.
//! - 1.0.0 (2026-12-13): Initial thin Tauri shell wired to sam-core.

/// Isolated per-account WebView manager and CRX2/CRX3 external Chromium extension sync.
pub mod browser;
/// Typed Tauri IPC command modules.
pub mod commands;
/// Managed application state and redacted IPC response envelope.
pub mod state;

use crate::commands::{
    auth_commands, auth_login_commands, challenge_commands, debug_commands, debug_sim_commands,
    desktop_integration_commands, email_otp_commands, experience_picker_commands,
    extension_commands, extension_import_commands, extension_profile_commands,
    external_chromium_commands, file_export_dialog, launcher_batch_commands,
    launcher_commands, launcher_platform_commands, maintenance_runtime, media_commands,
    mobile_deep_link_commands,
    mobile_launch_commands, multi_browser_commands, outfit_commands, proxy_commands,
    quick_login_commands, servers_commands, sync_commands, sync_runtime, system_commands,
    tools_batch_commands, tools_commands, tools_dispatch_commands, transfer_commands,
    update_and_links_commands, vault_commands,
};
use crate::state::SamAppState;
use std::path::PathBuf;
use tauri::Manager;

/// Returns the immutable SAM runtime identity banner to the frontend.
#[tauri::command]
fn get_runtime_identity() -> String {
    sam_core::runtime_identity()
}

/// Resolves a zero-install portable `SAMData/` folder next to the executable on Windows (and
/// unpacked Linux binaries), while always using OS `app_data_dir()` on macOS, iOS, and Android
/// so signed `.app` bundles and mobile sandboxes are never polluted.
fn resolve_portable_data_dir(app: &tauri::App) -> PathBuf {
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    if let Ok(exe_path) = std::env::current_exe()
        && let Some(exe_dir) = exe_path.parent()
    {
        let dir_str = exe_dir.to_string_lossy();
        let allow_portable = cfg!(target_os = "windows")
            || (!dir_str.starts_with("/usr") && !dir_str.starts_with("/tmp/.mount_"));
        if allow_portable {
            let portable = exe_dir.join("SAMData");
            if std::fs::create_dir_all(&portable).is_ok() {
                return portable;
            }
        }
    }
    app.path()
        .app_data_dir()
        .unwrap_or_else(|_| PathBuf::from("SAMData"))
}

/// Launches the Tauri v2 application runtime with clean exit teardown.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[allow(unused_mut)]
    let mut builder = tauri::Builder::default();
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        builder = builder.plugin(tauri_plugin_sam_mobile_browser::init());
    }
    let builder = builder
        .setup(|app| {
            let data_dir = resolve_portable_data_dir(app);
            #[cfg(desktop)]
            {
                let _ = sam_core::extensions::ExtensionReadmeBootstrap::ensure_dir_with_readme(
                    &data_dir.join("Extensions"),
                );
            }
            let app_state = SamAppState::initialize(data_dir)
                .map_err(|err| std::io::Error::other(err.message().to_owned()))?;
            app_state.spawn_audit_mirror();
            sync_runtime::spawn_device_sync_runtime(app.handle().clone(), &app_state);
            maintenance_runtime::spawn_cookie_refresh_runtime(
                app.handle().clone(),
                app_state.maintenance_shutdown.clone(),
            );
            app.manage(app_state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_runtime_identity,
            // Vault & Importers
            vault_commands::vault_status,
            vault_commands::vault_unlock_or_create,
            vault_commands::vault_list_accounts,
            vault_commands::vault_add_accounts_bulk,
            vault_commands::vault_update_account_meta,
            vault_commands::vault_delete_accounts,
            vault_commands::vault_import_legacy_ram,
            vault_commands::vault_import_external_bundle,
            transfer_commands::vault_export_accounts_with_dialog,
            transfer_commands::vault_import_accounts_with_dialog,
            transfer_commands::vault_import_accounts_bytes,
            transfer_commands::system_open_exports_folder,
            // Auth, VietnamLoginGuard, Isolated WebView & Quick Login
            auth_commands::auth_check_vietnam_guard,
            auth_commands::auth_recheck_vietnam_guard,
            auth_commands::auth_issue_vn_continue_once,
            auth_commands::auth_open_isolated_webview,
            auth_commands::auth_close_isolated_webview,
            multi_browser_commands::auth_open_multi_browser,
            email_otp_commands::auth_send_email_otp,
            email_otp_commands::auth_verify_email_otp,
            quick_login_commands::auth_start_quick_login,
            quick_login_commands::auth_poll_quick_login,
            quick_login_commands::auth_cancel_quick_login,
            quick_login_commands::auth_approve_quick_login,
            auth_login_commands::auth_login_credentials,
            auth_login_commands::auth_login_cookie,
            external_chromium_commands::auth_launch_external_chromium,
            extension_commands::auth_sync_extensions_folder,
            extension_commands::extensions_get_status,
            extension_commands::extensions_add_links,
            extension_commands::extensions_open_folder,
            extension_commands::extensions_set_enabled,
            extension_commands::extensions_remove,
            extension_commands::extensions_open_item_folder,
            extension_import_commands::extensions_pick_and_import_files,
            extension_import_commands::extensions_pick_and_import_folder,
            extension_import_commands::extensions_import_dropped_paths,
            extension_profile_commands::extensions_scan_profile_installed,
            extension_profile_commands::extensions_import_from_profile,
            extension_profile_commands::extensions_pick_custom_browser,
            extension_profile_commands::extensions_clear_custom_browser,
            // Servers, VIP/Invite Links, Top 20 Playing, Player Finder, Universe Sub-Places & Outfits
            servers_commands::servers_fetch_list,
            servers_commands::servers_probe_region_ping,
            servers_commands::servers_resolve_vip_link,
            servers_commands::servers_resolve_join_link,
            servers_commands::servers_player_finder_scan,
            servers_commands::servers_list_universe_places,
            media_commands::media_get_account_avatars,
            media_commands::media_prune_unused_avatars,
            media_commands::servers_get_top_playing_experiences,
            outfit_commands::servers_fetch_user_outfits,
            outfit_commands::servers_inspect_users_batch,
            outfit_commands::servers_equip_outfit,
            // Proxy Pool & Routing
            proxy_commands::proxy_list_all,
            proxy_commands::proxy_import_lines,
            proxy_commands::proxy_delete,
            proxy_commands::proxy_multi_check,
            proxy_commands::proxy_upsert_pool,
            proxy_commands::proxy_list_pools,
            proxy_commands::proxy_assign_accounts,
            // Launcher, Multi-Instance, 773-Fix, FastFlags & Window Grid
            launcher_commands::launcher_discover_channels,
            launcher_commands::launcher_set_multi_instance,
            launcher_commands::launcher_multi_instance_status,
            launcher_commands::launcher_set_cookies_773_lock,
            launcher_commands::launcher_list_running_sessions,
            launcher_commands::launcher_arrange_windows,
            launcher_commands::launcher_patch_fast_flags,
            launcher_commands::launcher_launch_account,
            launcher_batch_commands::launcher_launch_batch,
            launcher_batch_commands::launcher_cancel_batch,
            launcher_platform_commands::launcher_get_protocol_handler,
            launcher_platform_commands::launcher_list_linux_sober_profiles,
            launcher_platform_commands::launcher_delete_linux_sober_profile,
            launcher_platform_commands::launcher_cleanup_macos_slots,
            // 26 Account Tools, Batch Runner & Interactive 2FA Challenge Queue
            tools_commands::tools_list_catalog,
            tools_commands::tools_run_copy_password,
            tools_commands::tools_run_copy_credentials,
            tools_commands::tools_run_copy_username,
            tools_commands::tools_run_copy_batch,
            tools_commands::tools_run_export_text,
            file_export_dialog::tools_export_accounts_with_dialog,
            experience_picker_commands::tools_list_account_experiences,
            experience_picker_commands::tools_fetch_account_birthdate,
            tools_batch_commands::tools_run_check_live_batch,
            tools_batch_commands::tools_run_check_robux_batch,
            tools_batch_commands::tools_run_batch_generic,
            tools_batch_commands::tools_cancel_active_batch,
            tools_dispatch_commands::tools_execute_single,
            challenge_commands::challenge_list_pending,
            challenge_commands::challenge_send_code,
            challenge_commands::challenge_refresh,
            challenge_commands::challenge_submit_and_replay,
            challenge_commands::challenge_dismiss,
            // System, Config, Mobile QR Pairing, Loopback API, Notch, Autostart & Console
            system_commands::system_get_runtime_summary,
            system_commands::system_get_config_entries,
            system_commands::system_set_config_value,
            system_commands::system_create_mobile_pairing_qr,
            system_commands::system_list_paired_devices,
            system_commands::system_revoke_paired_device,
            system_commands::system_toggle_loopback_api,
            system_commands::system_toggle_floating_notch,
            system_commands::system_get_recent_audit_logs,
            desktop_integration_commands::system_get_autostart,
            desktop_integration_commands::system_set_autostart,
            desktop_integration_commands::system_discover_external_browsers,
            desktop_integration_commands::system_load_explorer_state,
            desktop_integration_commands::system_save_explorer_state,
            update_and_links_commands::system_check_update_notice,
            update_and_links_commands::system_open_external_url,
            // Multi-Device E2E Sync (LAN Pairing + Auto Two-Way / One-Way + Cross-Network Relay)
            sync_commands::sync_get_state,
            sync_commands::sync_update_settings,
            sync_commands::sync_create_pairing_offer,
            sync_commands::sync_join_pairing_offer,
            sync_commands::sync_set_peer_mode,
            sync_commands::sync_run_now,
            sync_commands::sync_unpair_device,
            sync_commands::sync_unpair_all,
            sync_commands::sync_confirm_peer_disconnect,
            sync_commands::sync_dismiss_disconnect_notice,
            // Opt-in Debug Lab commands (disabled by default in standard mode)
            debug_commands::debug_get_mode,
            debug_commands::debug_set_mode,
            debug_commands::debug_snapshot_vault,
            debug_commands::debug_restore_vault,
            debug_commands::debug_set_account_state,
            debug_commands::debug_run_live_die_roundtrip,
            debug_sim_commands::debug_inject_mock_peer,
            debug_sim_commands::debug_clear_mock_peers,
            debug_sim_commands::debug_inject_mock_challenge,
            // Mobile Deep-Link & Android Multi-Instance Package Slots
            mobile_launch_commands::mobile_list_android_slots,
            mobile_launch_commands::mobile_upsert_android_slot,
            mobile_launch_commands::mobile_delete_android_slot,
            mobile_launch_commands::mobile_build_launch_uri,
            mobile_launch_commands::mobile_dispatch_launch_target,
            mobile_deep_link_commands::mobile_detect_installed_packages,
            mobile_deep_link_commands::mobile_launch_deep_link,
        ]);

    let app = match builder.build(tauri::generate_context!()) {
        Ok(a) => a,
        Err(err) => {
            eprintln!("[SAM][FATAL] Failed building Tauri application: {err}");
            return;
        }
    };

    app.run(|app_handle, event| {
        if let tauri::RunEvent::Exit = event
            && let Some(state) = app_handle.try_state::<SamAppState>()
        {
            tauri::async_runtime::block_on(state.shutdown_cleanly(app_handle));
        }
    });
}
