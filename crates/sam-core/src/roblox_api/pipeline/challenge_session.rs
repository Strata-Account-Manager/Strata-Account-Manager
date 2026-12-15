//! Persistent live Roblox HTTP session and non-secret cookie jar for interactive 2FA challenges.
//!
//! Keeps TCP/TLS connections and Roblox session/WAF cookies (`RBXSessionTracker`, `__cf_bm`, etc.)
//! alive across the full `403 challenge -> send code -> verify -> /challenge/v1/continue -> replay`
//! lifecycle until verification completes or the user closes the verification modal.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-15): Record challenged (method, url) on LiveChallengeSession and match staged replay headers by target endpoint so preliminary GET checks never consume one-shot 2FA headers.
//! - 1.0.1 (2026-12-15): Add PipelineSessionStore managing per-account cookie jars, staged replay headers, and pinned live challenge sessions.
//! - 1.0.0 (2026-12-15): Initial LiveChallengeSession, SessionCookieJar, and Roblox API error extractor.

use crate::roblox_api::pipeline::{ChallengeReplayHeaders, InteractiveChallengeSignal};
pub use crate::roblox_api::pipeline::pipeline_dispatch::extract_roblox_error_detail;
use chrono::{DateTime, Utc};
use reqwest::header::{HeaderMap, SET_COOKIE};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use uuid::Uuid;

/// Thread-safe per-account / per-challenge jar storing strictly non-secret Roblox session cookies.
///
/// `.ROBLOSECURITY` is never stored here; it remains zeroized inside [`crate::security::SecretString`].
#[derive(Debug, Default)]
pub struct SessionCookieJar {
    cookies: RwLock<HashMap<String, String>>,
}

impl SessionCookieJar {
    /// Creates an empty session cookie jar.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a new jar seeded with an existing list of `name=value` pairs.
    pub fn from_pairs(pairs: &[String]) -> Self {
        let jar = Self::new();
        jar.absorb_pairs(pairs);
        jar
    }

    /// Clones all currently stored cookies into an independent jar snapshot.
    pub fn clone_snapshot(&self) -> Self {
        let copied = self
            .cookies
            .read()
            .map(|guard| guard.clone())
            .unwrap_or_default();
        Self {
            cookies: RwLock::new(copied),
        }
    }

    /// Merges non-secret `Set-Cookie` headers from a Roblox HTTP response into this jar.
    pub fn absorb_headers(&self, headers: &HeaderMap) {
        let Ok(mut guard) = self.cookies.write() else {
            return;
        };
        for value in headers.get_all(SET_COOKIE) {
            let Ok(raw) = value.to_str() else { continue };
            let first_pair = raw.split(';').next().unwrap_or(raw).trim();
            let Some((name, val)) = first_pair.split_once('=') else {
                continue;
            };
            let name = name.trim();
            let val = val.trim();
            if name.is_empty() || name.eq_ignore_ascii_case(".ROBLOSECURITY") {
                continue;
            }
            if val.is_empty() || raw.to_ascii_lowercase().contains("max-age=0") {
                guard.remove(name);
            } else {
                guard.insert(name.to_owned(), val.to_owned());
            }
        }
    }

    /// Merges raw `name=value` cookie pairs into this jar (ignoring `.ROBLOSECURITY`).
    pub fn absorb_pairs(&self, pairs: &[String]) {
        let Ok(mut guard) = self.cookies.write() else {
            return;
        };
        for pair in pairs {
            let Some((name, val)) = pair.split_once('=') else {
                continue;
            };
            let name = name.trim();
            let val = val.trim();
            if name.is_empty() || val.is_empty() || name.eq_ignore_ascii_case(".ROBLOSECURITY") {
                continue;
            }
            guard.insert(name.to_owned(), val.to_owned());
        }
    }

    /// Exports all stored non-secret cookies as deterministic `name=value` pairs.
    pub fn to_pairs(&self) -> Vec<String> {
        let Ok(guard) = self.cookies.read() else {
            return Vec::new();
        };
        let mut items: Vec<(&String, &String)> = guard.iter().collect();
        items.sort_by(|a, b| a.0.cmp(b.0));
        items.into_iter().map(|(k, v)| format!("{k}={v}")).collect()
    }

