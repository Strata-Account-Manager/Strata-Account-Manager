//! `CreateGamepassTool`: creates a Gamepass via multipart upload and verifies `isForSale` & price.
//!
//! Automatically resolves missing `user_id` for cookie-only accounts, uploads via `RobloxHttpPipeline`,
//! patches sale pricing, and re-reads `game-pass-product-info` to verify real on-sale state.
//!
//! @version 1.0.5
//! Changelog:
//! - 1.0.5 (2026-12-14): Mark CreateGamepassTool as single-account only for safe per-creator game pass management.
//! - 1.0.4 (2026-12-14): Compact HTTP error branches to stay strictly under 300 lines.
//! - 1.0.3 (2026-12-14): Move auto-universe resolution helper to gamepass_multipart.rs to stay strictly under 300 lines.
//! - 1.0.2 (2026-12-14): Delegate multipart payload builder and slugifier to gamepass_multipart.rs.
//! - 1.0.1 (2026-12-14): Migrate PATCH/product-info to live Open Cloud routes, include price+icon in initial multipart POST, auto-resolve universe when 0, and return slugged public URL.
//! - 1.0.0 (2026-12-13): Initial CreateGamepassTool with auto user_id resolution, RFC 7578 multipart, and post-PATCH verification.

use crate::account::AccountRecord;
use crate::diagnostics::StructuredAuditLogger;
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::{PipelineRequest, RobloxHttpPipeline};
use crate::tools::gamepass_multipart::{
    build_gamepass_multipart, resolve_default_universe, slugify_gamepass_name,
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
    description: "Creates a game pass on the account's universe, sets its price, and verifies it is live for sale.",
    category: ToolCategory::CreatorAndEconomy,
    supports_batch: false,
    credential_requirement: CredentialRequirement::RequiresCookie,
};

#[derive(Debug, Deserialize)]
struct AuthUserIdJson {
    id: u64,
}

#[derive(Debug, Deserialize)]
struct CreatedGamepassJson {
    #[serde(rename = "gamePassId", alias = "id")]
    game_pass_id: u64,
}

#[derive(Debug, Deserialize)]
struct GamepassProductInfoJson {
    #[serde(rename = "IsForSale", alias = "isForSale", default)]
    is_for_sale: bool,
    #[serde(rename = "PriceInRobux", alias = "priceInRobux", default)]
    price_in_robux: Option<u64>,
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

    /// Overrides the `develop.roblox.com` base URL used when auto-resolving `universe_id == 0`.
    pub fn with_develop_url(mut self, develop_base_url: impl Into<String>) -> Self {
        self.develop_base_url = develop_base_url.into().trim_end_matches('/').to_owned();
        self
    }

    /// Creates a game pass on `universe_id`, configures `price_robux`, and verifies live sale status.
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
        if let Err(popup) =
            enforce_credential_requirement(&CREATE_GAMEPASS_META, account, audit_logger)
        {
            return ToolOutcome::WarningPopup(popup);
        }

        // Automatically resolve missing user_id for cookie-only accounts.
        if account.user_id.is_none() {
            let mut whoami = PipelineRequest::new(
                Method::GET,
                format!("{}/v1/users/authenticated", self.users_base_url),
            );
            whoami.account_id = Some(account.account_id);
            whoami.security_token = account.security_token.clone();
            match pipeline.execute(&whoami).await {
                Ok(resp) if resp.status == 200 => {
                    if let Ok(parsed) = serde_json::from_str::<AuthUserIdJson>(&resp.body) {
                        account.user_id = Some(parsed.id);
                    }
                }
                Ok(resp) => {
                    return ToolOutcome::Failed {
                        reason: format!("Failed to resolve user_id (HTTP {})", resp.status),
                    };
                }
                Err(err) => {
                    return ToolOutcome::Failed {
                        reason: err.message().to_owned(),
                    };
                }
            }
        }

        let (resolved_universe_id, is_private_universe) = if universe_id == 0 {
            match resolve_default_universe(pipeline, &self.develop_base_url, account).await {
                Some(pair) => pair,
                None => {
                    return ToolOutcome::Failed {
                        reason: "No creator Universe found on this account; enter a Universe ID explicitly".to_owned(),
                    };
                }
            }
        } else {
            (universe_id, false)
        };

        // Step 1: Upload RFC 7578 multipart form-data via RobloxHttpPipeline.
        let (content_type, body_bytes) =
            build_gamepass_multipart(name, description, price_robux, true);
        let mut create_req = PipelineRequest::new(
            Method::POST,
            format!(
                "{}/game-passes/v1/universes/{resolved_universe_id}/game-passes",
                self.apis_base_url
            ),
        );
        create_req.account_id = Some(account.account_id);
        create_req.user_id = account.user_id;
        create_req.security_token = account.security_token.clone();
        create_req.totp_secret = account.totp_secret.clone();
        create_req.raw_body = Some((content_type, body_bytes));

