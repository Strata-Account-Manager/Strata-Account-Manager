//! Loopback Chrome DevTools Protocol (CDP) `Extensions.loadUnpacked` loader for Chrome 137+.
//!
//! Connects strictly to `127.0.0.1:<ephemeral>` after launching an isolated profile with
//! `--remote-debugging-port=<port>` and `--enable-unsafe-extension-debugging`, invokes
//! `Extensions.loadUnpacked`, and reports runtime IDs or explicit rejection errors.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-16): Compact error builders and WebSocket frame helpers to stay well under the 300-line cap.
//! - 1.0.0 (2026-12-16): Initial pure-Rust RFC 6455 loopback CDP Extensions.loadUnpacked loader with zero extra crate dependencies.

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use rand::RngCore;
use rand::rngs::OsRng;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// One extension loaded successfully at runtime via CDP `Extensions.loadUnpacked`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CdpLoadedExtension {
    /// Absolute unpacked directory path sent to Chrome.
    pub path: String,
    /// Runtime extension identifier assigned by Chrome.
    pub runtime_id: String,
}

/// One extension rejected by Chrome during CDP `Extensions.loadUnpacked`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CdpRejectedExtension {
    /// Absolute unpacked directory path attempted.
    pub path: String,
    /// Diagnostic error message returned by Chrome CDP.
    pub reason: String,
}

/// Outcome of attempting runtime CDP extension loading on Google Chrome 137+.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CdpLoadReport {
    /// Extensions confirmed loaded by Chrome with runtime IDs.
    pub loaded: Vec<CdpLoadedExtension>,
    /// Extensions rejected individually by Chrome.
    pub rejected: Vec<CdpRejectedExtension>,
    /// Top-level diagnostic warning if Chrome refused CDP connection or blocked `Extensions.loadUnpacked`.
    pub blocked_reason: Option<String>,
}

impl CdpLoadReport {
    fn blocked(reason: String) -> Self {
        Self { loaded: Vec::new(), rejected: Vec::new(), blocked_reason: Some(reason) }
    }
}

/// Pure-Rust loopback CDP client invoking `Extensions.loadUnpacked`.
pub struct CdpExtensionLoader;

impl CdpExtensionLoader {
    /// Polls `127.0.0.1:<port>/json/version` up to `timeout_ms` and invokes `Extensions.loadUnpacked` for each path.
    pub async fn load_unpacked_extensions(port: u16, paths: &[String], timeout_ms: u64) -> CdpLoadReport {
        if paths.is_empty() {
            return CdpLoadReport::default();
        }
        let deadline = Instant::now() + Duration::from_millis(timeout_ms.max(1_000));
        let ws_path = match poll_browser_ws_path(port, deadline).await {
            Ok(p) => p,
            Err(reason) => return CdpLoadReport::blocked(reason),
        };
        let mut stream = match connect_cdp_websocket(port, &ws_path).await {
            Ok(s) => s,
            Err(reason) => return CdpLoadReport::blocked(reason),
        };

        let mut report = CdpLoadReport::default();
        for (idx, ext_path) in paths.iter().enumerate() {
            let req_id = (idx as u64) + 1;
            let payload = json!({
                "id": req_id,
                "method": "Extensions.loadUnpacked",
                "params": { "path": ext_path }
            })
            .to_string();

            if let Err(err) = write_masked_text_frame(&mut stream, payload.as_bytes()).await {
                report.blocked_reason = Some(format!("CDP WebSocket write failed: {err}"));
                break;
            }
            match read_cdp_response_for_id(&mut stream, req_id, Duration::from_secs(4)).await {
                Ok(resp) => {
                    if let Some(id) = resp.get("result").and_then(|r| r.get("id")).and_then(Value::as_str) {
                        report.loaded.push(CdpLoadedExtension { path: ext_path.clone(), runtime_id: id.to_owned() });
                    } else {
                        let msg = resp
                            .get("error")
                            .and_then(|e| e.get("message"))
                            .and_then(Value::as_str)
                            .unwrap_or("Unexpected CDP response payload")
                            .to_owned();
                        report.rejected.push(CdpRejectedExtension { path: ext_path.clone(), reason: msg.clone() });
                        if report.blocked_reason.is_none() {
                            report.blocked_reason = Some(format!("Chrome rejected CDP Extensions.loadUnpacked: {msg}"));
                        }
                    }
                }
                Err(reason) => {
                    report.rejected.push(CdpRejectedExtension { path: ext_path.clone(), reason: reason.clone() });
                    if report.blocked_reason.is_none() {
                        report.blocked_reason = Some(reason);
                    }
                }
            }
        }
        report
    }
}

async fn poll_browser_ws_path(port: u16, deadline: Instant) -> Result<String, String> {
    let mut last_err = String::from("Timed out waiting for Chrome DevTools endpoint");
    while Instant::now() < deadline {
        match fetch_json_version_ws_path(port).await {
            Ok(ws_path) => return Ok(ws_path),
            Err(err) => last_err = err,
        }
        tokio::time::sleep(Duration::from_millis(220)).await;
    }
    Err(format!("Chrome 137+ DevTools endpoint on 127.0.0.1:{port} did not become ready ({last_err})"))
}

