//! Typed Tauri commands for Proxy Pool inventory, multi-line parser, parallel health probing, and assignment.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-15): Purge deleted proxy from ProxyAssignmentResolver in proxy_delete and read Geo-IP probe URLs/timeout from ConfigRegistry.
//! - 1.0.1 (2026-12-13): Align ProxyListParser::parse_lines, ProxyAssignmentResolver, and ProxyHealthProber signatures.
//! - 1.0.0 (2026-12-13): Initial proxy_commands exposing secret-free ProxyViewDto, multi-check, pools, and collision-safe assignment.

use crate::state::{SamAppState, SamCommandResponse};
use sam_core::diagnostics::AuditLevel;
use sam_core::error::SamError;
use sam_core::proxy::{
    PoolSelectionAlgorithm, ProxyAssignment, ProxyAssignmentMode, ProxyHealthProber,
    ProxyHealthState, ProxyListParser, ProxyPoolConfig, ProxyProfile, ProxyRotationPolicy,
    ProxyScheme,
};
use serde::{Deserialize, Serialize};
use tauri::State;
use uuid::Uuid;

/// Secret-free proxy row projection sent to the frontend UI.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProxyViewDto {
    /// Proxy unique ID.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Protocol scheme (`http`, `https`, `socks4`, `socks5`, `socks5h`).
    pub scheme: String,
    /// Hostname or IPv6 literal.
    pub host: String,
    /// TCP port.
    pub port: u16,
    /// Secret-free `scheme://host:port` endpoint.
    pub display_endpoint: String,
    /// True if authentication credentials or token are configured.
    pub has_auth: bool,
    /// Latest health state.
    pub health_state: ProxyHealthState,
    /// Latest measured exit IP.
    pub exit_ip: Option<String>,
    /// Latest ISO country code (`SG`, `US`, `VN`, etc.).
    pub country_code: Option<String>,
    /// Latest measured single-endpoint RTT in ms.
    pub latency_ms: Option<u64>,
    /// Operator notes.
    pub notes: String,
}

impl From<&ProxyProfile> for ProxyViewDto {
    fn from(p: &ProxyProfile) -> Self {
        Self {
            id: p.id.clone(),
            name: p.name.clone(),
            scheme: p.scheme.as_str().to_owned(),
            host: p.host.clone(),
            port: p.port,
            display_endpoint: p.display_endpoint(),
            has_auth: !matches!(p.auth, sam_core::proxy::ProxyAuthConfig::None),
            health_state: p.health_state,
            exit_ip: p.exit_ip.clone(),
            country_code: p.country_code.clone(),
            latency_ms: p.latency_ms,
            notes: p.notes.clone(),
        }
    }
}

/// Summary of importing proxy lines.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProxyImportSummaryDto {
    /// Number of newly imported unique proxies.
    pub imported: usize,
    /// Number of duplicates skipped.
    pub duplicates: usize,
    /// Number of malformed lines.
    pub invalid_lines: usize,
}

/// Lists all proxies as secret-free `ProxyViewDto` rows.
#[tauri::command]
pub async fn proxy_list_all(
    state: State<'_, SamAppState>,
) -> Result<SamCommandResponse<Vec<ProxyViewDto>>, ()> {
    let proxies = state.proxies.read().await;
    Ok(SamCommandResponse::success(
        proxies.iter().map(ProxyViewDto::from).collect(),
    ))
}

/// Parses and imports multi-line proxy lists while preserving sticky sub-sessions and IPv6 literals.
#[tauri::command]
pub async fn proxy_import_lines(
    state: State<'_, SamAppState>,
    raw_lines: String,
) -> Result<SamCommandResponse<ProxyImportSummaryDto>, ()> {
    let parsed = ProxyListParser::parse_lines(&raw_lines, ProxyScheme::Http);
    let mut proxies = state.proxies.write().await;
    let existing_keys: std::collections::HashSet<_> =
        proxies.iter().map(ProxyProfile::dedup_key).collect();

    let mut imported = 0usize;
    let mut duplicates = parsed.duplicates_skipped;
    for profile in parsed.profiles {
        if existing_keys.contains(&profile.dedup_key()) {
            duplicates += 1;
            continue;
        }
        let _ = state.proxy_resolver.upsert_profile(profile.clone());
        proxies.push(profile);
        imported += 1;
    }

    state
        .record_audit(
            AuditLevel::Info,
            "proxy",
            &format!("Imported {imported} proxy profile(s) ({duplicates} duplicates skipped)"),
        )
        .await;

    Ok(SamCommandResponse::success(ProxyImportSummaryDto {
        imported,
        duplicates,
        invalid_lines: parsed.rejected_lines.len(),
    }))
}

