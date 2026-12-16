//! Secret-free vault DTO projections exchanged between Tauri IPC and the frontend UI.
//!
//! @version 1.0.6
//! Changelog:
//! - 1.0.6 (2026-12-16): Expose per-account `preferred_android_package` on AccountViewDto and UpdateAccountMetaInput.
//! - 1.0.5 (2026-12-15): Expose secret-free has_hba_key boolean and session_ip_country tag on AccountViewDto for HBA Bound vs Raw Cookie badges.
//! - 1.0.4 (2026-12-15): Add optional password and totp_secret update fields to UpdateAccountMetaInput for editing vault credentials directly.
//! - 1.0.3 (2026-12-14): Wire native macOS Keychain and Linux Secret Service sealing (with 0600 local fallback on headless hosts) into load_or_create_os_sealed_dek.
//! - 1.0.2 (2026-12-13): Add OS-sealed random 32-byte CSPRNG DEK helper using Windows DPAPI (vault.key.dpapi).
//! - 1.0.1 (2026-12-13): Pass explicit 20/60-day thresholds to cookie_aging_stage.

use sam_core::account::{
    AccountGroupOrder, AccountHealthStatus, AccountLoginSource, AccountRecord, CookieAgingStage,
};
use sam_core::error::{SamError, SamResult};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use uuid::Uuid;
use zeroize::Zeroizing;

const SAM_VAULT_DPAPI_ENTROPY: &[u8] = b"STRATA-ACCOUNT-MANAGER-DEK-V1\x00\x1f\x7a";

/// Loads or generates a random 32-byte CSPRNG vault key sealed via the host OS keyring
/// (Windows DPAPI, macOS Keychain, Linux Secret Service, with strict `0600` local fallback on headless systems).
pub fn load_or_create_os_sealed_dek(data_dir: &Path) -> SamResult<Zeroizing<[u8; 32]>> {
    let key_path = data_dir.join("vault.key.dpapi");
    if key_path.is_file() {
        let sealed = std::fs::read(&key_path)?;
        #[cfg(target_os = "windows")]
        let raw = sam_platform_windows::WindowsDpapiProtector::unprotect(
            &sealed,
            Some(SAM_VAULT_DPAPI_ENTROPY),
        )?;
        #[cfg(target_os = "macos")]
        let raw = if sealed.as_slice() == b"SAM-MACOS-KEYCHAIN-V1" {
            sam_platform_macos::MacOsKeychainManager::load_secret()?
        } else {
            sealed
        };
        #[cfg(target_os = "linux")]
        let raw = if sealed.as_slice() == b"SAM-LINUX-KEYRING-V1" {
            sam_platform_linux::LinuxSecretServiceManager::load_secret()?
        } else {
            sealed
        };
        #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
        let raw = sealed;

        let arr: [u8; 32] = raw.try_into().map_err(|_| {
            SamError::vault_corrupted("Sealed OS vault key file has an unexpected byte length")
        })?;
        return Ok(Zeroizing::new(arr));
    }

    // Generate 32 bytes of OS CSPRNG entropy (two v4 UUIDs = 256 random bits mixed with BLAKE3).
    let mut entropy = [0u8; 32];
    entropy[..16].copy_from_slice(Uuid::new_v4().as_bytes());
    entropy[16..].copy_from_slice(Uuid::new_v4().as_bytes());
    let dek = Zeroizing::new(*blake3::hash(&entropy).as_bytes());

    #[cfg(target_os = "windows")]
    let sealed = sam_platform_windows::WindowsDpapiProtector::protect_current_user(
        dek.as_ref(),
        Some(SAM_VAULT_DPAPI_ENTROPY),
    )?;
    #[cfg(target_os = "macos")]
    let sealed = match sam_platform_macos::MacOsKeychainManager::store_secret(dek.as_ref()) {
        Ok(()) => b"SAM-MACOS-KEYCHAIN-V1".to_vec(),
        Err(_) => dek.to_vec(),
    };
    #[cfg(target_os = "linux")]
    let sealed = match sam_platform_linux::LinuxSecretServiceManager::store_secret(dek.as_ref()) {
        Ok(()) => b"SAM-LINUX-KEYRING-V1".to_vec(),
        Err(_) => dek.to_vec(),
    };
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    let sealed = dek.to_vec();

    std::fs::create_dir_all(data_dir)?;
    std::fs::write(&key_path, sealed)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&key_path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(dek)
}

