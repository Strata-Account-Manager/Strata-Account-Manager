//! Multi-format proxy list parser supporting URI, IPv6, complex passwords, and sticky dedup.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-13): Fall through to host:port:user:pass when `@` appears inside password rather than separating host:port.
//! - 1.0.0 (2026-12-13): Initial ProxyListParser handling comments, IPv6, `@`/`:` in passwords, and sticky dedup.

use crate::proxy::{ProxyAuthConfig, ProxyDedupKey, ProxyProfile, ProxyScheme};
use crate::security::SecretString;
use std::collections::HashSet;

/// Safe diagnostic describing a malformed line rejected by [`ProxyListParser`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RejectedProxyLine {
    /// 1-based line number in the input text.
    pub line_number: usize,
    /// Redaction-safe English explanation of the parse error.
    pub reason: String,
}

/// Output produced by [`ProxyListParser::parse_lines`].
#[derive(Debug, Clone)]
pub struct ParsedProxyBatch {
    /// Deduplicated, valid proxy profiles ready to store.
    pub profiles: Vec<ProxyProfile>,
    /// Count of duplicate lines skipped via [`ProxyDedupKey`].
    pub duplicates_skipped: usize,
    /// Malformed non-comment lines that could not be parsed.
    pub rejected_lines: Vec<RejectedProxyLine>,
}

/// Stateless parser for bulk proxy import lists.
pub struct ProxyListParser;

impl ProxyListParser {
    /// Parses multi-line proxy lists ignoring blank lines and `#` / `//` comments.
    pub fn parse_lines(input: &str, default_scheme: ProxyScheme) -> ParsedProxyBatch {
        let mut profiles = Vec::new();
        let mut seen: HashSet<ProxyDedupKey> = HashSet::new();
        let mut duplicates_skipped = 0usize;
        let mut rejected_lines = Vec::new();

        for (index, raw_line) in input.lines().enumerate() {
            let line_number = index + 1;
            let trimmed = raw_line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with("//") {
                continue;
            }

            match Self::parse_single_line(trimmed, default_scheme) {
                Ok(profile) => {
                    if seen.insert(profile.dedup_key()) {
                        profiles.push(profile);
                    } else {
                        duplicates_skipped += 1;
                    }
                }
                Err(reason) => rejected_lines.push(RejectedProxyLine {
                    line_number,
                    reason,
                }),
            }
        }

        ParsedProxyBatch {
            profiles,
            duplicates_skipped,
            rejected_lines,
        }
    }

    fn parse_single_line(line: &str, default_scheme: ProxyScheme) -> Result<ProxyProfile, String> {
        let (scheme, rest) = if let Some((raw_scheme, after)) = line.split_once("://") {
            let parsed_scheme = parse_strict_scheme(raw_scheme)?;
            (parsed_scheme, after.trim())
        } else {
            (default_scheme, line)
        };

        // Strip optional trailing path/query suffix when someone pastes a full URL.
        let authority = rest.split('/').next().unwrap_or(rest).trim();
        if authority.is_empty() {
            return Err("Proxy endpoint authority is empty".to_owned());
        }

        // Format A: `[user:pass@]host:port` (only match `@` separator when right side is valid host:port,
        // so `host:port:user:p@ss` with `@` inside the password falls through to Format B/C cleanly).
        if let Some((userinfo, host_port)) = authority.rsplit_once('@')
            && let Ok((host, port)) = parse_host_port(host_port)
        {
            let auth = parse_userinfo(userinfo)?;
            let mut profile = ProxyProfile::new(scheme, host, port);
            profile.auth = auth;
            return Ok(profile);
        }

        // Format B: `[ipv6]:port[:user:pass]`
        if authority.starts_with('[') {
            return parse_bracketed_ipv6_line(scheme, authority);
        }

        // Format C: `host:port` or `host:port:user:pass` (password may contain `:`).
        let parts: Vec<&str> = authority.splitn(4, ':').collect();
        match parts.as_slice() {
            [host, port_str] => {
                let port = parse_port(port_str)?;
                validate_host(host)?;
                Ok(ProxyProfile::new(scheme, *host, port))
            }
            [host, port_str, user, pass] => {
                let port = parse_port(port_str)?;
                validate_host(host)?;
                if user.is_empty() {
                    return Err("Proxy username is empty in host:port:user:pass".to_owned());
                }
                let mut profile = ProxyProfile::new(scheme, *host, port);
                profile.auth = ProxyAuthConfig::UserPass {
                    username: (*user).to_owned(),
                    password: SecretString::new(*pass),
                };
                Ok(profile)
            }
            _ => Err("Unsupported proxy format; expected host:port, host:port:user:pass, or scheme://user:pass@host:port".to_owned()),
        }
    }
}

fn parse_strict_scheme(raw: &str) -> Result<ProxyScheme, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "http" => Ok(ProxyScheme::Http),
        "https" => Ok(ProxyScheme::Https),
        "socks4" => Ok(ProxyScheme::Socks4),
        "socks4a" => Ok(ProxyScheme::Socks4a),
        "socks5" => Ok(ProxyScheme::Socks5),
        "socks5h" => Ok(ProxyScheme::Socks5h),
        other => Err(format!("Unsupported proxy scheme '{other}'")),
    }
}