async fn fetch_json_version_ws_path(port: u16) -> Result<String, String> {
    let mut stream = tokio::time::timeout(Duration::from_millis(800), TcpStream::connect(("127.0.0.1", port)))
        .await
        .map_err(|_| "connect timeout".to_owned())?
        .map_err(|e| e.to_string())?;
    let req = format!("GET /json/version HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).await.map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    let _ = tokio::time::timeout(Duration::from_millis(800), stream.read_to_end(&mut buf)).await;
    let raw = String::from_utf8_lossy(&buf);
    let (_, body) = raw.split_once("\r\n\r\n").ok_or_else(|| "incomplete HTTP response".to_owned())?;
    let json: Value = serde_json::from_str(body.trim()).map_err(|e| e.to_string())?;
    let ws_url = json.get("webSocketDebuggerUrl").and_then(Value::as_str).ok_or_else(|| "missing webSocketDebuggerUrl".to_owned())?;
    let after = ws_url.strip_prefix("ws://").ok_or_else(|| "unexpected WebSocket scheme".to_owned())?;
    let slash = after.find('/').ok_or_else(|| "missing WebSocket path".to_owned())?;
    Ok(after[slash..].to_owned())
}

async fn connect_cdp_websocket(port: u16, ws_path: &str) -> Result<TcpStream, String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))
        .await
        .map_err(|e| format!("Failed connecting CDP WebSocket: {e}"))?;
    let mut nonce = [0u8; 16];
    OsRng.fill_bytes(&mut nonce);
    let key = BASE64_STD.encode(nonce);
    let handshake = format!(
        "GET {ws_path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    stream.write_all(handshake.as_bytes()).await.map_err(|e| format!("CDP handshake write failed: {e}"))?;

    let mut header_buf = Vec::new();
    let mut byte = [0u8; 1];
    while header_buf.len() < 4096 {
        let n = tokio::time::timeout(Duration::from_secs(2), stream.read(&mut byte))
            .await
            .map_err(|_| "Timed out waiting for CDP WebSocket upgrade".to_owned())?
            .map_err(|e| format!("CDP handshake read failed: {e}"))?;
        if n == 0 {
            return Err("Chrome closed CDP connection during handshake".to_owned());
        }
        header_buf.push(byte[0]);
        if header_buf.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    let header_str = String::from_utf8_lossy(&header_buf);
    let status_line = header_str.lines().next().unwrap_or_default();
    if !status_line.contains(" 101 ") {
        return Err(format!("CDP WebSocket upgrade rejected ({status_line})"));
    }
    Ok(stream)
}

async fn write_masked_text_frame(stream: &mut TcpStream, payload: &[u8]) -> Result<(), String> {
    let mut mask = [0u8; 4];
    OsRng.fill_bytes(&mut mask);
    let mut frame = Vec::with_capacity(payload.len() + 14);
    frame.push(0x81);
    let len = payload.len();
    if len < 126 {
        frame.push(0x80 | (len as u8));
    } else if len <= 65_535 {
        frame.push(0x80 | 126);
        frame.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        frame.push(0x80 | 127);
        frame.extend_from_slice(&(len as u64).to_be_bytes());
    }
    frame.extend_from_slice(&mask);
    for (idx, b) in payload.iter().enumerate() {
        frame.push(b ^ mask[idx % 4]);
    }
    stream.write_all(&frame).await.map_err(|e| e.to_string())
}

async fn read_cdp_response_for_id(stream: &mut TcpStream, expected_id: u64, timeout: Duration) -> Result<Value, String> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        let (opcode, data) = read_ws_frame(stream, deadline.saturating_duration_since(Instant::now())).await?;
        if opcode == 0x8 {
            return Err("Chrome closed CDP WebSocket while loading extension".to_owned());
        }
        if opcode == 0x1
            && let Ok(json) = serde_json::from_slice::<Value>(&data)
            && json.get("id").and_then(Value::as_u64) == Some(expected_id)
        {
            return Ok(json);
        }
    }
    Err("Timed out waiting for Chrome CDP Extensions.loadUnpacked response".to_owned())
}

async fn read_ws_frame(stream: &mut TcpStream, timeout: Duration) -> Result<(u8, Vec<u8>), String> {
    let mut head = [0u8; 2];
    tokio::time::timeout(timeout, stream.read_exact(&mut head))
        .await
        .map_err(|_| "CDP frame read timed out".to_owned())?
        .map_err(|e| format!("CDP frame header read error: {e}"))?;
    let opcode = head[0] & 0x0F;
    let masked = (head[1] & 0x80) != 0;
    let payload_len: usize = match head[1] & 0x7F {
        n @ 0..=125 => usize::from(n),
        126 => {
            let mut ext = [0u8; 2];
            stream.read_exact(&mut ext).await.map_err(|e| e.to_string())?;
            usize::from(u16::from_be_bytes(ext))
        }
        _ => {
            let mut ext = [0u8; 8];
            stream.read_exact(&mut ext).await.map_err(|e| e.to_string())?;
            usize::try_from(u64::from_be_bytes(ext)).map_err(|_| "CDP frame too large".to_owned())?
        }
    };
    if payload_len > 4 * 1024 * 1024 {
        return Err("CDP frame exceeds 4 MiB safety cap".to_owned());
    }
    let mut mask = [0u8; 4];
    if masked {
        stream.read_exact(&mut mask).await.map_err(|e| e.to_string())?;
    }
    let mut buf = vec![0u8; payload_len];
    if payload_len > 0 {
        stream.read_exact(&mut buf).await.map_err(|e| e.to_string())?;
    }
    if masked {
        for (i, b) in buf.iter_mut().enumerate() {
            *b ^= mask[i % 4];
        }
    }
    Ok((opcode, buf))
}
