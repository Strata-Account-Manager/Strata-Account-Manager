//! `CreateGamepassTool`: creates a Gamepass on a chosen Experience via Open Cloud multipart upload,
//! supports custom PNG/JPEG icons, optionally activates Private Universes, and runs two-way Creator
//! Hub + Public Store verification to eliminate misleading or Private-404 game passes.
//!
//! @version 1.0.8
//! Changelog:
//! - 1.0.8 (2026-12-15): Add execute_with_options supporting explicit Experience selection, auto_publish flag, optional custom PNG/JPEG icon upload, Creator Hub Origin/Referer headers, and two-way Creator Hub + Public Store verification with explicit Private-Experience 404 warnings.
//! - 1.0.7 (2026-12-14): Delegate Open Cloud DTOs, error formatter, and product-info verification to gamepass_multipart.rs.
//! - 1.0.6 (2026-12-14): Auto-activate Private universes, convert Place ID to Universe ID, parse GamePassConfigV2, and forward InteractiveChallengeRequired.
//! - 1.0.5 (2026-12-14): Mark CreateGamepassTool as single-account only for safe per-creator game pass management.

use crate::account::AccountRecord;
use crate::diagnostics::StructuredAuditLogger;
use crate::error::ErrorCode;
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::{PipelineRequest, RobloxHttpPipeline};
use crate::tools::gamepass_multipart::{
    CreatedGamepassJson, build_gamepass_multipart_with_icon, format_open_cloud_error,
    slugify_gamepass_name,
};
use crate::tools::gamepass_verifier::verify_gamepass_two_way;
use crate::tools::universe_activator::{
    inspect_universe_state, resolve_or_activate_default_universe, resolve_place_to_universe,
    try_activate_universe_public,
};
use crate::tools::{
    CredentialRequirement, ToolCategory, ToolMetadata, ToolOutcome, enforce_credential_requirement,
};
use reqwest::Method;
use serde::Deserialize;
use serde_json::json;

/// Static metadata for `CreateGamepassTool`.
pub const CREATE_GAMEPASS_META: ToolMetadata = ToolMetadata {
    id: "create_gamepass",
    name: "Create Gamepass",
    description: "Selects an account Experience, creates a Gamepass with optional custom icon, sets price, and runs two-way Creator Hub + Public Store verification.",
    category: ToolCategory::CreatorAndEconomy,
    supports_batch: false,
    credential_requirement: CredentialRequirement::RequiresCookie,
};

#[derive(Debug, Deserialize)]
struct AuthUserIdJson {
    id: u64,
}

/// Creates and verifies a priced Roblox Gamepass strictly through [`RobloxHttpPipeline`].
pub struct CreateGamepassTool {
    users_base_url: String,
    apis_base_url: String,
    economy_base_url: String,
    develop_base_url: String,
}

impl CreateGamepassTool {
    /// Creates a new `CreateGamepassTool` targeting `users`, `apis`, and `economy` base URLs.
    pub fn new(
        users_base_url: impl Into<String>,
        apis_base_url: impl Into<String>,
        economy_base_url: impl Into<String>,
    ) -> Self {
        Self {
            users_base_url: users_base_url.into().trim_end_matches('/').to_owned(),
            apis_base_url: apis_base_url.into().trim_end_matches('/').to_owned(),
            economy_base_url: economy_base_url.into().trim_end_matches('/').to_owned(),
            develop_base_url: "https://develop.roblox.com".to_owned(),
        }
    }

    /// Overrides the `develop.roblox.com` base URL used for Universe discovery and activation.
    pub fn with_develop_url(mut self, develop_base_url: impl Into<String>) -> Self {
        self.develop_base_url = develop_base_url.into().trim_end_matches('/').to_owned();
        self
    }

