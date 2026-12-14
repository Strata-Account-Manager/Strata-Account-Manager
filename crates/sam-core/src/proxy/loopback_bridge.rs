//! Ephemeral `127.0.0.1` HTTP CONNECT relay authenticating upstream SOCKS5/HTTP proxies for WebViews.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-13): Delegate upstream SOCKS5/HTTP handshakes to proxy/upstream_handshake.rs.
//! - 1.0.0 (2026-12-13): Initial LocalLoopbackProxyBridge supporting upstream SOCKS5 RFC 1928/1929 and HTTP CONNECT.

use crate::error::{SamError, SamResult};
use crate::proxy::ProxyProfile;
use crate::proxy::upstream_handshake::connect_upstream_tunnel;
use std::net::SocketAddr;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio_util::sync::CancellationToken;

/// Active lifecycle handle for a local loopback proxy relay bound strictly to `127.0.0.1`.
pub struct LocalAuthRelayHandle {
    listen_addr: SocketAddr,
    shutdown: CancellationToken,
}

impl LocalAuthRelayHandle {
    /// Returns the local socket address (`127.0.0.1:<ephemeral>`).
    pub const fn listen_addr(&self) -> SocketAddr {
        self.listen_addr
    }

    /// Returns the local `http://127.0.0.1:<port>` proxy URL suitable for WebView2 / Chromium flags.
    pub fn local_proxy_url(&self) -> String {
        format!("http://{}", self.listen_addr)
    }

    /// Cancels the listener loop and closes idle relay resources cleanly.
    pub fn shutdown(&self) {
        self.shutdown.cancel();
    }
}

impl Drop for LocalAuthRelayHandle {
    fn drop(&mut self) {
        self.shutdown.cancel();
    }
}

/// Spawns a loopback-only local HTTP `CONNECT` proxy forwarding to an authenticated upstream proxy.
pub struct LocalLoopbackProxyBridge;

impl LocalLoopbackProxyBridge {
    /// Starts an ephemeral loopback relay on `127.0.0.1:0` forwarding to `upstream`.
    pub async fn start(upstream: ProxyProfile) -> SamResult<LocalAuthRelayHandle> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|err| SamError::network(format!("Failed to bind local loopback relay: {err}")))?;
        let listen_addr = listener
            .local_addr()
            .map_err(|err| SamError::network(format!("Failed to inspect relay address: {err}")))?;
        let shutdown = CancellationToken::new();
        let child_token = shutdown.clone();

        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = child_token.cancelled() => break,
                    accepted = listener.accept() => {
                        let Ok((client_stream, _)) = accepted else { continue; };
                        let profile = upstream.clone();
                        let conn_token = child_token.clone();
                        tokio::spawn(async move {
                            let _ = handle_client_tunnel(client_stream, profile, conn_token).await;
                        });
                    }
                }
            }
        });

        Ok(LocalAuthRelayHandle {
            listen_addr,
            shutdown,
        })
    }
}