/// Removes a proxy by ID from both UI inventory and `ProxyAssignmentResolver`.
#[tauri::command]
pub async fn proxy_delete(
    state: State<'_, SamAppState>,
    proxy_id: String,
) -> Result<SamCommandResponse<bool>, ()> {
    let mut proxies = state.proxies.write().await;
    let before = proxies.len();
    proxies.retain(|p| p.id != proxy_id);
    let _ = state.proxy_resolver.remove_profile(&proxy_id);
    Ok(SamCommandResponse::success(proxies.len() < before))
}

/// Probes all (or selected) proxies in parallel and updates live RTT, exit IP, and country code.
#[tauri::command]
pub async fn proxy_multi_check(
    state: State<'_, SamAppState>,
    proxy_ids: Option<Vec<String>>,
    concurrency: Option<usize>,
) -> Result<SamCommandResponse<Vec<ProxyViewDto>>, ()> {
    let targets: Vec<ProxyProfile> = {
        let all = state.proxies.read().await;
        match proxy_ids {
            Some(ids) if !ids.is_empty() => {
                all.iter().filter(|p| ids.contains(&p.id)).cloned().collect()
            }
            _ => all.clone(),
        }
    };

    let (primary_geo, fallback_geo, timeout_ms) = {
        let cfg = state.config.read().await;
        (
            cfg.get_str("region.geo_ip_primary_url").unwrap_or("https://ipwho.is/").to_owned(),
            cfg.get_str("region.geo_ip_fallback_url").unwrap_or("https://api.country.is/").to_owned(),
            cfg.get_i64("region.geo_ip_timeout_ms").unwrap_or(5_000).clamp(1_000, 15_000) as u64,
        )
    };
    let prober = ProxyHealthProber::new(
        vec![primary_geo, fallback_geo],
        timeout_ms,
        concurrency.unwrap_or(16).clamp(1, 64),
    );

    let results = prober.probe_batch(&targets).await;
    let mut proxies = state.proxies.write().await;
    for result in results {
        if let Some(slot) = proxies.iter_mut().find(|p| p.id == result.proxy_id) {
            ProxyHealthProber::apply_report(slot, &result);
            let _ = state.proxy_resolver.upsert_profile(slot.clone());
        }
    }

    Ok(SamCommandResponse::success(
        proxies.iter().map(ProxyViewDto::from).collect(),
    ))
}

/// Creates or updates a named proxy pool using any of the 6 load-balancing algorithms.
#[tauri::command]
pub async fn proxy_upsert_pool(
    state: State<'_, SamAppState>,
    id: String,
    name: String,
    algorithm: PoolSelectionAlgorithm,
    proxy_ids: Vec<String>,
    strict_online_only: bool,
) -> Result<SamCommandResponse<ProxyPoolConfig>, ()> {
    let pool = ProxyPoolConfig {
        id: if id.trim().is_empty() {
            Uuid::new_v4().to_string()
        } else {
            id
        },
        name,
        algorithm,
        proxy_ids,
        rotation: ProxyRotationPolicy::default(),
        strict_online_only,
    };
    if let Err(err) = state.proxy_resolver.upsert_pool(pool.clone()) {
        return Ok(SamCommandResponse::failure(err));
    }
    let mut pools = state.proxy_pools.write().await;
    if let Some(existing) = pools.iter_mut().find(|p| p.id == pool.id) {
        *existing = pool.clone();
    } else {
        pools.push(pool.clone());
    }
    Ok(SamCommandResponse::success(pool))
}

/// Lists all configured proxy pools.
#[tauri::command]
pub async fn proxy_list_pools(
    state: State<'_, SamAppState>,
) -> Result<SamCommandResponse<Vec<ProxyPoolConfig>>, ()> {
    Ok(SamCommandResponse::success(
        state.proxy_pools.read().await.clone(),
    ))
}

/// Assigns proxies to accounts with mandatory dedicated IP collision verification.
#[tauri::command]
pub async fn proxy_assign_accounts(
    state: State<'_, SamAppState>,
    account_ids: Vec<Uuid>,
    mode: ProxyAssignmentMode,
    proxy_id: Option<String>,
    pool_id: Option<String>,
    allow_ip_collision: bool,
) -> Result<SamCommandResponse<usize>, ()> {
    let proposed: Vec<ProxyAssignment> = account_ids
        .iter()
        .map(|&account_id| ProxyAssignment {
            account_id,
            mode,
            proxy_id: proxy_id.clone(),
            pool_id: pool_id.clone(),
        })
        .collect();

    let count = proposed.len();
    if count == 0 {
        return Ok(SamCommandResponse::failure(SamError::invalid_input(
            "Select at least one account to assign a proxy",
        )));
    }
    if let Err(err) = state
        .proxy_resolver
        .apply_assignments_batch(proposed, allow_ip_collision)
    {
        return Ok(SamCommandResponse::failure(err));
    }
    Ok(SamCommandResponse::success(count))
}
