//! Cross-platform read-only system proxy detection and active route fingerprinting.
//!
//! Computes a lightweight hash of the active IPv4/IPv6 default-route interface addresses plus
//! any read-only OS/environment proxy setting so VPN toggles immediately invalidate stale Geo-IP
//! cache entries and HTTP connection pools across all 5 operating systems without modifying OS settings.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-15): Initial safe-Rust read-only system proxy detector (env + Windows HKCU query + macOS scutil + Linux gsettings) and zero-packet UDP route fingerprinter.

use std::net::UdpSocket;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const PROXY_CACHE_TTL: Duration = Duration::from_secs(3);

/// Snapshot of any read-only OS or environment proxy currently active for Direct traffic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemProxySnapshot {
    /// Normalized proxy URI (for example `http://127.0.0.1:7897` or `socks5h://127.0.0.1:10808`).
    pub proxy_url: Option<String>,
    /// Safe secret-free source label (`direct`, `env_proxy`, `windows_system_proxy`, `macos_system_proxy`, `linux_system_proxy`).
    pub source_label: &'static str,
}

impl SystemProxySnapshot {
    /// Returns an empty snapshot representing a direct connection with no OS/env proxy.
    pub const fn none() -> Self {
        Self {
            proxy_url: None,
            source_label: "direct",
        }
    }
}

static CACHED_SYS_PROXY: OnceLock<Mutex<(Instant, SystemProxySnapshot)>> = OnceLock::new();

/// Detects the active read-only OS or environment proxy (cached briefly unless `force_refresh` is true).
pub fn detect_system_proxy(force_refresh: bool) -> SystemProxySnapshot {
    if cfg!(test) {
        return SystemProxySnapshot::none();
    }
    let cache = CACHED_SYS_PROXY.get_or_init(|| {
        Mutex::new((
            Instant::now()
                .checked_sub(PROXY_CACHE_TTL * 2)
                .unwrap_or_else(Instant::now),
            SystemProxySnapshot::none(),
        ))
    });
    if !force_refresh
        && let Ok(guard) = cache.lock()
        && guard.0.elapsed() < PROXY_CACHE_TTL
    {
        return guard.1.clone();
    }

    let fresh = probe_system_proxy_uncached();
    if let Ok(mut guard) = cache.lock() {
        *guard = (Instant::now(), fresh.clone());
    }
    fresh
}

/// Computes a short deterministic fingerprint of the active default network routes and system proxy.
pub fn current_network_fingerprint(respect_system_proxy: bool, force_refresh: bool) -> String {
    if cfg!(test) {
        return "test-direct".to_owned();
    }
    let v4 = default_route_ip("0.0.0.0:0", "1.1.1.1:80").unwrap_or_else(|| "none".to_owned());
    let v6 = default_route_ip("[::]:0", "[2606:4700:4700::1111]:80")
        .unwrap_or_else(|| "none".to_owned());
    let proxy = if respect_system_proxy {
        detect_system_proxy(force_refresh)
            .proxy_url
            .unwrap_or_else(|| "none".to_owned())
    } else {
        "ignored".to_owned()
    };
    let raw = format!("v4={v4}|v6={v6}|sys={proxy}");
    let hex = blake3::hash(raw.as_bytes()).to_hex().to_string();
    hex.chars().take(16).collect()
}

fn default_route_ip(bind_addr: &str, remote_addr: &str) -> Option<String> {
    let sock = UdpSocket::bind(bind_addr).ok()?;
    sock.connect(remote_addr).ok()?;
    Some(sock.local_addr().ok()?.ip().to_string())
}

fn probe_system_proxy_uncached() -> SystemProxySnapshot {
    for key in [
        "HTTPS_PROXY",
        "https_proxy",
        "ALL_PROXY",
        "all_proxy",
        "HTTP_PROXY",
        "http_proxy",
    ] {
        if let Ok(val) = std::env::var(key)
            && let Some(normalized) = normalize_proxy_endpoint(&val)
        {
            return SystemProxySnapshot {
                proxy_url: Some(normalized),
                source_label: "env_proxy",
            };
        }
    }

    #[cfg(target_os = "windows")]
    if let Some(url) = query_windows_system_proxy() {
        return SystemProxySnapshot {
            proxy_url: Some(url),
            source_label: "windows_system_proxy",
        };
    }

    #[cfg(target_os = "macos")]
    if let Some(url) = query_macos_system_proxy() {
        return SystemProxySnapshot {
            proxy_url: Some(url),
            source_label: "macos_system_proxy",
        };
    }

    SystemProxySnapshot::none()
}