async fn handle_client_tunnel(
    client_stream: TcpStream,
    upstream: ProxyProfile,
    shutdown: CancellationToken,
) -> SamResult<()> {
    let mut reader = BufReader::new(client_stream);
    let mut request_line = String::new();
    let n = reader.read_line(&mut request_line).await?;
    if n == 0 {
        return Ok(());
    }

    let mut header_line = String::new();
    loop {
        header_line.clear();
        let read = reader.read_line(&mut header_line).await?;
        if read == 0 || header_line == "\r\n" || header_line == "\n" {
            break;
        }
    }

    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or_default();
    let target = parts.next().unwrap_or_default();
    if !method.eq_ignore_ascii_case("CONNECT") {
        let mut raw = reader.into_inner();
        let _ = raw
            .write_all(b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\n\r\n")
            .await;
        return Ok(());
    }

    let (target_host, target_port) = split_target_host_port(target)?;
    let mut upstream_stream = match connect_upstream_tunnel(&upstream, &target_host, target_port).await
    {
        Ok(stream) => stream,
        Err(err) => {
            let mut raw = reader.into_inner();
            let _ = raw
                .write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n")
                .await;
            return Err(err);
        }
    };

    let mut client = reader.into_inner();
    client
        .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
        .await?;

    tokio::select! {
        _ = shutdown.cancelled() => {}
        _ = tokio::io::copy_bidirectional(&mut client, &mut upstream_stream) => {}
    }
    Ok(())
}

fn split_target_host_port(target: &str) -> SamResult<(String, u16)> {
    if let Some(rest) = target.strip_prefix('[') {
        let Some((host, port_str)) = rest.split_once("]:") else {
            return Err(SamError::invalid_input("Malformed IPv6 CONNECT target"));
        };
        let port = port_str
            .parse::<u16>()
            .map_err(|_| SamError::invalid_input("Invalid CONNECT port"))?;
        return Ok((host.to_owned(), port));
    }

    let Some((host, port_str)) = target.rsplit_once(':') else {
        return Err(SamError::invalid_input("Missing port in CONNECT target"));
    };
    let port = port_str
        .parse::<u16>()
        .map_err(|_| SamError::invalid_input("Invalid CONNECT port"))?;
    Ok((host.to_owned(), port))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proxy::{ProxyAuthConfig, ProxyScheme};
    use crate::security::SecretString;
    use tokio::io::AsyncReadExt;

    #[tokio::test]
    async fn relays_http_connect_through_authenticated_mock_socks5_server()
    -> Result<(), Box<dyn std::error::Error>> {
        let echo_listener = TcpListener::bind("127.0.0.1:0").await?;
        let echo_addr = echo_listener.local_addr()?;
        tokio::spawn(async move {
            if let Ok((mut sock, _)) = echo_listener.accept().await {
                let mut buf = [0u8; 64];
                if let Ok(n) = sock.read(&mut buf).await {
                    let _ = sock.write_all(&buf[..n]).await;
                }
            }
        });

        let socks_listener = TcpListener::bind("127.0.0.1:0").await?;
        let socks_addr = socks_listener.local_addr()?;
        tokio::spawn(async move {
            let Ok((mut client, _)) = socks_listener.accept().await else {
                return;
            };
            let mut greeting = [0u8; 4];
            if client.read_exact(&mut greeting).await.is_err() {
                return;
            }
            let _ = client.write_all(&[0x05, 0x02]).await;

            let mut ver_ulen = [0u8; 2];
            if client.read_exact(&mut ver_ulen).await.is_err() {
                return;
            }
            let mut ubuf = vec![0u8; usize::from(ver_ulen[1])];
            if client.read_exact(&mut ubuf).await.is_err() {
                return;
            }
            let mut plen = [0u8; 1];
            if client.read_exact(&mut plen).await.is_err() {
                return;
            }
            let mut pbuf = vec![0u8; usize::from(plen[0])];
            if client.read_exact(&mut pbuf).await.is_err() {
                return;
            }
            let auth_ok = ubuf == b"relay_user" && pbuf == b"relay_pass!";
            let _ = client.write_all(&[0x01, if auth_ok { 0x00 } else { 0x01 }]).await;
            if !auth_ok {
                return;
            }

            let mut req_head = [0u8; 4];
            if client.read_exact(&mut req_head).await.is_err() {
                return;
            }
            let mut ip_port = [0u8; 6];
            if client.read_exact(&mut ip_port).await.is_err() {
                return;
            }
            let target_ip = std::net::Ipv4Addr::new(ip_port[0], ip_port[1], ip_port[2], ip_port[3]);
            let target_port = u16::from_be_bytes([ip_port[4], ip_port[5]]);
            let Ok(mut target_conn) = TcpStream::connect((target_ip, target_port)).await else {
                return;
            };
            let _ = client
                .write_all(&[0x05, 0x00, 0x00, 0x01, 127, 0, 0, 1, 0, 0])
                .await;
            let _ = tokio::io::copy_bidirectional(&mut client, &mut target_conn).await;
        });

        let mut upstream = ProxyProfile::new(ProxyScheme::Socks5, "127.0.0.1", socks_addr.port());
        upstream.auth = ProxyAuthConfig::UserPass {
            username: "relay_user".to_owned(),
            password: SecretString::new("relay_pass!"),
        };
        let handle = LocalLoopbackProxyBridge::start(upstream).await?;
        assert!(handle.local_proxy_url().starts_with("http://127.0.0.1:"));

        let mut browser_sock = TcpStream::connect(handle.listen_addr()).await?;
        let connect_req = format!("CONNECT {echo_addr} HTTP/1.1\r\nHost: {echo_addr}\r\n\r\n");
        browser_sock.write_all(connect_req.as_bytes()).await?;

        let mut resp_buf = [0u8; 64];
        let n = browser_sock.read(&mut resp_buf).await?;
        let resp_text = std::str::from_utf8(&resp_buf[..n])?;
        assert!(resp_text.starts_with("HTTP/1.1 200"));

        browser_sock.write_all(b"SAM-SOCKS5-OK").await?;
        let mut echo_buf = [0u8; 13];
        browser_sock.read_exact(&mut echo_buf).await?;
        assert_eq!(&echo_buf, b"SAM-SOCKS5-OK");

        handle.shutdown();
        Ok(())
    }
}
