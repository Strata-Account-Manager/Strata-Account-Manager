//! Parser for external `proxies.json` schema v1 profiles, pools, and assignments.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Extract external proxies.json parser into dedicated single-responsibility module.

use crate::error::{SamError, SamResult};
use crate::importers::{ImportedProxyAssignment, ImportedProxyEntry, ImportedProxyPool};
use crate::security::SecretString;
use serde::Deserialize;
use uuid::Uuid;

/// Parsed proxy store tuple `(proxies, pools, assignments, default_proxy_id)`.
pub(crate) type ParsedExternalProxies = (
    Vec<ImportedProxyEntry>,
    Vec<ImportedProxyPool>,
    Vec<ImportedProxyAssignment>,
    Option<String>,
);

#[derive(Debug, Deserialize)]
struct ExternalProxiesRoot {
    #[serde(default)]
    default_proxy_id: Option<String>,
    #[serde(default)]
    proxies: Vec<ExternalProxyJson>,
    #[serde(default)]
    pools: Vec<ExternalPoolJson>,
    #[serde(default)]
    assignments: Vec<ExternalAssignmentJson>,
}

#[derive(Debug, Deserialize)]
struct ExternalProxyJson {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    proxy_type: Option<String>,
    #[serde(default)]
    host: Option<String>,
    #[serde(default)]
    port: Option<u16>,
    #[serde(default)]
    auth_type: Option<String>,
    #[serde(default)]
    username: Option<String>,
    #[serde(default)]
    password: Option<String>,
    #[serde(default)]
    token: Option<String>,
    #[serde(default)]
    rotation_mode: Option<String>,
    #[serde(default)]
    session_id: Option<String>,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default = "default_true")]
    verify_ssl: bool,
    #[serde(default = "default_conn_timeout")]
    timeout_conn: f64,
    #[serde(default = "default_read_timeout")]
    timeout_read: f64,
}

#[derive(Debug, Deserialize)]
struct ExternalPoolJson {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    algorithm: Option<String>,
    #[serde(default)]
    proxy_ids: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct ExternalAssignmentJson {
    #[serde(default)]
    account_id: Option<String>,
    #[serde(default)]
    mode: Option<String>,
    #[serde(default)]
    proxy_id: Option<String>,
    #[serde(default)]
    pool_id: Option<String>,
}

const fn default_true() -> bool {
    true
}

const fn default_conn_timeout() -> f64 {
    10.0
}

const fn default_read_timeout() -> f64 {
    15.0
}

/// Parses an external `proxies.json` document into profiles, pools, assignments, and default proxy ID.
pub(crate) fn parse_external_proxies(
    raw: &str,
    warnings: &mut Vec<String>,
) -> SamResult<ParsedExternalProxies> {
    let root: ExternalProxiesRoot = serde_json::from_str(raw.trim_start_matches('\u{feff}'))
        .map_err(|err| SamError::legacy_import(format!("Failed to parse proxies.json: {err}")))?;

    let mut proxies = Vec::with_capacity(root.proxies.len());
    for entry in root.proxies {
        let host = entry.host.unwrap_or_default().trim().to_owned();
        let port = entry.port.unwrap_or(0);
        if host.is_empty() || port == 0 {
            warnings.push("Skipped imported proxy entry with missing host or port".to_owned());
            continue;
        }
        proxies.push(ImportedProxyEntry {
            id: entry.id.unwrap_or_else(|| Uuid::new_v4().to_string()),
            name: entry.name.unwrap_or_else(|| format!("{host}:{port}")),
            proxy_type: entry
                .proxy_type
                .unwrap_or_else(|| "http".to_owned())
                .to_ascii_lowercase(),
            host,
            port,
            auth_type: entry
                .auth_type
                .unwrap_or_else(|| "none".to_owned())
                .to_ascii_lowercase(),
            username: entry.username.filter(|s| !s.is_empty()),
            password: entry.password.filter(|s| !s.is_empty()).map(SecretString::new),
            token: entry.token.filter(|s| !s.is_empty()).map(SecretString::new),
            rotation_mode: entry.rotation_mode.unwrap_or_else(|| "static".to_owned()),
            session_id: entry.session_id.filter(|s| !s.is_empty()),
            notes: entry.notes.unwrap_or_default(),
            verify_ssl: entry.verify_ssl,
            timeout_conn_ms: (entry.timeout_conn.max(1.0) * 1000.0) as u64,
            timeout_read_ms: (entry.timeout_read.max(1.0) * 1000.0) as u64,
        });
    }

    let pools = root
        .pools
        .into_iter()
        .map(|p| ImportedProxyPool {
            id: p.id.unwrap_or_else(|| Uuid::new_v4().to_string()),
            name: p.name.unwrap_or_else(|| "Imported Pool".to_owned()),
            algorithm: p.algorithm.unwrap_or_else(|| "round_robin".to_owned()),
            proxy_ids: p.proxy_ids,
        })
        .collect();

    let assignments = root
        .assignments
        .into_iter()
        .filter_map(|a| {
            let account_id = a.account_id?.trim().to_owned();
            (!account_id.is_empty()).then_some(ImportedProxyAssignment {
                account_id,
                mode: a.mode.unwrap_or_else(|| "none".to_owned()),
                proxy_id: a.proxy_id,
                pool_id: a.pool_id,
            })
        })
        .collect();

    Ok((proxies, pools, assignments, root.default_proxy_id))
}