    /// Returns the number of tracked non-secret session cookies.
    pub fn len(&self) -> usize {
        self.cookies.read().map(|g| g.len()).unwrap_or(0)
    }

    /// Returns `true` when no non-secret session cookies are stored.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Live keep-alive HTTP client and cookie state pinned to an open interactive 2FA modal.
#[derive(Debug, Clone)]
pub struct LiveChallengeSession {
    /// Dedicated keep-alive `reqwest::Client` pinned to the account's resolved proxy transport.
    pub client: reqwest::Client,
    /// Accumulated non-secret Roblox session/WAF cookies from the initial 403 and subsequent steps.
    pub cookie_jar: Arc<SessionCookieJar>,
    /// Human-readable transport label (`"Direct"` or `"Proxy (<id>)"`).
    pub transport_label: String,
    /// Optional proxy ID associated with this live session.
    pub resolved_proxy_id: Option<String>,
    /// Optional HTTP method of the request that originally triggered the 403 challenge.
    pub target_method: Option<String>,
    /// Optional URL of the request that originally triggered the 403 challenge.
    pub target_url: Option<String>,
    /// UTC timestamp when the live challenge connection was established.
    pub established_at_utc: DateTime<Utc>,
}

impl LiveChallengeSession {
    /// Creates a new live challenge session wrapping `client` and a snapshot of `cookie_jar`.
    pub fn new(
        client: reqwest::Client,
        cookie_jar: Arc<SessionCookieJar>,
        resolved_proxy_id: Option<String>,
    ) -> Self {
        Self::with_target(client, cookie_jar, resolved_proxy_id, None, None)
    }

    /// Creates a new live challenge session pinned to the exact challenged `(method, url)` target.
    pub fn with_target(
        client: reqwest::Client,
        cookie_jar: Arc<SessionCookieJar>,
        resolved_proxy_id: Option<String>,
        target_method: Option<String>,
        target_url: Option<String>,
    ) -> Self {
        let transport_label = match &resolved_proxy_id {
            Some(pid) => format!("Proxy ({pid})"),
            None => "Direct".to_owned(),
        };
        Self {
            client,
            cookie_jar,
            transport_label,
            resolved_proxy_id,
            target_method,
            target_url,
            established_at_utc: Utc::now(),
        }
    }

    /// Returns true if this session's target matches `(method, url)` (or if untargeted).
    pub fn matches_target(&self, method: &str, url: &str) -> bool {
        match (&self.target_method, &self.target_url) {
            (Some(m), Some(u)) => m.eq_ignore_ascii_case(method) && u == url,
            _ => true,
        }
    }
}

#[derive(Debug, Clone)]
struct StagedReplayEntry {
    target_method: Option<String>,
    target_url: Option<String>,
    headers: ChallengeReplayHeaders,
}

/// Thread-safe registry of per-account cookie jars, staged replay headers, and live 2FA sessions.
#[derive(Debug, Default)]
pub(crate) struct PipelineSessionStore {
    last_signals: RwLock<HashMap<Uuid, InteractiveChallengeSignal>>,
    last_sessions: RwLock<HashMap<Uuid, Arc<LiveChallengeSession>>>,
    staged_replays: RwLock<HashMap<Uuid, StagedReplayEntry>>,
    staged_sessions: RwLock<HashMap<Uuid, Arc<LiveChallengeSession>>>,
    cookie_jars: RwLock<HashMap<Uuid, Arc<SessionCookieJar>>>,
}

impl PipelineSessionStore {
    pub(crate) fn stage_replay(
        &self,
        account_id: Uuid,
        headers: ChallengeReplayHeaders,
        target_method: Option<String>,
        target_url: Option<String>,
    ) {
        if let Ok(mut map) = self.staged_replays.write() {
            map.insert(
                account_id,
                StagedReplayEntry {
                    target_method,
                    target_url,
                    headers,
                },
            );
        }
    }

    pub(crate) fn stage_session(&self, account_id: Uuid, session: Arc<LiveChallengeSession>) {
        if let Ok(mut map) = self.staged_sessions.write() { map.insert(account_id, session); }
    }

