//! Application-wide managed Tauri state and redacted IPC response envelope.
//!
//! @version 1.0.12
//! Changelog:
//! - 1.0.12 (2026-12-16): Pass data_dir to macOS/Linux runtimes, hydrate Windows launch mode & auto-773-Fix on startup, and track active_batch_launch_cancel cleanly.
//! - 1.0.11 (2026-12-15): Reuse update_and_links_commands::detect_host_os_device_name to keep state.rs compact.
//! - 1.0.10 (2026-12-15): Detect native host device name via 5-OS platform adapters and pass it into DeviceSyncEngine::load_or_create_with_device_name.
//! - 1.0.9 (2026-12-15): Hydrate network.respect_system_proxy on ReqwestTransportFactory at startup and hold pending_email_otp session state.
//! - 1.0.8 (2026-12-15): Hydrate persisted debug.mode_enabled flag from SAMData/config.toml alongside CLI/env triggers across all 5 OSes.
//! - 1.0.7 (2026-12-15): Share reusable DeviceSyncClient across commands/runtime and hold opt-in debug_mode_enabled flag + debug_vault_snapshot for Debug Lab.
//! - 1.0.6 (2026-12-14): Hold global interactive 2FA pending_challenges queue and maintenance_shutdown token in SamAppState.
//! - 1.0.5 (2026-12-14): Hold `DeviceSyncRuntimeHandles` (LAN server + Iroh P2P QUIC node + cancellation) cleanly in a single field.
//! - 1.0.4 (2026-12-14): Add Multi-Device E2E Sync engine, LAN listener handle, cancellation token, and Arc-shared vault handle for background auto-sync.
//! - 1.0.3 (2026-12-14): Restore persisted Multi-Instance and 773-Fix toggle states from portable SAMData/config.toml on startup.
//! - 1.0.2 (2026-12-14): Hold active inbound Quick Login session in memory and share recent_logs via Arc for live audit stream mirroring.
//! - 1.0.1 (2026-12-13): Align ConfigRegistry RwLock, AuditLogEntry, GeoIpProber::from_config, and ProxyRouter trait object.
//! - 1.0.0 (2026-12-13): Initial SamAppState wiring ConfigRegistry, AuditLogger, VietnamLoginGuard, ProxyRouter, Pipeline, Vault, and OS PlatformRuntime.

use crate::browser::IsolatedWebviewManager;
use crate::commands::challenge_commands::PendingChallengeEntry;
use crate::commands::sync_runtime::DeviceSyncRuntimeHandles;
use crate::commands::update_and_links_commands::detect_host_os_device_name;
use sam_core::account::AccountRecord;
use sam_core::config::ConfigRegistry;
use sam_core::diagnostics::{AuditLogEntry, StructuredAuditLogger};
use sam_core::error::{SamError, SerializableError};
use sam_core::launcher::PlatformClientRuntime;
use sam_core::proxy::{
    ProxyAssignmentResolver, ProxyPoolConfig, ProxyProfile, ProxyRouter, ProxyRoutingPolicy,
    ReqwestTransportFactory,
};
use sam_core::region::{GeoIpProber, VietnamLoginGuard};
use sam_core::remote::{
    DeviceSyncClient, DeviceSyncEngine, LocalLoopbackApiServer, MobileCompanionPairingServer,
};
use sam_core::roblox_api::auth::{EmailOtpChallenge, InboundQuickLoginSession};
use sam_core::roblox_api::pipeline::RobloxHttpPipeline;
use sam_core::storage::AtomicVaultStore;
use sam_core::tools::ToolRegistry;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use tokio::sync::RwLock;
use tokio_util::sync::CancellationToken;

/// Platform runtime alias selected at compile time for the current OS.
#[cfg(target_os = "windows")]
pub type HostPlatformRuntime = sam_platform_windows::WindowsPlatformRuntime;
/// Platform runtime alias selected at compile time for macOS.
#[cfg(target_os = "macos")]
pub type HostPlatformRuntime = sam_platform_macos::MacOsPlatformRuntime;
/// Platform runtime alias selected at compile time for Linux.
#[cfg(target_os = "linux")]
pub type HostPlatformRuntime = sam_platform_linux::LinuxPlatformRuntime;

