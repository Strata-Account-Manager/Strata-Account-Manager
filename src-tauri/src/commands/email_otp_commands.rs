//! Typed Tauri commands for passwordless Roblox Email One-Time Code authentication.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-15): Initial auth_send_email_otp and auth_verify_email_otp commands backed by EmailOtpLoginService and shared vault deduplication.

use crate::commands::account_upsert_dedup::dedup_and_merge_account;
use crate::commands::auth_login_commands::DirectSignInResultDto;
use crate::commands::sync_runtime::trigger_sync_signal;
use crate::commands::vault_dto::AccountViewDto;
use crate::state::{SamAppState, SamCommandResponse};
use sam_core::account::{AccountHealthStatus, AccountLoginSource, AccountRecord};
use sam_core::diagnostics::AuditLevel;
use sam_core::error::SamError;
use sam_core::region::{ContinueAnywayOnceToken, ProbeTransport};
use sam_core::roblox_api::auth::{EmailOtpChallenge, EmailOtpLoginService};
use sam_core::storage::VaultRepository;
use tauri::{AppHandle, Emitter, State};
use uuid::Uuid;

async fn otp_service(state: &SamAppState) -> EmailOtpLoginService {
    let cfg = state.config.read().await;
    let apis = cfg
        .get_str("roblox.apis_base_url")
        .unwrap_or("https://apis.roblox.com")
        .to_owned();
    let auth = cfg
        .get_str("roblox.auth_base_url")
        .unwrap_or("https://auth.roblox.com")
        .to_owned();
    let users = cfg
        .get_str("roblox.users_base_url")
        .unwrap_or("https://users.roblox.com")
        .to_owned();
    EmailOtpLoginService::new(apis, auth, users)
}

/// Dispatches a 6-digit passwordless login code to `email` via Roblox's OTP service.
#[tauri::command]
pub async fn auth_send_email_otp(
    state: State<'_, SamAppState>,
    email: String,
    override_token_id: Option<Uuid>,
) -> Result<SamCommandResponse<EmailOtpChallenge>, ()> {
    let svc = otp_service(&state).await;
    let token = override_token_id.map(|token_id| ContinueAnywayOnceToken { token_id });
    match svc.send_code(&state.pipeline, &email, token).await {
        Ok(challenge) => {
            *state.pending_email_otp.write().await = Some(challenge.clone());
            state
                .record_audit(
                    AuditLevel::Info,
                    "auth",
                    "Dispatched Roblox Email One-Time Code challenge",
                )
                .await;
            Ok(SamCommandResponse::success(challenge))
        }
        Err(err) => Ok(SamCommandResponse::failure(err)),
    }
}

/// Validates the user-entered one-time code, exchanges it for an HBA-bound session, and saves to vault.
#[tauri::command]
pub async fn auth_verify_email_otp(
    app: AppHandle,
    state: State<'_, SamAppState>,
    code: String,
    group: Option<String>,
    override_token_id: Option<Uuid>,
) -> Result<SamCommandResponse<DirectSignInResultDto>, ()> {
    let store = match state.require_vault().await {
        Ok(s) => s,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    let Some(challenge) = state.pending_email_otp.read().await.clone() else {
        return Ok(SamCommandResponse::failure(SamError::invalid_input(
            "No active Email OTP challenge. Request a fresh one-time code first.",
        )));
    };

    let svc = otp_service(&state).await;
    let mut rec = AccountRecord::new(String::new(), AccountLoginSource::EmailOneTimeCode);
    if let Some(grp) = group.filter(|g| !g.trim().is_empty()) {
        rec.group = grp.trim().to_owned();
    }
    let token = override_token_id.map(|token_id| ContinueAnywayOnceToken { token_id });

    let report = match svc
        .verify_and_login(&state.pipeline, &challenge, &code, &mut rec, token)
        .await
    {
        Ok(rep) => rep,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };

    *state.pending_email_otp.write().await = None;
    if rec.status == AccountHealthStatus::Valid {
        rec.session_ip_country = state
            .vietnam_guard
            .current_country_code(&ProbeTransport::Direct)
            .await;
    }

    rec = match dedup_and_merge_account(&store, rec, false).await {
        Ok(merged) => merged,
        Err(err) => return Ok(SamCommandResponse::failure(err)),
    };
    state.pipeline.session_hooks().register_account(&rec);

    let dto = AccountViewDto::from(&rec);
    if let Err(err) = store.upsert_atomic(rec).await {
        return Ok(SamCommandResponse::failure(err));
    }

    let _ = app.emit("sam://vault-updated", ());
    trigger_sync_signal(app, &state, "email_otp_login");
    state
        .record_audit(
            AuditLevel::Info,
            "auth",
            &format!("Email One-Time Code sign-in succeeded for @{}", dto.username),
        )
        .await;
    Ok(SamCommandResponse::success(DirectSignInResultDto {
        account: dto,
        detail: report.detail,
    }))
}
