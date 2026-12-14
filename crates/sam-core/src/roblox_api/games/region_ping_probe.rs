//! Game-server region IP discovery (`join-game-instance`) and direct TCP RTT ping probe.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Initial ServerRegionPingProbe supporting isTeleport sub-places and TCP RTT measurement.

use crate::error::{SamError, SamResult};
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::{PipelineRequest, RobloxHttpPipeline};
use crate::security::SecretString;
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::time::{Duration, Instant};
use tokio::net::TcpStream;
use uuid::Uuid;

/// Network endpoint and measured RTT discovered for a Roblox game server instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerRegionProbeResult {
    /// Target server `JobId`.
    pub job_id: String,
    /// Server machine IPv4/IPv6 address returned in `joinScript`.
    pub machine_address: String,
    /// Server UDP/TCP port returned in `joinScript`.
    pub server_port: u16,
    /// Measured TCP handshake latency in milliseconds (when reachable).
    pub tcp_ping_ms: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct JoinInstanceResponse {
    #[serde(rename = "joinScript", default)]
    join_script: Option<JoinScriptPayload>,
    #[serde(default)]
    message: Option<String>,
}

#[derive(Debug, Deserialize)]
struct JoinScriptPayload {
    #[serde(rename = "MachineAddress", default)]
    machine_address: Option<String>,
    #[serde(rename = "ServerPort", default)]
    server_port: Option<u16>,
}

/// Discovers game server machine IP/port via `gamejoin.roblox.com/v1/join-game-instance`
/// and measures TCP RTT latency.
pub struct ServerRegionPingProbe {
    gamejoin_base_url: String,
    ping_timeout: Duration,
}

impl ServerRegionPingProbe {
    /// Creates a probe targeting `gamejoin_base_url` (default `https://gamejoin.roblox.com`).
    pub fn new(gamejoin_base_url: impl Into<String>, ping_timeout_ms: u64) -> Self {
        Self {
            gamejoin_base_url: gamejoin_base_url.into().trim_end_matches('/').to_owned(),
            ping_timeout: Duration::from_millis(ping_timeout_ms.max(200)),
        }
    }

    /// Queries `join-game-instance` (passing `isTeleport` for sub-places) and measures TCP ping.
    #[allow(clippy::too_many_arguments)]
    pub async fn probe_server<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        place_id: u64,
        job_id: &str,
        is_teleport: bool,
        account_id: Option<Uuid>,
        security_token: SecretString,
    ) -> SamResult<ServerRegionProbeResult> {
        let mut req = PipelineRequest::new(
            Method::POST,
            format!("{}/v1/join-game-instance", self.gamejoin_base_url),
        );
        req.account_id = account_id;
        req.security_token = Some(security_token);
        req.extra_headers
            .push(("User-Agent".to_owned(), "Roblox/WinInet".to_owned()));
        req.json_body = Some(json!({
            "placeId": place_id,
            "isTeleport": is_teleport,
            "gameId": job_id,
            "gameJoinAttemptId": Uuid::new_v4().to_string(),
        }));

        let resp = pipeline.execute(&req).await?;
        if resp.status != 200 {
            return Err(SamError::roblox_api(format!(
                "join-game-instance returned HTTP {}",
                resp.status
            )));
        }

        let parsed: JoinInstanceResponse = serde_json::from_str(&resp.body).map_err(|err| {
            SamError::roblox_api(format!("Failed to parse join-game-instance JSON: {err}"))
        })?;

        let script = parsed.join_script.ok_or_else(|| {
            SamError::roblox_api(
                parsed
                    .message
                    .unwrap_or_else(|| "join-game-instance omitted joinScript".to_owned()),
            )
        })?;
        let address = script
            .machine_address
            .filter(|a| !a.trim().is_empty())
            .ok_or_else(|| SamError::roblox_api("joinScript missing MachineAddress"))?;
        let port = script
            .server_port
            .filter(|&p| p > 0)
            .ok_or_else(|| SamError::roblox_api("joinScript missing valid ServerPort"))?;

        let tcp_ping_ms = measure_tcp_rtt(&address, port, self.ping_timeout).await;
        Ok(ServerRegionProbeResult {
            job_id: job_id.to_owned(),
            machine_address: address,
            server_port: port,
            tcp_ping_ms,
        })
    }
}

async fn measure_tcp_rtt(host: &str, port: u16, timeout: Duration) -> Option<u64> {
    let target = if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    let started = Instant::now();
    match tokio::time::timeout(timeout, TcpStream::connect(&target)).await {
        Ok(Ok(_stream)) => Some(started.elapsed().as_millis() as u64),
        _ => None,
    }
}