/// Typed IPC response wrapper returned by every Tauri command.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SamCommandResponse<T> {
    /// True if the command succeeded without error.
    pub ok: bool,
    /// Optional structured payload on success.
    pub data: Option<T>,
    /// Secret-redacted structured error on failure.
    pub error: Option<SerializableError>,
}

impl<T> SamCommandResponse<T> {
    /// Creates a successful typed IPC response.
    pub fn success(data: T) -> Self { Self { ok: true, data: Some(data), error: None } }
    /// Creates a failed, secret-redacted IPC response from `SamError`.
    pub fn failure(err: SamError) -> Self { Self { ok: false, data: None, error: Some(err.to_serializable()) } }
    /// Converts a `SamResult<T>` directly into a `SamCommandResponse<T>`.
    pub fn from_result(res: Result<T, SamError>) -> Self {
        match res { Ok(data) => Self::success(data), Err(err) => Self::failure(err) }
    }
}

/// Shared managed runtime state held by Tauri across all windows and IPC commands.
pub struct SamAppState {
    /// Root application data directory (`vault.samv`, `logs/`, `profiles/`, `config.toml`).
    pub data_dir: PathBuf,
    /// Schema-validated runtime configuration registry.
    pub config: RwLock<ConfigRegistry>,
    /// Redaction-enforced JSONL audit logger and live console stream.
    pub audit_logger: Arc<StructuredAuditLogger>,
    /// In-memory ring buffer of recent redacted audit entries for instant Live Console hydration.
    pub recent_logs: Arc<RwLock<Vec<AuditLogEntry>>>,
    /// Mandatory Vietnam region login guard.
    pub vietnam_guard: Arc<VietnamLoginGuard>,
    /// Central per-account proxy router.
    pub proxy_resolver: Arc<ProxyAssignmentResolver>,
    /// Shared HTTP/SOCKS transport factory.
    pub transport_factory: Arc<ReqwestTransportFactory>,
    /// Unified Roblox HTTP pipeline enforcing proxy, CSRF, and 2FA challenge resolution.
    pub pipeline: Arc<RobloxHttpPipeline<VietnamLoginGuard>>,
    /// Built-in 26-tool metadata catalog.
    pub tool_registry: Arc<ToolRegistry>,
    /// Isolated per-account native WebView lifecycle manager.
    pub webviews: Arc<IsolatedWebviewManager>,
    /// Desktop QR pairing & E2E encrypted command server for Mobile Companion.
    pub companion_server: Arc<MobileCompanionPairingServer>,
    /// Multi-device LAN pairing & 3-tier E2E vault sync engine.
    pub device_sync: Arc<DeviceSyncEngine>,
    /// Shared HTTP client reused across all LAN/Relay sync and bounded unpair dispatches.
    pub sync_client: Arc<DeviceSyncClient>,
    /// Active LAN HTTP listener, persistent Iroh P2P QUIC node, and auto-sync cancel handle.
    pub sync_handles: Arc<DeviceSyncRuntimeHandles>,
    /// Opt-in Debug Lab mode flag (`--debug-mode`, `SAM_DEBUG_MODE=1`, or explicit runtime toggle).
    pub debug_mode_enabled: Arc<AtomicBool>,
    /// Optional in-memory vault snapshot captured inside Debug Lab for 1-click rollback.
    pub debug_vault_snapshot: Arc<RwLock<Option<Vec<AccountRecord>>>>,
    /// Active encrypted vault store (`None` while locked).
    pub vault: Arc<RwLock<Option<Arc<AtomicVaultStore>>>>,
    /// Managed proxy inventory.
    pub proxies: RwLock<Vec<ProxyProfile>>,
    /// Managed proxy pools.
    pub proxy_pools: RwLock<Vec<ProxyPoolConfig>>,
    /// Optional running loopback HTTP API server (disabled by default).
    pub loopback_server: RwLock<Option<LocalLoopbackApiServer>>,
    /// Active batch tool cancellation token.
    pub active_batch_cancel: RwLock<Option<CancellationToken>>,
    /// Active sequential batch game launch cancellation token.
    pub active_batch_launch_cancel: RwLock<Option<CancellationToken>>,
    /// Active inbound Roblox Quick Login session (holds zeroized `private_key` strictly in Rust).
    pub inbound_quick_login: RwLock<Option<InboundQuickLoginSession>>,
    /// Active passwordless Email One-Time Code challenge session awaiting user verification code.
    pub pending_email_otp: RwLock<Option<EmailOtpChallenge>>,
    /// Global FIFO queue of interactive 2FA/challenge prompts awaiting user verification.
    pub pending_challenges: Arc<RwLock<Vec<PendingChallengeEntry>>>,
    /// Cooperative shutdown token for the continuous background cookie refresh loop.
    pub maintenance_shutdown: CancellationToken,
    /// Native host OS runtime adapter.
    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
    pub platform_runtime: Arc<HostPlatformRuntime>,
}

