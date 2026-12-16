//! External Chromium launch IPC wiring VietnamLoginGuard, Per-Account Proxy bridge, Chrome 137+ CDP, and two-way storage sync.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-16): Honor browser.extension_storage_sync_enabled toggle on both pre/post-launch sync and run clean store-first/ZIP-fallback promotion + immediate sync_all inside spawn_exit_watcher.
//! - 1.0.1 (2026-12-16): Compact launch diagnostics and post-exit storage/profile watcher cleanly below 300 lines.
//! - 1.0.0 (2026-12-16): Initial external_chromium_commands enforcing VietnamLoginGuard, LocalLoopbackProxyBridge, paired CLI flags, Chrome 137+ CDP verification + WARN reporting, two-way storage sync, and post-exit profile extension detection.

use crate::browser::{ChromiumBrowserDiscovery, ExternalBrowserLaunchOptions, ExternalChromiumLauncher};
use crate::commands::extension_commands::forward_extension_logs;
use crate::state::{SamAppState, SamCommandResponse};
use sam_core::diagnostics::{AuditLevel, StructuredAuditLogger};
use sam_core::error::SamError;
use sam_core::extensions::{
    CdpExtensionLoader, ExtensionDedupRegistry, ExtensionItemStatus, ExtensionMutator,
    ExtensionSyncCoordinator, ProfileExtensionImporter, StorageSyncReport,
};
use sam_core::proxy::{
    LocalAuthRelayHandle, LocalLoopbackProxyBridge, ProxyRouter, ReqwestTransportFactory,
    ResolvedTransport,
};
use sam_core::region::{
    ContinueAnywayOnceToken, LoginTouchpoint, RegionLoginGate, RegionVerdict, VietnamLoginAdvisory,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::Child;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};
use uuid::Uuid;

/// Outcome returned when launching an isolated external Chromium browser session.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum ExternalBrowserLaunchOutcome {
    /// Paused because the active connection exits in Vietnam; UI must display `VietnamWarningModal`.
    VietnamWarning {
        /// Structured English region advisory.
        advisory: VietnamLoginAdvisory,
    },
    /// External Chromium launched cleanly with isolated profile, proxy relay, and extension diagnostics.
    Launched {
        /// Spawned browser OS process ID.
        pid: u32,
        /// Friendly browser display name and version.
        browser_name: String,
        /// Executable path spawned.
        browser_path: String,
        /// How extensions were loaded (`none`, `cli_flags`, `cdp_loaded`, or `cdp_blocked`).
        load_mode: String,
        /// Human-readable names of active extensions scheduled or verified loaded.
        loaded_extensions: Vec<String>,
        /// Optional visible warning banner when Google Chrome 137+ rejects CDP loading.
        extension_warning: Option<String>,
        /// Number of extension storage files merged into this profile before launch.
        pre_sync_files: usize,
    },
}

