//! Shared vault deduplication and merge helper preserving accurate `login_source` metadata.
//!
//! Ensures re-authenticating an existing vault account via Quick Login, Password, Email OTP,
//! Passkey, Isolated Browser, or Cookie always updates `login_source` to the actual method used
//! while preserving user-managed metadata (`alias`, `group`, `saved_place_id`, `totp_secret`).
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-15): Initial shared account deduplication and merge helper for all login flows.

use sam_core::account::AccountRecord;
use sam_core::error::SamResult;
use sam_core::storage::{AtomicVaultStore, VaultRepository};

/// Deduplicates `incoming` against existing records in `store` by `account_id`, Roblox `user_id`,
/// or case-insensitive `username`, updating `login_source` and fresh session tokens in place.
///
/// When `clear_hba_if_missing` is `true` (e.g. pasting an unbound raw cookie), an existing HBA
/// keypair is cleared if `incoming` has none; otherwise an existing HBA keypair is kept unless
/// `incoming` provides a newer one.
pub async fn dedup_and_merge_account(
    store: &AtomicVaultStore,
    incoming: AccountRecord,
    clear_hba_if_missing: bool,
) -> SamResult<AccountRecord> {
    let existing_opt = if let Some(exact) = store.get(incoming.account_id).await? {
        Some(exact)
    } else {
        let all = store.list().await?;
        all.into_iter().find(|a| {
            (incoming.user_id.is_some() && a.user_id == incoming.user_id)
                || (!incoming.username.is_empty()
                    && a.username.eq_ignore_ascii_case(&incoming.username))
        })
    };

    let Some(mut existing) = existing_opt else {
        return Ok(incoming);
    };

    existing.login_source = incoming.login_source;
    if incoming.security_token.is_some() {
        existing.security_token = incoming.security_token;
    }
    if incoming.hba_private_key_pkcs8.is_some() {
        existing.hba_private_key_pkcs8 = incoming.hba_private_key_pkcs8;
    } else if clear_hba_if_missing {
        existing.hba_private_key_pkcs8 = None;
    }
    if incoming.password.is_some() {
        existing.password = incoming.password;
    }
    if incoming.totp_secret.is_some() {
        existing.totp_secret = incoming.totp_secret;
    }
    existing.merge_companion_cookies(&incoming.companion_cookies);
    if incoming.session_ip_country.is_some() {
        existing.session_ip_country = incoming.session_ip_country;
    }
    if incoming.cookie_updated_utc.is_some() {
        existing.cookie_updated_utc = incoming.cookie_updated_utc;
    }
    existing.status = incoming.status;
    existing.status_detail = incoming.status_detail;
    existing.user_id = incoming.user_id.or(existing.user_id);
    if !incoming.username.is_empty() {
        existing.username = incoming.username;
    }
    if incoming.display_name.is_some() {
        existing.display_name = incoming.display_name;
    }
    if !incoming.group.trim().is_empty() && !incoming.group.eq_ignore_ascii_case("Default") {
        existing.group = incoming.group;
    }
    if !incoming.alias.trim().is_empty() {
        existing.alias = incoming.alias;
    }
    existing.last_used_utc = incoming.last_used_utc.or(existing.last_used_utc);
    existing.last_checked_utc = incoming.last_checked_utc.or(existing.last_checked_utc);
    Ok(existing)
}
