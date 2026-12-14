//! Hardened `axum` loopback-only HTTP API (`127.0.0.1`) with constant-time Bearer auth and CSRF/DNS-rebinding protection.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-13): Initial LocalLoopbackApiServer with 12 automated security verification tests.

use crate::account::AccountRecord;
use crate::error::{SamError, SamResult};
use crate::remote::loopback_config::{LoopbackApiConfig, LoopbackRequestGuard};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio::sync::RwLock;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

/// Redacted account summary returned by `GET /v1/accounts`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoopbackAccountSummary {
    /// Roblox username.
    pub username: String,
    /// Optional user alias.
    pub alias: String,
    /// Current group name.
    pub group: String,
    /// Account description / note.
    pub description: String,
}

/// Request payload for `PATCH /v1/accounts/{username}/description`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateDescriptionRequest {
    /// New account description text.
    pub description: String,
}

/// Request payload for `POST /v1/accounts/{username}/launch`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoopbackLaunchRequest {
    /// Target Roblox PlaceId.
    pub place_id: u64,
    /// Optional JobId.
    pub job_id: Option<String>,
}

/// Shared state backing the loopback HTTP server.
pub struct LoopbackApiState {
    config: LoopbackApiConfig,
    accounts: RwLock<Vec<AccountRecord>>,
    launch_log: RwLock<Vec<(String, u64)>>,
}

impl LoopbackApiState {
    /// Creates a new state container initialized with `accounts`.
    pub fn new(config: LoopbackApiConfig, accounts: Vec<AccountRecord>) -> Self {
        Self {
            config,
            accounts: RwLock::new(accounts),
            launch_log: RwLock::new(Vec::new()),
        }
    }

    /// Returns recorded launch invocations (useful for diagnostics and tests).
    pub async fn recorded_launches(&self) -> Vec<(String, u64)> {
        self.launch_log.read().await.clone()
    }
}

/// Running handle for `LocalLoopbackApiServer` bound strictly to `127.0.0.1`.
pub struct LocalLoopbackApiServer {
    addr: SocketAddr,
    cancel: CancellationToken,
    task: JoinHandle<()>,
}

impl LocalLoopbackApiServer {
    /// Builds the `axum::Router` for `state` (also directly testable in-memory).
    pub fn build_router(state: Arc<LoopbackApiState>) -> Router {
        Router::new()
            .route("/health", get(health_handler))
            .route("/v1/accounts", get(list_accounts_handler))
            .route("/v1/accounts/{username}/description", patch(edit_description_handler))
            .route("/v1/accounts/{username}/launch", post(launch_account_handler))
            .route("/v1/accounts/{username}/cookie", get(get_cookie_handler))
            .with_state(state)
    }

    /// Starts the server strictly on `127.0.0.1:<config.port>`. Fails closed if token is empty.
    pub async fn start(state: Arc<LoopbackApiState>) -> SamResult<Self> {
        if state.config.bearer_token.expose_secret().trim().is_empty() {
            return Err(SamError::remote_unauthorized(
                "LocalLoopbackApiServer refuses to start with an empty Bearer token",
            ));
        }

        let bind_addr = SocketAddr::from((Ipv4Addr::LOCALHOST, state.config.port));
        let listener = TcpListener::bind(bind_addr).await.map_err(|err| {
            SamError::network(format!(
                "Failed binding loopback API on 127.0.0.1:{}: {err}",
                state.config.port
            ))
        })?;
        let addr = listener.local_addr()?;
        let cancel = CancellationToken::new();
        let shutdown = cancel.clone();
        let router = Self::build_router(state);

        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, router)
                .with_graceful_shutdown(async move {
                    shutdown.cancelled().await;
                })
                .await;
        });

        Ok(Self { addr, cancel, task })
    }

    /// Returns the bound `127.0.0.1:<port>` address.
    pub const fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    /// Gracefully shuts down the loopback listener.
    pub async fn shutdown(self) {
        self.cancel.cancel();
        let _ = self.task.await;
    }
}