/// Launches an isolated external Chromium browser with mandatory `VietnamLoginGuard`, per-account
/// `LocalLoopbackProxyBridge` routing, synchronized extensions, Chrome 137+ CDP handling, and safe
/// two-way extension storage sync.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn auth_launch_external_chromium(
    app: AppHandle,
    state: State<'_, SamAppState>,
    account_id: Uuid,
    browser_exe: Option<String>,
    start_url: Option<String>,
    proxy_id: Option<String>,
    override_token_id: Option<Uuid>,
) -> Result<SamCommandResponse<ExternalBrowserLaunchOutcome>, ()> {
    let target_url = start_url.filter(|u| !u.trim().is_empty()).unwrap_or_else(|| "https://www.roblox.com/login".to_owned());

    // 1. Resolve per-account or explicit proxy transport and enforce mandatory VietnamLoginGuard.
    let resolved_transport = resolve_effective_transport(&state, account_id, proxy_id.as_deref()).await;
    let probe_transport = resolved_transport.to_probe_transport();
    let token = override_token_id.map(|token_id| ContinueAnywayOnceToken { token_id });
    if target_url.to_ascii_lowercase().contains("roblox.com") {
        match state.vietnam_guard.evaluate_before_login(LoginTouchpoint::BrowserInteractiveLogin, &probe_transport, token.as_ref()).await {
            Ok(RegionVerdict::VietnamWarning(advisory)) => {
                state.record_audit(AuditLevel::Warn, "browser", "Paused external Chromium launch: Vietnam exit IP detected by VietnamLoginGuard").await;
                return Ok(SamCommandResponse::success(ExternalBrowserLaunchOutcome::VietnamWarning { advisory }));
            }
            Ok(RegionVerdict::Allowed { .. }) => {}
            Err(err) => return Ok(SamCommandResponse::failure(err)),
        }
    }

    // 2. Sync SAMData/Extensions/ first and forward structured logs to Live Console.
    let ext_src = state.data_dir.join("Extensions");
    let ext_unpacked = state.data_dir.join("ExtensionsUnpacked");
    let sync_summary = match ExtensionSyncCoordinator::new().sync_all(&ext_src, &ext_unpacked, &state.transport_factory).await {
        Ok(s) => s,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    forward_extension_logs(&state, &sync_summary.logs).await;

    // 3. Discover & rank browsers (Chromium/CfT/Brave/Edge preferred ahead of Google Chrome 137+).
    let (custom_browser_path, auto_import_after_exit, storage_sync_enabled) = {
        let cfg = state.config.read().await;
        (
            cfg.get_str("browser.external_chromium_path").unwrap_or("").to_owned(),
            cfg.get_bool("browser.auto_import_profile_extensions").unwrap_or(false),
            cfg.get_bool("browser.extension_storage_sync_enabled").unwrap_or(true),
        )
    };
    let custom_opt = (!custom_browser_path.trim().is_empty()).then_some(custom_browser_path.as_str());
    let discovered = ExternalChromiumLauncher::discover_browsers(custom_opt);
    let explicit_exe = browser_exe.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let has_extensions = !sync_summary.active_launch_paths.is_empty();
    let Some(browser) = ChromiumBrowserDiscovery::select_best(&discovered, explicit_exe, has_extensions) else {
        return Ok(SamCommandResponse::failure(SamError::process_launch(
            "No Chromium, Chrome for Testing, Brave, Microsoft Edge, or Google Chrome binary was detected",
        )));
    };

    // 4. Start loopback proxy relay when an upstream proxy is assigned.
    let proxy_relay = match resolved_transport {
        ResolvedTransport::Proxy(profile) => match LocalLoopbackProxyBridge::start(profile).await {
            Ok(relay) => Some(relay),
            Err(err) => return Ok(SamCommandResponse::failure(err)),
        },
        ResolvedTransport::Direct => None,
    };
    let proxy_flag = proxy_relay.as_ref().map(|r| r.local_proxy_url());

    // 5. Build launch spec + Direction-1 storage sync (shared -> profile) BEFORE spawn.
    let shared_storage = state.data_dir.join("ExtensionStorageShared");
    let profiles_root = state.data_dir.join("profiles");
    let opts = ExternalBrowserLaunchOptions {
        account_id,
        start_url: target_url,
        proxy_server: proxy_flag.clone(),
        profiles_root: profiles_root.clone(),
        shared_storage_root: Some(shared_storage.clone()),
        extension_launch_paths: sync_summary.active_launch_paths.clone(),
    };
    let spec = match ExternalChromiumLauncher::build_command(browser.clone(), &opts) {
        Ok(s) => s,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let pre_sync = if storage_sync_enabled {
        ExternalChromiumLauncher::sync_storage_before_launch(&shared_storage, &spec.profile_dir).unwrap_or_default()
    } else {
        state.record_audit(AuditLevel::Info, "extensions", "Skipped pre-launch extension storage sync (disabled in settings)").await;
        StorageSyncReport::default()
    };
    if pre_sync.files_copied > 0 {
        state.record_audit(AuditLevel::Info, "extensions", &format!("Pre-launch storage sync merged {} shared extension file(s) into profile", pre_sync.files_copied)).await;
    }

    // 6. Spawn Chromium and execute Chrome 137+ CDP fallback verification when applicable.
    let child = match ExternalChromiumLauncher::spawn(&spec) {
        Ok(c) => c,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let pid = child.id();
    let active_names: Vec<String> = sync_summary.items.iter().filter(|i| i.status == ExtensionItemStatus::Active).map(|i| format!("{} v{}", i.name, i.version)).collect();

    let (load_mode, extension_warning) = if !has_extensions {
        ("none".to_owned(), None)
    } else if let Some(cdp_port) = spec.cdp_debug_port {
        let cdp_report = CdpExtensionLoader::load_unpacked_extensions(cdp_port, &spec.cdp_extension_paths, 6_000).await;
        for loaded in &cdp_report.loaded {
            state.record_audit(AuditLevel::Info, "extensions", &format!("Chrome 137+ CDP loaded '{}' (runtime ID: {})", loaded.path, loaded.runtime_id)).await;
        }
        if !cdp_report.rejected.is_empty() || cdp_report.blocked_reason.is_some() {
            let reason = cdp_report.blocked_reason.unwrap_or_else(|| "Chrome rejected one or more unpacked extensions".to_owned());
            let warn_msg = format!(
                "Google Chrome 137+ removed --load-extension and blocked runtime CDP loading ({reason}). Switch to Microsoft Edge, Brave, Chromium, or Chrome for Testing in SAM's browser selector for reliable extension loading."
            );
            state.record_audit(AuditLevel::Warn, "extensions", &warn_msg).await;
            ("cdp_blocked".to_owned(), Some(warn_msg))
        } else {
            ("cdp_loaded".to_owned(), None)
        }
    } else {
        state.record_audit(AuditLevel::Info, "extensions", &format!("Passed {} extension(s) via --disable-extensions-except & --load-extension to {}: {}", active_names.len(), browser.display_name, active_names.join(", "))).await;
        ("cli_flags".to_owned(), None)
    };

    state.record_audit(AuditLevel::Info, "browser", &format!("Launched {} (PID {}, proxy: {}, load_mode: {})", browser.display_name, pid, if proxy_flag.is_some() { "isolated_relay" } else { "direct" }, load_mode)).await;

    spawn_exit_watcher(app, child, spec.profile_dir, shared_storage, profiles_root, state.data_dir.clone(), Arc::clone(&state.audit_logger), Arc::clone(&state.transport_factory), proxy_relay, auto_import_after_exit, storage_sync_enabled);

    Ok(SamCommandResponse::success(ExternalBrowserLaunchOutcome::Launched {
        pid,
        browser_name: browser.display_name,
        browser_path: browser.path,
        load_mode,
        loaded_extensions: active_names,
        extension_warning,
        pre_sync_files: pre_sync.files_copied,
    }))
}

#[allow(clippy::too_many_arguments)]
fn spawn_exit_watcher(
    app: AppHandle,
    mut child: Child,
    profile_dir: PathBuf,
    shared_storage: PathBuf,
    profiles_root: PathBuf,
    data_dir: PathBuf,
    audit_logger: Arc<StructuredAuditLogger>,
    transport_factory: Arc<ReqwestTransportFactory>,
    proxy_relay: Option<LocalAuthRelayHandle>,
    auto_import_after_exit: bool,
    storage_sync_enabled: bool,
) {
    tauri::async_runtime::spawn(async move {
        let sync_res = tokio::task::spawn_blocking(move || {
            if storage_sync_enabled {
                ExternalChromiumLauncher::wait_and_sync_storage_after_exit(child, &profile_dir, &shared_storage)
            } else {
                let _ = child.wait();
                Ok(StorageSyncReport::default())
            }
        })
        .await;
        if let Some(relay) = proxy_relay {
            relay.shutdown();
        }
        if storage_sync_enabled {
            match sync_res {
                Ok(Ok(rep)) => {
                    let _ = audit_logger.log(AuditLevel::Info, "extensions", &format!("Post-exit storage sync merged {} file(s) back to SAMData/ExtensionStorageShared/ ({} up-to-date, {} skipped)", rep.files_copied, rep.files_skipped_up_to_date, rep.files_skipped_locked), None);
                }
                Ok(Err(err)) => {
                    let _ = audit_logger.log(AuditLevel::Warn, "extensions", &format!("Post-exit storage sync failed: {}", err.message()), None);
                }
                Err(_) => {}
            }
        } else {
            let _ = audit_logger.log(AuditLevel::Info, "extensions", "Skipped post-exit extension storage sync (disabled in settings)", None);
        }

        let ext_src = data_dir.join("Extensions");
        let ext_unpacked = data_dir.join("ExtensionsUnpacked");
        let reg = ExtensionDedupRegistry::load(&ext_src.join("extension_registry.json"));
        let known_ids: BTreeSet<String> = reg.entries.values().filter_map(|e| e.store_id.clone()).collect();
        let newly_found = ProfileExtensionImporter::scan_profiles(&profiles_root, &known_ids);
        if !newly_found.is_empty() {
            if auto_import_after_exit {
                match ExtensionMutator::promote_profile_candidates(&ext_src, &ext_unpacked, &newly_found, &transport_factory).await {
                    Ok(report) => {
                        for entry in report.logs.iter().chain(report.summary.logs.iter()) {
                            let lvl = match entry.level.as_str() { "error" => AuditLevel::Error, "warn" => AuditLevel::Warn, _ => AuditLevel::Info };
                            let _ = audit_logger.log(lvl, "extensions", &entry.message, None);
                        }
                        let _ = app.emit("sam://extensions-updated", report.summary.active_dirs.len());
                    }
                    Err(err) => {
                        let _ = audit_logger.log(AuditLevel::Warn, "extensions", &format!("Auto-promote after exit failed: {}", err.message()), None);
                    }
                }
            }
            let _ = app.emit("sam://profile-extensions-detected", newly_found.len());
        }
    });
}

async fn resolve_effective_transport(
    state: &SamAppState,
    account_id: Uuid,
    explicit_proxy_id: Option<&str>,
) -> ResolvedTransport {
    if let Some(pid) = explicit_proxy_id.map(str::trim).filter(|s| !s.is_empty()) {
        let proxies = state.proxies.read().await;
        if let Some(profile) = proxies.iter().find(|p| p.id == pid) {
            return ResolvedTransport::Proxy(profile.clone());
        }
    }
    state.proxy_resolver.resolve_for_account(Some(account_id)).unwrap_or(ResolvedTransport::Direct)
}