impl SamAppState {
    /// Initializes all core services rooted under `data_dir`.
    pub fn initialize(data_dir: PathBuf) -> Result<Self, SamError> {
        std::fs::create_dir_all(&data_dir)?;
        let config_path = data_dir.join("config.toml");
        let config_val = if config_path.is_file() {
            ConfigRegistry::load_toml(&config_path).unwrap_or_else(|_| ConfigRegistry::with_defaults())
        } else {
            ConfigRegistry::with_defaults()
        };

        let logs_dir = data_dir.join("logs");
        let audit_logger = Arc::new(StructuredAuditLogger::new(logs_dir, 2 * 1024 * 1024, 5)?);

        let geo_prober = Arc::new(GeoIpProber::from_config(&config_val)?);
        let vietnam_guard = Arc::new(VietnamLoginGuard::new(geo_prober, true));

        let proxy_resolver = Arc::new(ProxyAssignmentResolver::new(
            ProxyRoutingPolicy::AllowDirectFallback,
        ));
        let router_dyn: Arc<dyn ProxyRouter> = proxy_resolver.clone();
        let transport_factory = Arc::new(ReqwestTransportFactory::new(15_000));
        transport_factory
            .set_respect_system_proxy(config_val.get_bool("network.respect_system_proxy").unwrap_or(true));

        let twostep_url = config_val.get_str("roblox.twostep_base_url").unwrap_or("https://twostepverification.roblox.com").to_owned();
        let apis_url = config_val.get_str("roblox.apis_base_url").unwrap_or("https://apis.roblox.com").to_owned();
        let pipeline = Arc::new(RobloxHttpPipeline::new(
            router_dyn, Arc::clone(&transport_factory), Arc::clone(&vietnam_guard), twostep_url, apis_url,
        ));
        let webviews = Arc::new(IsolatedWebviewManager::new(data_dir.join("profiles")));
        let companion_server = Arc::new(MobileCompanionPairingServer::new("Strata Desktop", "127.0.0.1:7964"));
        let device_sync = Arc::new(DeviceSyncEngine::load_or_create_with_device_name(
            data_dir.clone(), Some(detect_host_os_device_name()),
        ));

        #[cfg(target_os = "windows")]
        let platform_runtime = {
            let rt = sam_platform_windows::WindowsPlatformRuntime::new(Vec::new())?;
            rt.set_direct_exe_mode(
                config_val.get_str("launch.windows_launch_mode").unwrap_or("protocol").eq_ignore_ascii_case("direct_exe"),
            );
            Arc::new(rt)
        };
        #[cfg(target_os = "macos")]
        let platform_runtime = Arc::new(sam_platform_macos::MacOsPlatformRuntime::with_data_dir(data_dir.clone()));
        #[cfg(target_os = "linux")]
        let platform_runtime = Arc::new(sam_platform_linux::LinuxPlatformRuntime::with_data_dir(data_dir.clone()));

        #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
        {
            let multi_on = config_val.get_bool("launch.multi_instance_enabled").unwrap_or(false);
            if multi_on {
                match platform_runtime.set_multi_instance(true) {
                    Ok(_) => { let _ = audit_logger.log(sam_core::diagnostics::AuditLevel::Info, "launcher", "Restored persisted Multi-Instance state (ON) from SAMData/config.toml", None); }
                    Err(err) => { let _ = audit_logger.log(sam_core::diagnostics::AuditLevel::Warn, "launcher", &format!("Could not restore Multi-Instance on startup: {}", err.message()), None); }
                }
            }
            let auto_773 = multi_on && config_val.get_bool("launch.auto_lock_cookies_on_multi").unwrap_or(true);
            if config_val.get_bool("launch.cookies_773_lock_enabled").unwrap_or(false) || auto_773 {
                if let Err(err) = platform_runtime.set_cookies_773_lock(true) {
                    let _ = audit_logger.log(sam_core::diagnostics::AuditLevel::Warn, "launcher", &format!("Could not lock RobloxCookies.dat on startup: {}", err.message()), None);
                }
            }
        }

        let debug_env = config_val.get_bool("debug.mode_enabled").unwrap_or(false)
            || std::env::var("SAM_DEBUG_MODE")
                .map(|v| matches!(v.trim(), "1" | "true" | "TRUE" | "yes"))
                .unwrap_or(false)
            || std::env::args().any(|a| a == "--debug-mode" || a == "--debug");

        Ok(Self {
            data_dir,
            config: RwLock::new(config_val),
            audit_logger,
            recent_logs: Arc::new(RwLock::new(Vec::new())),
            vietnam_guard,
            proxy_resolver,
            transport_factory,
            pipeline,
            tool_registry: Arc::new(ToolRegistry::with_builtin_tools()),
            webviews,
            companion_server,
            device_sync,
            sync_client: Arc::new(DeviceSyncClient::new()),
            sync_handles: Arc::new(DeviceSyncRuntimeHandles::new()),
            debug_mode_enabled: Arc::new(AtomicBool::new(debug_env)),
            debug_vault_snapshot: Arc::new(RwLock::new(None)),
            vault: Arc::new(RwLock::new(None)),
            proxies: RwLock::new(Vec::new()),
            proxy_pools: RwLock::new(Vec::new()),
            loopback_server: RwLock::new(None),
            active_batch_cancel: RwLock::new(None),
            active_batch_launch_cancel: RwLock::new(None),
            inbound_quick_login: RwLock::new(None),
            pending_email_otp: RwLock::new(None),
            pending_challenges: Arc::new(RwLock::new(Vec::new())),
            maintenance_shutdown: CancellationToken::new(),
            #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
            platform_runtime,
        })
    }