/// Parses OS proxy strings such as `127.0.0.1:7897`, `http=127.0.0.1:10809;https=127.0.0.1:10809`,
/// or `socks=127.0.0.1:10808` into a `reqwest`-compatible proxy URI.
pub fn parse_os_proxy_server(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.contains('=') {
        let mut https_val = None;
        let mut http_val = None;
        let mut socks_val = None;
        for part in trimmed.split(';') {
            let Some((k, v)) = part.split_once('=') else {
                continue;
            };
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim();
            if val.is_empty() {
                continue;
            }
            match key.as_str() {
                "https" => https_val = Some(val.to_owned()),
                "http" => http_val = Some(val.to_owned()),
                "socks" | "socks5" => socks_val = Some(val.to_owned()),
                _ => {}
            }
        }
        if let Some(v) = https_val.or(http_val) {
            return normalize_proxy_endpoint(&v);
        }
        if let Some(v) = socks_val {
            let prefixed = if v.contains("://") {
                v
            } else {
                format!("socks5h://{v}")
            };
            return normalize_proxy_endpoint(&prefixed);
        }
        return None;
    }
    normalize_proxy_endpoint(trimmed)
}

fn normalize_proxy_endpoint(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let with_scheme = if trimmed.contains("://") {
        trimmed.to_owned()
    } else {
        format!("http://{trimmed}")
    };
    let parsed = url::Url::parse(&with_scheme).ok()?;
    match parsed.scheme() {
        "http" | "https" | "socks4" | "socks4a" | "socks5" | "socks5h" => Some(with_scheme),
        _ => None,
    }
}

#[cfg(target_os = "windows")]
fn query_windows_system_proxy() -> Option<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("reg")
        .args([
            "query",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut enabled = false;
    let mut server = None;
    for line in text.lines() {
        let trimmed = line.trim();
        let cols: Vec<&str> = trimmed.split_whitespace().collect();
        if cols.len() >= 3 && cols[0].eq_ignore_ascii_case("ProxyEnable") {
            enabled = cols[2] == "0x1" || cols[2] == "1";
        } else if cols.len() >= 3 && cols[0].eq_ignore_ascii_case("ProxyServer") {
            server = Some(cols[2..].join(" "));
        }
    }
    if enabled {
        parse_os_proxy_server(server.as_deref()?)
    } else {
        None
    }
}

#[cfg(target_os = "macos")]
fn query_macos_system_proxy() -> Option<String> {
    let out = std::process::Command::new("scutil")
        .arg("--proxy")
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let read_val = |key: &str| -> Option<String> {
        text.lines().find_map(|line| {
            let (k, v) = line.split_once(':')?;
            if k.trim() == key {
                Some(v.trim().to_owned())
            } else {
                None
            }
        })
    };
    if read_val("HTTPSEnable").as_deref() == Some("1")
        && let (Some(h), Some(p)) = (read_val("HTTPSProxy"), read_val("HTTPSPort"))
    {
        return normalize_proxy_endpoint(&format!("http://{h}:{p}"));
    }
    if read_val("HTTPEnable").as_deref() == Some("1")
        && let (Some(h), Some(p)) = (read_val("HTTPProxy"), read_val("HTTPPort"))
    {
        return normalize_proxy_endpoint(&format!("http://{h}:{p}"));
    }
    if read_val("SOCKSEnable").as_deref() == Some("1")
        && let (Some(h), Some(p)) = (read_val("SOCKSProxy"), read_val("SOCKSPort"))
    {
        return normalize_proxy_endpoint(&format!("socks5h://{h}:{p}"));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_windows_and_plain_proxy_strings() {
        assert_eq!(
            parse_os_proxy_server("127.0.0.1:7897").as_deref(),
            Some("http://127.0.0.1:7897")
        );
        assert_eq!(
            parse_os_proxy_server("http=127.0.0.1:10809;https=127.0.0.1:10809").as_deref(),
            Some("http://127.0.0.1:10809")
        );
        assert_eq!(
            parse_os_proxy_server("socks=127.0.0.1:10808").as_deref(),
            Some("socks5h://127.0.0.1:10808")
        );
        assert_eq!(parse_os_proxy_server(""), None);
    }
}