    /// Creates a game pass on `universe_id` using default auto-publish and default icon settings.
    #[allow(clippy::too_many_arguments)]
    pub async fn execute<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        audit_logger: Option<&StructuredAuditLogger>,
        account: &mut AccountRecord,
        universe_id: u64,
        name: &str,
        description: &str,
        price_robux: u64,
    ) -> ToolOutcome {
        self.execute_with_options(
            pipeline,
            audit_logger,
            account,
            universe_id,
            name,
            description,
            price_robux,
            true,
            None,
        )
        .await
    }

    /// Creates a game pass on `universe_id` with explicit `auto_publish` and optional custom icon bytes.
    #[allow(clippy::too_many_arguments)]
    pub async fn execute_with_options<R: RegionLoginGate>(
        &self,
        pipeline: &RobloxHttpPipeline<R>,
        audit_logger: Option<&StructuredAuditLogger>,
        account: &mut AccountRecord,
        universe_id: u64,
        name: &str,
        description: &str,
        price_robux: u64,
        auto_publish: bool,
        custom_icon: Option<(&[u8], &str)>,
    ) -> ToolOutcome {
        if let Err(popup) =
            enforce_credential_requirement(&CREATE_GAMEPASS_META, account, audit_logger)
        {
            return ToolOutcome::WarningPopup(popup);
        }
        let pass_name = if name.trim().is_empty() { "VIP Pass" } else { name.trim() };

        if account.user_id.is_none()
            && let Some(err_outcome) = self.resolve_missing_uid(pipeline, account).await
        {
            return err_outcome;
        }

        let (resolved_universe_id, universe_name, universe_is_public, universe_note) = if universe_id == 0 {
            match resolve_or_activate_default_universe(pipeline, &self.develop_base_url, account, auto_publish).await {
                Some(u) => (u.universe_id, u.name, u.is_public, u.advisory_note),
                None => {
                    return ToolOutcome::Failed {
                        reason: "No Experience found on this account; create an Experience in Roblox Creator Hub or pick one explicitly".to_owned(),
                    };
                }
            }
        } else {
            let uid = resolve_place_to_universe(pipeline, &self.apis_base_url, account, universe_id)
                .await
                .unwrap_or(universe_id);
            let existing = inspect_universe_state(pipeline, &self.develop_base_url, account, uid).await;
            let u_name = existing.as_ref().map(|(n, _)| n.clone());
            let already_pub = existing.as_ref().is_some_and(|(_, p)| *p);
            let (is_pub, note) = if already_pub {
                (true, None)
            } else if auto_publish {
                try_activate_universe_public(pipeline, &self.develop_base_url, account, uid).await
            } else {
                (
                    false,
                    Some(format!(
                        "Experience {uid} is Private — public store URL will return 404 until published"
                    )),
                )
            };
            (uid, u_name, is_pub, note)
        };

        let passes_hub_url = format!(
            "https://create.roblox.com/dashboard/creations/experiences/{resolved_universe_id}/passes"
        );
        let overview_hub_url = format!(
            "https://create.roblox.com/dashboard/creations/experiences/{resolved_universe_id}/overview"
        );
        let (content_type, body_bytes) =
            build_gamepass_multipart_with_icon(pass_name, description, price_robux, true, custom_icon);
        let create_req = build_creator_multipart_req(
            Method::POST,
            format!("{}/game-passes/v1/universes/{resolved_universe_id}/game-passes", self.apis_base_url),
            account,
            &passes_hub_url,
            (content_type, body_bytes),
        );
        let create_resp = match pipeline.execute(&create_req).await {
            Ok(r) if r.status == 200 || r.status == 201 => r,
            Ok(r) => return ToolOutcome::Failed { reason: format_open_cloud_error("Gamepass creation rejected", r.status, &r.body) },
            Err(err) if err.code() == ErrorCode::InteractiveChallengeRequired => {
                return ToolOutcome::InteractiveChallengeRequired { reason: err.message().to_owned(), fallback_url: Some(passes_hub_url) };
            }
            Err(err) => return ToolOutcome::Failed { reason: err.message().to_owned() },
        };

        let created: CreatedGamepassJson = match serde_json::from_str(&create_resp.body) {
            Ok(c) => c,
            Err(err) => return ToolOutcome::Failed { reason: format!("Invalid gamepass creation JSON: {err}") },
        };
        let created_price = created.price.or_else(|| created.price_information.as_ref().and_then(|p| p.default_price_in_robux));
        let mut confirmed_sale = created.is_for_sale == Some(true) && created_price == Some(price_robux);

        if !confirmed_sale {
            let patch_body = build_gamepass_multipart_with_icon(pass_name, description, price_robux, false, None);
            let patch_req = build_creator_multipart_req(
                Method::PATCH,
                format!("{}/game-passes/v1/universes/{resolved_universe_id}/game-passes/{}", self.apis_base_url, created.game_pass_id),
                account,
                &passes_hub_url,
                patch_body,
            );
            match pipeline.execute(&patch_req).await {
                Ok(r) if (200..300).contains(&r.status) => {
                    if let Ok(p) = serde_json::from_str::<CreatedGamepassJson>(&r.body) {
                        let p_price = p.price.or_else(|| p.price_information.as_ref().and_then(|pi| pi.default_price_in_robux));
                        confirmed_sale = p.is_for_sale == Some(true) && p_price == Some(price_robux);
                    }
                }
                Ok(r) => return ToolOutcome::Failed { reason: format_open_cloud_error(&format!("Gamepass {} created, but enabling sale PATCH failed", created.game_pass_id), r.status, &r.body) },
                Err(err) if err.code() == ErrorCode::InteractiveChallengeRequired => {
                    return ToolOutcome::InteractiveChallengeRequired { reason: err.message().to_owned(), fallback_url: Some(passes_hub_url) };
                }
                Err(err) => return ToolOutcome::Failed { reason: err.message().to_owned() },
            }
        }

        let report = match verify_gamepass_two_way(
            pipeline,
            &self.apis_base_url,
            &self.economy_base_url,
            account,
            resolved_universe_id,
            created.game_pass_id,
            price_robux,
            confirmed_sale,
            universe_is_public,
        )
        .await
        {
            Ok(rep) => rep,
            Err(reason) => return ToolOutcome::Failed { reason },
        };

        let slug = slugify_gamepass_name(created.name.as_deref().unwrap_or(pass_name));
        let public_url = format!("https://www.roblox.com/game-pass/{}/{slug}", created.game_pass_id);
        let exp_label = universe_name.unwrap_or_else(|| format!("Universe {resolved_universe_id}"));
        let warning_text = report.advisory.or(universe_note);
        let suffix = warning_text.as_deref().map(|n| format!(" | Warning: {n}")).unwrap_or_default();

        ToolOutcome::Success {
            summary: format!("Created game pass {} ({price_robux} R$) on '{exp_label}' (Universe {resolved_universe_id}) -> {public_url}{suffix}", created.game_pass_id),
            data: Some(json!({
                "game_pass_id": created.game_pass_id, "universe_id": resolved_universe_id,
                "universe_name": exp_label, "universe_is_public": universe_is_public,
                "creator_verified": report.creator_verified, "public_verified": report.public_verified,
                "price_robux": price_robux, "is_for_sale": true, "url": public_url,
                "creator_hub_url": passes_hub_url, "experience_overview_url": overview_hub_url,
                "public_url_warning": warning_text, "clipboard_text": public_url,
            })),
        }
    }

    async fn resolve_missing_uid<R: RegionLoginGate>(&self, pipeline: &RobloxHttpPipeline<R>, account: &mut AccountRecord) -> Option<ToolOutcome> {
        let mut whoami = PipelineRequest::new(Method::GET, format!("{}/v1/users/authenticated", self.users_base_url));
        whoami.account_id = Some(account.account_id);
        whoami.security_token = account.security_token.clone();
        match pipeline.execute(&whoami).await {
            Ok(resp) if resp.status == 200 => {
                if let Ok(parsed) = serde_json::from_str::<AuthUserIdJson>(&resp.body) { account.user_id = Some(parsed.id); }
                None
            }
            Ok(resp) => Some(ToolOutcome::Failed { reason: format!("Failed to resolve user_id (HTTP {})", resp.status) }),
            Err(err) => Some(ToolOutcome::Failed { reason: err.message().to_owned() }),
        }
    }
}