fn parse_bracketed_ipv6_line(scheme: ProxyScheme, authority: &str) -> Result<ProxyProfile, String> {
    let Some(close_idx) = authority.find(']') else {
        return Err("Unclosed IPv6 bracket '[' in proxy host".to_owned());
    };
    let ipv6_host = &authority[1..close_idx];
    validate_host(ipv6_host)?;
    let remainder = authority[close_idx + 1..]
        .strip_prefix(':')
        .ok_or_else(|| "Missing ':port' after IPv6 host bracket".to_owned())?;

    let parts: Vec<&str> = remainder.splitn(3, ':').collect();
    match parts.as_slice() {
        [port_str] => Ok(ProxyProfile::new(scheme, ipv6_host, parse_port(port_str)?)),
        [port_str, user, pass] => {
            let port = parse_port(port_str)?;
            let mut profile = ProxyProfile::new(scheme, ipv6_host, port);
            profile.auth = ProxyAuthConfig::UserPass {
                username: (*user).to_owned(),
                password: SecretString::new(*pass),
            };
            Ok(profile)
        }
        _ => Err("Invalid IPv6 proxy credential suffix".to_owned()),
    }
}

fn parse_host_port(host_port: &str) -> Result<(String, u16), String> {
    if let Some(rest) = host_port.strip_prefix('[') {
        let Some((ipv6, port_part)) = rest.split_once("]:") else {
            return Err("Invalid bracketed IPv6 host:port".to_owned());
        };
        validate_host(ipv6)?;
        return Ok((ipv6.to_owned(), parse_port(port_part)?));
    }

    let Some((host, port_str)) = host_port.rsplit_once(':') else {
        return Err("Missing ':port' in proxy endpoint".to_owned());
    };
    validate_host(host)?;
    Ok((host.to_owned(), parse_port(port_str)?))
}

fn parse_userinfo(userinfo: &str) -> Result<ProxyAuthConfig, String> {
    let Some((user, pass)) = userinfo.split_once(':') else {
        return Err("Proxy userinfo must contain 'username:password'".to_owned());
    };
    if user.is_empty() {
        return Err("Proxy username cannot be empty".to_owned());
    }
    Ok(ProxyAuthConfig::UserPass {
        username: user.to_owned(),
        password: SecretString::new(pass),
    })
}

fn validate_host(host: &str) -> Result<(), String> {
    let trimmed = host.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
        return Err("Proxy host is empty or contains whitespace".to_owned());
    }
    Ok(())
}

fn parse_port(raw: &str) -> Result<u16, String> {
    let port: u16 = raw
        .trim()
        .parse()
        .map_err(|_| "Proxy port must be a valid integer in 1..=65535".to_owned())?;
    if port == 0 {
        return Err("Proxy port cannot be 0".to_owned());
    }
    Ok(port)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_twenty_proxy_variants_skipping_comments_and_preserving_sticky_sessions() {
        let input = concat!(
            "# Top comment should be skipped silently\n",
            "// Another comment\n",
            "\n",
            "10.0.0.1:8080\n",
            "10.0.0.1:8080\n",
            "10.0.0.2:3128:alice:p@ss:with:colons\n",
            "http://bob:my@weird@pass@proxy.example.com:8000\n",
            "https://proxy.secure.example:8443/\n",
            "socks4://192.168.1.5:1080\n",
            "socks4a://192.168.1.6:1080\n",
            "socks5://user-s1:pass123@gw.example.com:1080\n",
            "socks5://user-s2:pass123@gw.example.com:1080\n",
            "socks5h://user-s1:pass123@gw.example.com:1080\n",
            "[2001:db8::1]:1080\n",
            "[2001:db8::2]:1080:v6user:v6:pass\n",
            "socks5://v6u:p@ss@[2001:db8::3]:1080\n",
            "bareuser:barepass@edge.example.com:9000\n",
            "127.0.0.1:0\n",
            "ftp://unsupported.example:21\n",
            "missing_port_only\n"
        );

        let batch = ProxyListParser::parse_lines(input, ProxyScheme::Http);
        assert_eq!(batch.duplicates_skipped, 1);
        assert_eq!(batch.rejected_lines.len(), 3);
        assert_eq!(batch.profiles.len(), 13);

        // Verify password containing both `@` and `:` preserved verbatim.
        assert!(matches!(
            &batch.profiles[1].auth,
            ProxyAuthConfig::UserPass { username, password }
            if username == "alice" && password.expose_secret() == "p@ss:with:colons"
        ));
        assert!(matches!(
            &batch.profiles[2].auth,
            ProxyAuthConfig::UserPass { username, password }
            if username == "bob" && password.expose_secret() == "my@weird@pass"
        ));
        // Sticky users on same gw.example.com:1080 must NOT be deduplicated away.
        assert_eq!(batch.profiles[6].host, "gw.example.com");
        assert_eq!(batch.profiles[7].host, "gw.example.com");
        assert_ne!(batch.profiles[6].dedup_key(), batch.profiles[7].dedup_key());
        // IPv6 bracket formatting verified.
        assert_eq!(batch.profiles[9].canonical_host_port(), "[2001:db8::1]:1080");
        assert_eq!(batch.profiles[11].canonical_host_port(), "[2001:db8::3]:1080");
    }
}
