//! Upstream SOCKS5 (RFC 1928/1929) and HTTP CONNECT tunnel handshake routines.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Extract upstream proxy tunnel handshakes from loopback_bridge.rs.

use crate::error::{SamError, SamResult};
use crate::proxy::{ProxyAuthConfig, ProxyProfile, ProxyScheme};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use std::net::IpAddr;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

/// Opens a TCP tunnel to `(target_host, target_port)` through `upstream`.
pub(crate) async fn connect_upstream_tunnel(
    upstream: &ProxyProfile,
    target_host: &str,
    target_port: u16,
) -> SamResult<TcpStream> {
    let addr = upstream.canonical_host_port();
    let mut stream = TcpStream::connect(&addr)
        .await
        .map_err(|err| SamError::network(format!("Failed to connect upstream proxy: {err}")))?;

    match upstream.scheme {
        ProxyScheme::Socks5 | ProxyScheme::Socks5h => {
            socks5_handshake(&mut stream, &upstream.auth, target_host, target_port).await?;
        }
        ProxyScheme::Http | ProxyScheme::Https => {
            http_connect_handshake(&mut stream, &upstream.auth, target_host, target_port).await?;
        }
        ProxyScheme::Socks4 | ProxyScheme::Socks4a => {
            return Err(SamError::network(
                "Loopback auth relay supports HTTP/HTTPS/SOCKS5 upstream proxies",
            ));
        }
    }
    Ok(stream)
}

async fn socks5_handshake(
    stream: &mut TcpStream,
    auth: &ProxyAuthConfig,
    target_host: &str,
    target_port: u16,
) -> SamResult<()> {
    let creds = match auth {
        ProxyAuthConfig::UserPass { username, password } => {
            Some((username.as_str(), password.expose_secret()))
        }
        _ => None,
    };

    if creds.is_some() {
        stream.write_all(&[0x05, 0x02, 0x00, 0x02]).await?;
    } else {
        stream.write_all(&[0x05, 0x01, 0x00]).await?;
    }

    let mut method_resp = [0u8; 2];
    stream.read_exact(&mut method_resp).await?;
    if method_resp[0] != 0x05 {
        return Err(SamError::network("Upstream proxy did not return SOCKS5 version"));
    }

    match method_resp[1] {
        0x00 => {}
        0x02 => {
            let (user, pass) = creds
                .ok_or_else(|| SamError::network("Upstream SOCKS5 requires username/password"))?;
            if user.len() > 255 || pass.len() > 255 {
                return Err(SamError::invalid_input("SOCKS5 credentials exceed 255 bytes"));
            }
            let mut auth_buf = Vec::with_capacity(3 + user.len() + pass.len());
            auth_buf.push(0x01);
            auth_buf.push(user.len() as u8);
            auth_buf.extend_from_slice(user.as_bytes());
            auth_buf.push(pass.len() as u8);
            auth_buf.extend_from_slice(pass.as_bytes());
            stream.write_all(&auth_buf).await?;

            let mut auth_resp = [0u8; 2];
            stream.read_exact(&mut auth_resp).await?;
            if auth_resp[1] != 0x00 {
                return Err(SamError::network("Upstream SOCKS5 authentication failed"));
            }
        }
        _ => {
            return Err(SamError::network(
                "Upstream SOCKS5 rejected authentication methods",
            ));
        }
    }

    let mut req = Vec::with_capacity(7 + target_host.len());
    req.extend_from_slice(&[0x05, 0x01, 0x00]);
    if let Ok(ip) = target_host.parse::<IpAddr>() {
        match ip {
            IpAddr::V4(v4) => {
                req.push(0x01);
                req.extend_from_slice(&v4.octets());
            }
            IpAddr::V6(v6) => {
                req.push(0x04);
                req.extend_from_slice(&v6.octets());
            }
        }
    } else {
        if target_host.len() > 255 {
            return Err(SamError::invalid_input("Target hostname exceeds 255 bytes"));
        }
        req.push(0x03);
        req.push(target_host.len() as u8);
        req.extend_from_slice(target_host.as_bytes());
    }
    req.extend_from_slice(&target_port.to_be_bytes());
    stream.write_all(&req).await?;

    let mut reply_head = [0u8; 4];
    stream.read_exact(&mut reply_head).await?;
    if reply_head[0] != 0x05 || reply_head[1] != 0x00 {
        return Err(SamError::network(format!(
            "Upstream SOCKS5 CONNECT failed with status 0x{:02X}",
            reply_head[1]
        )));
    }

    match reply_head[3] {
        0x01 => {
            let mut skip = [0u8; 6];
            stream.read_exact(&mut skip).await?;
        }
        0x03 => {
            let mut len = [0u8; 1];
            stream.read_exact(&mut len).await?;
            let mut skip = vec![0u8; usize::from(len[0]) + 2];
            stream.read_exact(&mut skip).await?;
        }
        0x04 => {
            let mut skip = [0u8; 18];
            stream.read_exact(&mut skip).await?;
        }
        _ => return Err(SamError::network("Upstream SOCKS5 returned invalid ATYP")),
    }

    Ok(())
}

async fn http_connect_handshake(
    stream: &mut TcpStream,
    auth: &ProxyAuthConfig,
    target_host: &str,
    target_port: u16,
) -> SamResult<()> {
    let authority = if target_host.contains(':') {
        format!("[{target_host}]:{target_port}")
    } else {
        format!("{target_host}:{target_port}")
    };

    let mut req = format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n");
    match auth {
        ProxyAuthConfig::UserPass { username, password } => {
            let encoded = BASE64_STD.encode(format!("{username}:{}", password.expose_secret()));
            req.push_str(&format!("Proxy-Authorization: Basic {encoded}\r\n"));
        }
        ProxyAuthConfig::BearerToken { header_name, token } => {
            let name = header_name.as_deref().unwrap_or("Proxy-Authorization");
            req.push_str(&format!("{name}: Bearer {}\r\n", token.expose_secret()));
        }
        ProxyAuthConfig::None | ProxyAuthConfig::IpWhitelist => {}
    }
    req.push_str("\r\n");
    stream.write_all(req.as_bytes()).await?;

    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    reader.read_line(&mut status_line).await?;
    if !status_line.contains(" 200 ") {
        return Err(SamError::network(
            "Upstream HTTP proxy rejected CONNECT request",
        ));
    }

    let mut line = String::new();
    loop {
        line.clear();
        let read = reader.read_line(&mut line).await?;
        if read == 0 || line == "\r\n" || line == "\n" {
            break;
        }
    }
    Ok(())
}