fn build_creator_multipart_req(
    method: Method,
    url: String,
    account: &AccountRecord,
    referer: &str,
    raw_body: (String, Vec<u8>),
) -> PipelineRequest {
    let mut req = PipelineRequest::new(method, url);
    req.account_id = Some(account.account_id);
    req.user_id = account.user_id;
    req.security_token = account.security_token.clone();
    req.totp_secret = account.totp_secret.clone();
    req.extra_headers.push(("Origin".to_owned(), "https://create.roblox.com".to_owned()));
    req.extra_headers.push(("Referer".to_owned(), referer.to_owned()));
    req.raw_body = Some(raw_body);
    req
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::AccountLoginSource;
    use crate::proxy::{ProxyAssignmentResolver, ProxyRoutingPolicy, ReqwestTransportFactory};
    use crate::region::{
        ContinueAnywayOnceToken, GeoIpObservation, LoginTouchpoint, ProbeTransport, RegionVerdict,
    };
    use crate::security::SecretString;
    use std::sync::Arc;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    struct AllowAll;
    impl RegionLoginGate for AllowAll {
        async fn evaluate_before_login(
            &self,
            _t: LoginTouchpoint,
            _tr: &ProbeTransport,
            _ov: Option<&ContinueAnywayOnceToken>,
        ) -> crate::error::SamResult<RegionVerdict> {
            Ok(RegionVerdict::Allowed {
                observation: GeoIpObservation {
                    exit_ip: "128.199.1.1".to_owned(),
                    country_code: "SG".to_owned(),
                    country_name: None,
                    provider: "mock".to_owned(),
                },
                used_one_time_override: false,
            })
        }
    }

    #[tokio::test]
    async fn rejects_false_success_when_patch_fails_or_product_stays_off_sale()
    -> Result<(), Box<dyn std::error::Error>> {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/users/authenticated"))
            .respond_with(ResponseTemplate::new(200).set_body_string(r#"{"id":404}"#))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/game-passes/v1/universes/700/game-passes"))
            .respond_with(ResponseTemplate::new(200).set_body_string(r#"{"gamePassId":8888}"#))
            .mount(&server)
            .await;
        Mock::given(method("PATCH"))
            .and(path("/game-passes/v1/universes/700/game-passes/8888"))
            .respond_with(ResponseTemplate::new(200).set_body_string("{}"))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/game-passes/v1/game-passes/8888/product-info"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_string(r#"{"IsForSale":false,"PriceInRobux":null}"#),
            )
            .mount(&server)
            .await;

        let pipeline = RobloxHttpPipeline::new(
            Arc::new(ProxyAssignmentResolver::new(
                ProxyRoutingPolicy::AllowDirectFallback,
            )),
            Arc::new(ReqwestTransportFactory::new(5_000)),
            Arc::new(AllowAll),
            server.uri(),
            server.uri(),
        );
        let mut acc = AccountRecord::new("cookie_creator", AccountLoginSource::Cookie);
        acc.security_token = Some(SecretString::new("cookie-gp"));

        let tool = CreateGamepassTool::new(server.uri(), server.uri(), server.uri())
            .with_develop_url(server.uri());
        let outcome = tool
            .execute(&pipeline, None, &mut acc, 700, "VIP Pass", "Test", 100)
            .await;
        assert_eq!(acc.user_id, Some(404));
        assert!(!outcome.is_success());
        Ok(())
    }
}