    pub(crate) fn take_last_signal(&self, account_id: Option<Uuid>) -> Option<InteractiveChallengeSignal> {
        let key = account_id.unwrap_or_else(Uuid::nil);
        self.last_signals.write().ok().and_then(|mut map| map.remove(&key))
    }

    pub(crate) fn take_last_session(&self, account_id: Option<Uuid>) -> Option<Arc<LiveChallengeSession>> {
        let key = account_id.unwrap_or_else(Uuid::nil);
        self.last_sessions.write().ok().and_then(|mut map| map.remove(&key))
    }

    pub(crate) fn take_staged_replay_for(
        &self,
        account_id: Option<Uuid>,
        method: &str,
        url: &str,
    ) -> Option<ChallengeReplayHeaders> {
        let key = account_id?;
        let mut map = self.staged_replays.write().ok()?;
        let matches = map.get(&key).is_some_and(|e| match (&e.target_method, &e.target_url) {
            (Some(m), Some(u)) => m.eq_ignore_ascii_case(method) && u == url,
            _ => true,
        });
        if matches { map.remove(&key).map(|e| e.headers) } else { None }
    }

    pub(crate) fn take_staged_session_for(
        &self,
        account_id: Option<Uuid>,
        method: &str,
        url: &str,
    ) -> Option<Arc<LiveChallengeSession>> {
        let key = account_id?;
        let mut map = self.staged_sessions.write().ok()?;
        let matched = map.get(&key)?.matches_target(method, url);
        if matched {
            map.remove(&key)
        } else {
            map.get(&key).cloned()
        }
    }

    pub(crate) fn cookie_jar_for(&self, account_id: Option<Uuid>) -> Arc<SessionCookieJar> {
        let key = account_id.unwrap_or_else(Uuid::nil);
        if let Ok(map) = self.cookie_jars.read()
            && let Some(jar) = map.get(&key)
        {
            return Arc::clone(jar);
        }
        let fresh = Arc::new(SessionCookieJar::new());
        if let Ok(mut map) = self.cookie_jars.write() { map.insert(key, Arc::clone(&fresh)); }
        fresh
    }

    pub(crate) fn record_challenge(
        &self,
        account_id: Option<Uuid>,
        signal: InteractiveChallengeSignal,
        session: Arc<LiveChallengeSession>,
    ) {
        let key = account_id.unwrap_or_else(Uuid::nil);
        if let Ok(mut map) = self.last_signals.write() { map.insert(key, signal); }
        if let Ok(mut map) = self.last_sessions.write() { map.insert(key, session); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::HeaderValue;

    #[test]
    fn cookie_jar_tracks_session_cookies_and_never_stores_roblosecurity() {
        let jar = SessionCookieJar::new();
        let mut headers = HeaderMap::new();
        headers.append(
            SET_COOKIE,
            HeaderValue::from_static(".ROBLOSECURITY=TOPSECRET; Path=/; HttpOnly"),
        );
        headers.append(
            SET_COOKIE,
            HeaderValue::from_static("RBXSessionTracker=abc123; Path=/"),
        );
        headers.append(
            SET_COOKIE,
            HeaderValue::from_static("__cf_bm=waf-token-9; Path=/; Secure"),
        );
        jar.absorb_headers(&headers);

        let pairs = jar.to_pairs();
        assert_eq!(pairs.len(), 2);
        assert!(pairs.iter().any(|p| p == "RBXSessionTracker=abc123"));
        assert!(pairs.iter().any(|p| p == "__cf_bm=waf-token-9"));
        assert!(!pairs.iter().any(|p| p.contains(".ROBLOSECURITY")));
    }

    #[test]
    fn extracts_roblox_error_codes_and_messages_cleanly() {
        let body = r#"{"errors":[{"code":10,"message":"The provided code is invalid.","userFacingMessage":"Invalid code. Please try again."}]}"#;
        assert_eq!(
            extract_roblox_error_detail(body).as_deref(),
            Some("code 10: Invalid code. Please try again.")
        );

        let body_msg = r#"{"errors":[{"code":1,"message":"The challenge is invalid."}]}"#;
        assert_eq!(
            extract_roblox_error_detail(body_msg).as_deref(),
            Some("code 1: The challenge is invalid.")
        );
    }
}