    /// Spawns a background task mirroring every `StructuredAuditLogger` entry into `recent_logs`.
    pub fn spawn_audit_mirror(&self) {
        let mut rx = self.audit_logger.subscribe();
        let recent = Arc::clone(&self.recent_logs);
        tauri::async_runtime::spawn(async move {
            while let Ok(entry) = rx.recv().await {
                let mut buf = recent.write().await;
                buf.push(entry);
                if buf.len() > 500 {
                    let excess = buf.len() - 500;
                    buf.drain(..excess);
                }
            }
        });
    }

    /// Appends a redacted audit log entry to disk and the live console stream.
    pub async fn record_audit(&self, level: sam_core::diagnostics::AuditLevel, component: &str, message: &str) {
        let _ = self.audit_logger.log(level, component, message, None);
    }

    /// Returns the vault file path inside `data_dir`.
    pub fn vault_file_path(&self) -> PathBuf { self.data_dir.join("vault.samv") }

    /// Returns a cloned `Arc<AtomicVaultStore>` or `VaultLocked` if not yet unlocked.
    pub async fn require_vault(&self) -> Result<Arc<AtomicVaultStore>, SamError> {
        self.vault.read().await.clone().ok_or_else(|| SamError::vault_locked("Vault is locked; unlock vault first"))
    }

    /// Releases native locks, closes isolated WebViews, and stops background servers on exit.
    pub async fn shutdown_cleanly(&self, app: &tauri::AppHandle) {
        self.maintenance_shutdown.cancel();
        if let Some(cancel) = self.active_batch_cancel.write().await.take() { cancel.cancel(); }
        if let Some(cancel) = self.active_batch_launch_cancel.write().await.take() { cancel.cancel(); }
        self.webviews.close_all(app).await;
        self.sync_handles.shutdown().await;
        if let Some(srv) = self.loopback_server.write().await.take() { srv.shutdown().await; }
        #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
        {
            let _ = self.platform_runtime.set_multi_instance(false);
            let _ = self.platform_runtime.set_cookies_773_lock(false);
        }
    }
}