/// Secret-free account projection sent to the frontend UI (never contains cookie, password, or TOTP).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountViewDto {
    /// Persistent UUID.
    pub account_id: Uuid,
    /// Optional numeric Roblox User ID.
    pub user_id: Option<u64>,
    /// Roblox username.
    pub username: String,
    /// Optional Roblox display name.
    pub display_name: Option<String>,
    /// Short alias (max 50 chars).
    pub alias: String,
    /// Free-form note / description.
    pub description: String,
    /// Raw group label (including optional numeric sort prefix).
    pub group: String,
    /// Display group label with numeric sort prefix stripped.
    pub display_group: String,
    /// Explicit sort index.
    pub sort_order: i32,
    /// Authentication method that originally created this record.
    pub login_source: AccountLoginSource,
    /// True when a non-empty password is stored in the encrypted vault.
    pub has_password: bool,
    /// True when a `.ROBLOSECURITY` cookie is stored in the encrypted vault.
    pub has_cookie: bool,
    /// True when a 2FA TOTP secret or 6-digit code is stored.
    pub has_totp: bool,
    /// True when this account holds an encrypted ECDSA P-256 HBA keypair (VPN & PC↔Mobile sync proof).
    pub has_hba_key: bool,
    /// Two-letter ISO country code observed when the session cookie was created/verified.
    pub session_ip_country: Option<String>,
    /// Health classification.
    pub status: AccountHealthStatus,
    /// Redacted diagnostic detail.
    pub status_detail: String,
    /// Cached Robux balance.
    pub robux_balance: Option<u64>,
    /// Cached pending Robux.
    pub pending_robux: Option<u64>,
    /// Masked account email.
    pub email_masked: Option<String>,
    /// Persistent 12-digit browser tracker ID.
    pub browser_tracker_id: String,
    /// Cookie aging threshold stage.
    pub cookie_aging_stage: CookieAgingStage,
    /// Per-account saved PlaceId override.
    pub saved_place_id: Option<u64>,
    /// Per-account saved JobId or VIP link.
    pub saved_job_id: Option<String>,
    /// Optional per-account Android package override (`com.roblox.client`, `com.roblox.client.vnggames`, or `__CHOOSER__`).
    pub preferred_android_package: Option<String>,
    /// Opt-out flag for >20-day automatic cookie refresh.
    pub no_cookie_refresh: bool,
    /// User custom key-value fields.
    pub custom_fields: BTreeMap<String, String>,
}

impl From<&AccountRecord> for AccountViewDto {
    fn from(r: &AccountRecord) -> Self {
        let group_order = AccountGroupOrder::parse(&r.group);
        Self {
            account_id: r.account_id,
            user_id: r.user_id,
            username: r.username.clone(),
            display_name: r.display_name.clone(),
            alias: r.alias.clone(),
            description: r.description.clone(),
            group: r.group.clone(),
            display_group: group_order.display_name,
            sort_order: r.sort_order,
            login_source: r.login_source,
            has_password: r
                .password
                .as_ref()
                .is_some_and(|p| !p.expose_secret().trim().is_empty()),
            has_cookie: r
                .security_token
                .as_ref()
                .is_some_and(|c| !c.expose_secret().trim().is_empty()),
            has_totp: r
                .totp_secret
                .as_ref()
                .is_some_and(|t| !t.expose_secret().trim().is_empty()),
            has_hba_key: r.has_hba_key(),
            session_ip_country: r.session_ip_country.clone(),
            status: r.status,
            status_detail: r.status_detail.clone(),
            robux_balance: r.robux_balance,
            pending_robux: r.pending_robux,
            email_masked: r.email_masked.clone(),
            browser_tracker_id: r.browser_tracker_id.clone(),
            cookie_aging_stage: r.cookie_aging_stage(chrono::Utc::now(), 20, 60),
            saved_place_id: r.saved_place_id,
            saved_job_id: r.saved_job_id.clone(),
            preferred_android_package: r.preferred_android_package.clone(),
            no_cookie_refresh: r.no_cookie_refresh,
            custom_fields: r.custom_fields.clone(),
        }
    }
}

/// Vault lock status snapshot.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultStatusDto {
    /// True if `vault.samv` exists on disk.
    pub vault_exists: bool,
    /// True if the vault is currently unlocked in memory.
    pub unlocked: bool,
    /// Number of stored accounts (0 while locked).
    pub account_count: usize,
}

/// Editable metadata and optional credential update fields for an account.
#[derive(Debug, Clone, Deserialize)]
pub struct UpdateAccountMetaInput {
    /// Target account ID.
    pub account_id: Uuid,
    /// Optional updated alias.
    pub alias: Option<String>,
    /// Optional updated note/description.
    pub description: Option<String>,
    /// Optional updated group name.
    pub group: Option<String>,
    /// Optional updated `no_cookie_refresh` flag.
    pub no_cookie_refresh: Option<bool>,
    /// Optional updated `saved_place_id`.
    pub saved_place_id: Option<u64>,
    /// Optional updated `saved_job_id`.
    pub saved_job_id: Option<String>,
    /// Optional new account password (non-empty updates stored password and upgrades login_source to UserPass).
    #[serde(default)]
    pub password: Option<String>,
    /// Optional updated Base32 TOTP secret (empty clears, non-empty stores zeroized secret).
    #[serde(default)]
    pub totp_secret: Option<String>,
    /// Optional updated per-account Android package override (empty clears override).
    #[serde(default)]
    pub preferred_android_package: Option<String>,
}
