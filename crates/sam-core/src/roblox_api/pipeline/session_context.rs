//! Per-account HBA key + companion cookie lookup and global passive cookie-rotation hook.
//!
//! Allows [`crate::roblox_api::pipeline::RobloxHttpPipeline`] to automatically sign outbound
//! `*.roblox.com` requests with `x-bound-auth-token` across all 25 tools and game launches, and
//! atomically persist any passive `Set-Cookie: .ROBLOSECURITY=...` rotation returned by Roblox.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-15): Initial AccountSessionContext and PipelineSessionHooks registry.

use crate::account::AccountRecord;
use crate::security::SecretString;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use uuid::Uuid;

/// Cached per-account HBA key and non-secret companion cookies injected automatically by the pipeline.
#[derive(Debug, Clone, Default)]
pub struct AccountSessionContext {
    /// Optional Base64 PKCS#8 ECDSA P-256 private key for `x-bound-auth-token` signing.
    pub hba_private_key: Option<SecretString>,
    /// Non-secret companion Roblox cookies (`RBXEventTrackerV2`, `RBXSessionTracker`, `.RBXIDCHECK`).
    pub companion_cookies: Vec<String>,
}

/// Callback invoked whenever Roblox returns a passive `Set-Cookie: .ROBLOSECURITY=...` rotation.
pub type CookieRotationCallback = Arc<dyn Fn(Uuid, SecretString, Vec<String>) + Send + Sync>;

/// Thread-safe per-account HBA context table and passive cookie rotation hook.
#[derive(Default)]
pub struct PipelineSessionHooks {
    contexts: RwLock<HashMap<Uuid, AccountSessionContext>>,
    on_cookie_rotated: RwLock<Option<CookieRotationCallback>>,
}

impl PipelineSessionHooks {
    /// Registers or refreshes the HBA key and companion cookies for `account`.
    pub fn register_account(&self, account: &AccountRecord) {
        let ctx = AccountSessionContext {
            hba_private_key: account.hba_private_key_pkcs8.clone(),
            companion_cookies: account.companion_cookies.clone(),
        };
        if let Ok(mut guard) = self.contexts.write() {
            if ctx.hba_private_key.is_none() && ctx.companion_cookies.is_empty() {
                guard.remove(&account.account_id);
            } else {
                guard.insert(account.account_id, ctx);
            }
        }
    }

    /// Replaces the cached context map from a full vault account snapshot.
    pub fn sync_from_accounts(&self, accounts: &[AccountRecord]) {
        let mut next = HashMap::with_capacity(accounts.len());
        for acc in accounts {
            if acc.hba_private_key_pkcs8.is_some() || !acc.companion_cookies.is_empty() {
                next.insert(
                    acc.account_id,
                    AccountSessionContext {
                        hba_private_key: acc.hba_private_key_pkcs8.clone(),
                        companion_cookies: acc.companion_cookies.clone(),
                    },
                );
            }
        }
        if let Ok(mut guard) = self.contexts.write() {
            *guard = next;
        }
    }

    /// Removes cached session context for a deleted account.
    pub fn remove_account(&self, account_id: Uuid) {
        if let Ok(mut guard) = self.contexts.write() {
            guard.remove(&account_id);
        }
    }

    /// Looks up cached HBA + companion cookie context for `account_id`.
    pub fn lookup(&self, account_id: Option<Uuid>) -> Option<AccountSessionContext> {
        let id = account_id?;
        self.contexts.read().ok().and_then(|g| g.get(&id).cloned())
    }

    /// Installs a global callback invoked whenever any Roblox response rotates `.ROBLOSECURITY`.
    pub fn set_cookie_rotation_callback(&self, cb: CookieRotationCallback) {
        if let Ok(mut guard) = self.on_cookie_rotated.write() {
            *guard = Some(cb);
        }
    }

    /// Invokes the installed passive cookie-rotation callback when `account_id` is known.
    pub fn notify_cookie_rotated(
        &self,
        account_id: Option<Uuid>,
        new_cookie: &SecretString,
        companion_cookies: &[String],
    ) {
        let Some(id) = account_id else { return };
        let cb = self.on_cookie_rotated.read().ok().and_then(|g| g.clone());
        if let Some(callback) = cb {
            callback(id, new_cookie.clone(), companion_cookies.to_vec());
        }
    }
}
