//! Per-account `x-csrf-token` cache supporting automatic HTTP 403 rotation.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Initial thread-safe CsrfTokenCache scoped per account UUID.

use std::collections::HashMap;
use std::sync::RwLock;
use uuid::Uuid;

/// Thread-safe cache storing the latest `x-csrf-token` observed for each account session.
pub struct CsrfTokenCache {
    tokens: RwLock<HashMap<Option<Uuid>, String>>,
}

impl CsrfTokenCache {
    /// Creates an empty CSRF token cache.
    pub fn new() -> Self {
        Self {
            tokens: RwLock::new(HashMap::new()),
        }
    }

    /// Returns the cached `x-csrf-token` for `account_id`, if available.
    pub fn get(&self, account_id: Option<Uuid>) -> Option<String> {
        self.tokens
            .read()
            .ok()
            .and_then(|guard| guard.get(&account_id).cloned())
    }

    /// Updates the cached `x-csrf-token` for `account_id`.
    pub fn set(&self, account_id: Option<Uuid>, token: impl Into<String>) {
        let value = token.into();
        if value.trim().is_empty() {
            return;
        }
        if let Ok(mut guard) = self.tokens.write() {
            guard.insert(account_id, value);
        }
    }

    /// Removes the cached token for `account_id` (e.g., on logout or cookie rotation).
    pub fn invalidate(&self, account_id: Option<Uuid>) {
        if let Ok(mut guard) = self.tokens.write() {
            guard.remove(&account_id);
        }
    }
}

impl Default for CsrfTokenCache {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stores_rotates_and_invalidates_tokens_per_account() {
        let cache = CsrfTokenCache::new();
        let a = Some(Uuid::new_v4());
        let b = Some(Uuid::new_v4());

        cache.set(a, "csrf-alpha-1");
        cache.set(b, "csrf-beta-1");
        assert_eq!(cache.get(a).as_deref(), Some("csrf-alpha-1"));
        assert_eq!(cache.get(b).as_deref(), Some("csrf-beta-1"));

        cache.set(a, "csrf-alpha-2");
        assert_eq!(cache.get(a).as_deref(), Some("csrf-alpha-2"));

        cache.invalidate(a);
        assert!(cache.get(a).is_none());
        assert_eq!(cache.get(b).as_deref(), Some("csrf-beta-1"));
    }
}
