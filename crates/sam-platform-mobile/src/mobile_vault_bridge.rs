//! Mobile OS vault bridge contract, isolated WebView profile registry, and Roblox deep-link helper.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Initial MobileVaultBridge, IsolatedWebviewProfile registry, and roblox:// deep-link builder.

use sam_core::error::{SamError, SamResult};
use sam_core::launcher::LaunchTarget;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Mutex;
use uuid::Uuid;

/// Target mobile operating system family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MobileOsKind {
    /// Android (Android Keystore + WebView profile isolation).
    Android,
    /// iOS / iPadOS (Keychain Services + non-persistent/custom `WKWebsiteDataStore`).
    Ios,
}

/// Isolated mobile WebView session profile mapped 1-to-1 with a `SAM` account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobileWebviewProfile {
    /// Owning `SAM` account identifier.
    pub account_id: Uuid,
    /// Stable profile partition identifier passed to Android WebView / iOS `WKWebsiteDataStore`.
    pub partition_key: String,
    /// Optional proxy relay endpoint (`127.0.0.1:<port>`).
    pub local_proxy_endpoint: Option<String>,
}

/// Bridge trait implemented by native Android Keystore / iOS Keychain JNI/Swift plugins.
pub trait MobileKeystoreBridge: Send + Sync {
    /// Returns the mobile OS family.
    fn os_kind(&self) -> MobileOsKind;

    /// Seals `plaintext` using hardware-backed mobile keystore credentials.
    fn seal_key(&self, alias: &str, plaintext: &[u8]) -> SamResult<Vec<u8>>;

    /// Unseals `ciphertext` previously sealed under `alias`.
    fn unseal_key(&self, alias: &str, ciphertext: &[u8]) -> SamResult<Vec<u8>>;
}

/// Manages per-account isolated WebView partitions and mobile deep-links.
pub struct MobileSessionManager {
    os_kind: MobileOsKind,
    profiles: Mutex<BTreeMap<Uuid, MobileWebviewProfile>>,
}

impl MobileSessionManager {
    /// Creates a new mobile session manager for `os_kind`.
    pub fn new(os_kind: MobileOsKind) -> Self {
        Self {
            os_kind,
            profiles: Mutex::new(BTreeMap::new()),
        }
    }

    /// Returns the configured mobile OS family.
    pub const fn os_kind(&self) -> MobileOsKind {
        self.os_kind
    }

    /// Registers or returns an isolated WebView partition for `account_id`.
    pub fn ensure_webview_profile(
        &self,
        account_id: Uuid,
        local_proxy_endpoint: Option<String>,
    ) -> SamResult<MobileWebviewProfile> {
        let mut map = self
            .profiles
            .lock()
            .map_err(|_| SamError::internal("Mobile WebView profile map poisoned"))?;
        let profile = map
            .entry(account_id)
            .or_insert_with(|| MobileWebviewProfile {
                account_id,
                partition_key: format!("sam_acc_{}", account_id.simple()),
                local_proxy_endpoint: local_proxy_endpoint.clone(),
            });
        if local_proxy_endpoint.is_some() {
            profile.local_proxy_endpoint = local_proxy_endpoint;
        }
        Ok(profile.clone())
    }

    /// Builds a native mobile `roblox://` deep-link URL for `target`.
    pub fn build_mobile_deep_link(target: &LaunchTarget) -> SamResult<String> {
        match target {
            LaunchTarget::Place { place_id, .. } => {
                if *place_id == 0 {
                    return Err(SamError::invalid_input("place_id must be greater than zero"));
                }
                Ok(format!("roblox://experiences/start?placeId={place_id}"))
            }
            LaunchTarget::Job {
                place_id, job_id, ..
            } => {
                if *place_id == 0 || job_id.trim().is_empty() {
                    return Err(SamError::invalid_input(
                        "Job deep-link requires place_id and non-empty job_id",
                    ));
                }
                Ok(format!(
                    "roblox://experiences/start?placeId={place_id}&gameInstanceId={}",
                    job_id.trim()
                ))
            }
            LaunchTarget::PrivateServer {
                place_id,
                access_code,
                link_code,
            } => {
                if *place_id == 0 {
                    return Err(SamError::invalid_input("place_id must be greater than zero"));
                }
                if let Some(code) = link_code.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
                    return Ok(format!(
                        "roblox://experiences/start?placeId={place_id}&linkCode={code}"
                    ));
                }
                if let Some(acc) = access_code.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
                    return Ok(format!(
                        "roblox://experiences/start?placeId={place_id}&accessCode={acc}"
                    ));
                }
                Err(SamError::invalid_input(
                    "Private server deep-link requires link_code or access_code",
                ))
            }
            LaunchTarget::FollowUser { target_user_id } => {
                if *target_user_id == 0 {
                    return Err(SamError::invalid_input(
                        "target_user_id must be greater than zero",
                    ));
                }
                Ok(format!("roblox://navigation/profile?userId={target_user_id}"))
            }
            LaunchTarget::AppHome => Ok("roblox://navigation/home".to_owned()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_mobile_deep_links_and_isolated_webview_profiles()
    -> Result<(), Box<dyn std::error::Error>> {
        let mgr = MobileSessionManager::new(MobileOsKind::Android);
        let id = Uuid::new_v4();
        let prof = mgr.ensure_webview_profile(id, Some("127.0.0.1:41234".to_owned()))?;
        assert!(prof.partition_key.starts_with("sam_acc_"));
        assert_eq!(prof.local_proxy_endpoint.as_deref(), Some("127.0.0.1:41234"));

        let link = MobileSessionManager::build_mobile_deep_link(&LaunchTarget::Job {
            place_id: 2753915549,
            job_id: "srv-42".to_owned(),
            is_teleport: false,
        })?;
        assert_eq!(
            link,
            "roblox://experiences/start?placeId=2753915549&gameInstanceId=srv-42"
        );
        Ok(())
    }
}