        let create_resp = match pipeline.execute(&create_req).await {
            Ok(r) if r.status == 200 || r.status == 201 => r,
            Ok(r) => return ToolOutcome::Failed { reason: format!("Gamepass creation rejected with HTTP {}", r.status) },
            Err(err) => return ToolOutcome::Failed { reason: err.message().to_owned() },
        };
        let created: CreatedGamepassJson = match serde_json::from_str(&create_resp.body) {
            Ok(c) => c,
            Err(err) => return ToolOutcome::Failed { reason: format!("Invalid gamepass creation JSON: {err}") },
        };

        // Step 2: PATCH live Open Cloud route to guarantee sale status and price.
        let (patch_ct, patch_bytes) = build_gamepass_multipart(name, description, price_robux, false);
        let mut patch_req = PipelineRequest::new(
            Method::PATCH,
            format!("{}/game-passes/v1/universes/{resolved_universe_id}/game-passes/{}", self.apis_base_url, created.game_pass_id),
        );
        patch_req.account_id = Some(account.account_id);
        patch_req.user_id = account.user_id;
        patch_req.security_token = account.security_token.clone();
        patch_req.totp_secret = account.totp_secret.clone();
        patch_req.raw_body = Some((patch_ct, patch_bytes));

        let patch_resp = match pipeline.execute(&patch_req).await {
            Ok(r) => r,
            Err(err) => return ToolOutcome::Failed { reason: err.message().to_owned() },
        };
        if !(200..300).contains(&patch_resp.status) {
            return ToolOutcome::Failed {
                reason: format!("Gamepass {} created, but enabling sale PATCH failed with HTTP {}", created.game_pass_id, patch_resp.status),
            };
        }

        // Step 3: Verify via live apis/game-passes product-info (with legacy economy fallback).
        let mut verify_req = PipelineRequest::new(
            Method::GET,
            format!("{}/game-passes/v1/game-passes/{}/product-info", self.apis_base_url, created.game_pass_id),
        );
        verify_req.account_id = Some(account.account_id);
        verify_req.security_token = account.security_token.clone();

        let verify_resp = match pipeline.execute(&verify_req).await {
            Ok(r) if r.status == 200 => r,
            Ok(_) => {
                let mut fb = PipelineRequest::new(
                    Method::GET,
                    format!("{}/v1/game-pass/{}/game-pass-product-info", self.economy_base_url, created.game_pass_id),
                );
                fb.account_id = Some(account.account_id);
                fb.security_token = account.security_token.clone();
                match pipeline.execute(&fb).await {
                    Ok(r) if r.status == 200 => r,
                    Ok(r) => return ToolOutcome::Failed { reason: format!("Gamepass {} sale verification failed (HTTP {})", created.game_pass_id, r.status) },
                    Err(err) => return ToolOutcome::Failed { reason: err.message().to_owned() },
                }
            }
            Err(err) => return ToolOutcome::Failed { reason: err.message().to_owned() },
        };

        let info: GamepassProductInfoJson = match serde_json::from_str(&verify_resp.body) {
            Ok(i) => i,
            Err(err) => return ToolOutcome::Failed { reason: format!("Invalid gamepass product-info JSON: {err}") },
        };

        if !info.is_for_sale || info.price_in_robux != Some(price_robux) {
            return ToolOutcome::Failed {
                reason: format!(
                    "Gamepass {} verification mismatch: expected on-sale at {} Robux, observed isForSale={} price={:?}",
                    created.game_pass_id, price_robux, info.is_for_sale, info.price_in_robux
                ),
            };
        }

        let url_slug = slugify_gamepass_name(name);
        let public_url = format!(
            "https://www.roblox.com/game-pass/{}/{url_slug}",
            created.game_pass_id
        );
        let note = if is_private_universe {
            " (Warning: Universe is Private; publish experience so public links do not 404)"
        } else {
            ""
        };

        ToolOutcome::Success {
            summary: format!(
                "Created game pass {} ({price_robux} R$) -> {public_url}{note}",
                created.game_pass_id
            ),
            data: Some(json!({
                "game_pass_id": created.game_pass_id,
                "universe_id": resolved_universe_id,
                "price_robux": price_robux,
                "is_for_sale": true,
                "url": public_url,
                "clipboard_text": public_url,
            })),
        }
    }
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
        // Product-info reports IsForSale=false -> MUST fail honestly!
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

        let tool = CreateGamepassTool::new(server.uri(), server.uri(), server.uri());
        let outcome = tool
            .execute(&pipeline, None, &mut acc, 700, "VIP Pass", "Test", 100)
            .await;
        assert_eq!(acc.user_id, Some(404));
        assert!(!outcome.is_success());
        Ok(())
    }
}