fn check_security_headers(
    headers: &HeaderMap,
    config: &LoopbackApiConfig,
) -> Result<(), (StatusCode, Json<serde_json::Value>)> {
    let host = headers.get("host").and_then(|v| v.to_str().ok());
    if !LoopbackRequestGuard::is_valid_loopback_host(host) {
        return Err((
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": "Invalid Host header (loopback only)" })),
        ));
    }

    let origin = headers.get("origin").and_then(|v| v.to_str().ok());
    if !LoopbackRequestGuard::is_valid_origin(origin) {
        return Err((
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": "Cross-origin browser requests are forbidden" })),
        ));
    }

    let auth = headers.get("authorization").and_then(|v| v.to_str().ok());
    if !LoopbackRequestGuard::is_authorized_bearer(auth, &config.bearer_token) {
        return Err((
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "error": "Missing or invalid Bearer token" })),
        ));
    }

    Ok(())
}

async fn health_handler() -> Json<serde_json::Value> {
    Json(serde_json::json!({ "status": "ok", "service": "SAM" }))
}

async fn list_accounts_handler(
    State(state): State<Arc<LoopbackApiState>>,
    headers: HeaderMap,
) -> Result<Json<Vec<LoopbackAccountSummary>>, (StatusCode, Json<serde_json::Value>)> {
    check_security_headers(&headers, &state.config)?;
    if !state.config.permissions.allow_get_accounts {
        return Err((
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": "Permission allow_get_accounts is disabled" })),
        ));
    }

    let accounts = state.accounts.read().await;
    let summaries = accounts
        .iter()
        .map(|a| LoopbackAccountSummary {
            username: a.username.clone(),
            alias: a.alias.clone(),
            group: a.group.clone(),
            description: a.description.clone(),
        })
        .collect();
    Ok(Json(summaries))
}

async fn edit_description_handler(
    State(state): State<Arc<LoopbackApiState>>,
    headers: HeaderMap,
    Path(username): Path<String>,
    Json(payload): Json<UpdateDescriptionRequest>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    check_security_headers(&headers, &state.config)?;
    if !state.config.permissions.allow_edit {
        return Err((
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": "Permission allow_edit is disabled" })),
        ));
    }

    let mut accounts = state.accounts.write().await;
    let Some(acc) = accounts
        .iter_mut()
        .find(|a| a.username.eq_ignore_ascii_case(&username))
    else {
        return Err((
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "Account not found" })),
        ));
    };
    acc.description = payload.description;
    Ok(Json(serde_json::json!({ "updated": true, "username": acc.username })))
}

async fn launch_account_handler(
    State(state): State<Arc<LoopbackApiState>>,
    headers: HeaderMap,
    Path(username): Path<String>,
    Json(payload): Json<LoopbackLaunchRequest>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    check_security_headers(&headers, &state.config)?;
    if !state.config.permissions.allow_launch {
        return Err((
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": "Permission allow_launch is disabled" })),
        ));
    }
    if payload.place_id == 0 {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "place_id must be greater than zero" })),
        ));
    }

    let exists = state
        .accounts
        .read()
        .await
        .iter()
        .any(|a| a.username.eq_ignore_ascii_case(&username));
    if !exists {
        return Err((
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "Account not found" })),
        ));
    }
    state
        .launch_log
        .write()
        .await
        .push((username.clone(), payload.place_id));
    Ok(Json(serde_json::json!({ "queued": true, "username": username, "place_id": payload.place_id })))
}

async fn get_cookie_handler(
    State(state): State<Arc<LoopbackApiState>>,
    headers: HeaderMap,
    Path(username): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<serde_json::Value>)> {
    check_security_headers(&headers, &state.config)?;
    if !state.config.permissions.allow_get_cookie {
        return Err((
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": "Permission allow_get_cookie is disabled" })),
        ));
    }

    let accounts = state.accounts.read().await;
    let Some(acc) = accounts
        .iter()
        .find(|a| a.username.eq_ignore_ascii_case(&username))
    else {
        return Err((
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "Account not found" })),
        ));
    };
    let cookie = acc
        .security_token
        .as_ref()
        .map(crate::security::SecretString::expose_secret)
        .unwrap_or("");
    Ok(Json(serde_json::json!({ "username": acc.username, "cookie": cookie })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::AccountLoginSource;
    use crate::security::SecretString;

    #[tokio::test]
    async fn blocks_all_12_security_attack_vectors_and_allows_authorized_requests()
    -> Result<(), Box<dyn std::error::Error>> {
        // 1. Refuse startup with empty token.
        let bad_state = Arc::new(LoopbackApiState::new(
            LoopbackApiConfig::with_token(0, SecretString::new("   ")),
            Vec::new(),
        ));
        assert!(LocalLoopbackApiServer::start(bad_state).await.is_err());

        // Start hardened server with default conservative permissions (`allow_edit/launch/cookie = false`).
        let mut cfg = LoopbackApiConfig::with_token(0, SecretString::new("super-secret-bearer-token"));
        cfg.enabled = true;
        let mut acc = AccountRecord::new("hero", AccountLoginSource::Cookie);
        acc.security_token = Some(SecretString::new("RAW_COOKIE_NEVER_LEAK"));
        let state = Arc::new(LoopbackApiState::new(cfg, vec![acc]));
        let server = LocalLoopbackApiServer::start(Arc::clone(&state)).await?;
        let base = format!("http://{}", server.local_addr());
        let client = reqwest::Client::new();

        // 2. Missing Authorization header -> 401.
        let r2 = client.get(format!("{base}/v1/accounts")).send().await?;
        assert_eq!(r2.status(), 401);

        // 3. Empty Bearer token -> 401.
        let r3 = client
            .get(format!("{base}/v1/accounts"))
            .header("Authorization", "Bearer ")
            .send()
            .await?;
        assert_eq!(r3.status(), 401);

        // 4. Wrong Bearer token -> 401.
        let r4 = client
            .get(format!("{base}/v1/accounts"))
            .header("Authorization", "Bearer wrong-token")
            .send()
            .await?;
        assert_eq!(r4.status(), 401);

        // 5. Query-string password bypass attempt without Bearer header -> 401.
        let r5 = client
            .get(format!("{base}/v1/accounts?Password=super-secret-bearer-token"))
            .send()
            .await?;
        assert_eq!(r5.status(), 401);

        // 6. Cross-origin CSRF attack (`Origin: https://evil.com`) -> 403.
        let r6 = client
            .get(format!("{base}/v1/accounts"))
            .header("Authorization", "Bearer super-secret-bearer-token")
            .header("Origin", "https://evil.com")
            .send()
            .await?;
        assert_eq!(r6.status(), 403);

        // 7. DNS Rebinding attack (`Host: attacker.example:7963`) -> 403.
        let r7 = client
            .get(format!("{base}/v1/accounts"))
            .header("Host", "attacker.example:7963")
            .header("Authorization", "Bearer super-secret-bearer-token")
            .send()
            .await?;
        assert_eq!(r7.status(), 403);

        // 8. Cookie retrieval blocked when `allow_get_cookie == false` -> 403.
        let r8 = client
            .get(format!("{base}/v1/accounts/hero/cookie"))
            .header("Authorization", "Bearer super-secret-bearer-token")
            .send()
            .await?;
        assert_eq!(r8.status(), 403);

        // 9. Edit blocked when `allow_edit == false` -> 403.
        let r9 = client
            .patch(format!("{base}/v1/accounts/hero/description"))
            .header("Authorization", "Bearer super-secret-bearer-token")
            .json(&UpdateDescriptionRequest {
                description: "hacked".to_owned(),
            })
            .send()
            .await?;
        assert_eq!(r9.status(), 403);

        // 10. Launch blocked when `allow_launch == false` -> 403.
        let r10 = client
            .post(format!("{base}/v1/accounts/hero/launch"))
            .header("Authorization", "Bearer super-secret-bearer-token")
            .json(&LoopbackLaunchRequest {
                place_id: 1818,
                job_id: None,
            })
            .send()
            .await?;
        assert_eq!(r10.status(), 403);

        // 11. Valid authorized summary request succeeds and never leaks raw cookie.
        let r11 = client
            .get(format!("{base}/v1/accounts"))
            .header("Authorization", "Bearer super-secret-bearer-token")
            .send()
            .await?;
        assert_eq!(r11.status(), 200);
        let body = r11.text().await?;
        assert!(body.contains("hero"));
        assert!(!body.contains("RAW_COOKIE_NEVER_LEAK"));

        // 12. Empty account list never crashes and returns `[]`.
        state.accounts.write().await.clear();
        let r12 = client
            .get(format!("{base}/v1/accounts"))
            .header("Authorization", "Bearer super-secret-bearer-token")
            .send()
            .await?;
        assert_eq!(r12.status(), 200);
        assert_eq!(r12.text().await?, "[]");

        server.shutdown().await;
        Ok(())
    }
}
