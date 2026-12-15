//! Vietnam region login guard with English advisory and single-use override tokens.
//!
//! @version 1.0.5
//! Changelog:
//! - 1.0.5 (2026-12-15): Add EmailOtpLogin touchpoint, live re-probe cached VN detections before warning, surface provider & system-proxy connection mode on VietnamLoginAdvisory, and expose system-proxy toggle hook.
//! - 1.0.4 (2026-12-15): Pass force_refresh=false to GeoIpProber::probe inside current_country_code.
//! - 1.0.3 (2026-12-15): Add current_country_code helper for non-blocking session IP tagging and raw-cookie VPN-Jump Guard.
//! - 1.0.2 (2026-12-14): Add issue_continue_anyway_batch supporting N-use single-batch overrides while preserving strict single-use behavior for single logins.
//! - 1.0.1 (2026-12-13): Remove internal task, contract, and rule tags from doc comments.
//! - 1.0.0 (2026-12-13): Initial VietnamLoginGuard and RegionLoginGate contract.

use crate::error::{SamError, SamResult};
use crate::region::{GeoIpObservation, GeoIpProber, ProbeTransport};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex};
use uuid::Uuid;

/// Canonical English modal title shown when a Vietnam exit IP is detected.
pub const VIETNAM_WARNING_TITLE: &str = "Vietnam Network Region Detected";

/// Canonical English advisory body shown when a Vietnam exit IP is detected.
pub const VIETNAM_WARNING_BODY: &str = "Your current connection IP is located in Vietnam (VN). Direct connections to roblox.com from this region currently experience routing errors, login blocks, or security warnings. Please enable a VPN or assign a non-Vietnam proxy before signing in to ensure login succeeds.";

/// All seven login touchpoints evaluated by [`RegionLoginGate`] before signing in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoginTouchpoint {
    /// Interactive isolated WebView or external browser login window.
    BrowserInteractiveLogin,
    /// Raw `.ROBLOSECURITY` cookie login, import, or validation.
    CookieImportOrValidate,
    /// Direct username/email/phone + password authentication API call.
    PasswordLogin,
    /// Passwordless Email One-Time Code authentication flow.
    EmailOtpLogin,
    /// Inbound Quick Login QR/code exchange.
    QuickLoginInbound,
    /// Outbound Quick Login `enterCode` / `validateCode` confirmation.
    QuickLoginOutbound,
    /// Batch interactive verification queue.
    VerifyAccountsQueue,
    /// Manual or startup >20-day automatic cookie refresh.
    ManualOrStartupCookieRefresh,
}

/// Single-use confirmation token minted when the user clicks `Continue Anyway` once.
///
/// Consuming this token allows ONLY the single in-progress login click and NEVER disables
/// the warning for any subsequent login click.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContinueAnywayOnceToken {
    /// Unique opaque one-time grant ID.
    pub token_id: Uuid,
}

/// Structured English warning payload surfaced to the UI modal when Exit IP is in Vietnam (`VN`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VietnamLoginAdvisory {
    /// Canonical English modal title.
    pub title: String,
    /// Canonical English modal body text.
    pub body: String,
    /// Login touchpoint that triggered this check.
    pub touchpoint: LoginTouchpoint,
    /// Secret-free connection mode label (`Direct` or `Proxy (<name>)`).
    pub connection_mode: String,
    /// Observed ISO country code (`"VN"`).
    pub country_code: String,
    /// Human-readable country display label (`"Vietnam (VN)"`).
    pub detected_country_label: String,
    /// Observed exit IP address.
    pub exit_ip: String,
    /// Masked exit IP string suitable for default display.
    pub masked_exit_ip: String,
    /// Geo-IP provider endpoint that reported the detected region.
    #[serde(default)]
    pub provider: String,
}

/// Outcome returned by [`RegionLoginGate::evaluate_before_login`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "verdict", rename_all = "snake_case")]
pub enum RegionVerdict {
    /// Connection exited outside Vietnam or consumed a valid single-use `ContinueAnywayOnce` token.
    Allowed {
        /// Geo-IP observation justifying the decision.
        observation: GeoIpObservation,
        /// True when allowed exclusively because a single-use override token was consumed.
        used_one_time_override: bool,
    },
    /// Exit IP belongs to Vietnam (`VN`) and requires user action before signing in.
    VietnamWarning(VietnamLoginAdvisory),
}

/// Region login gate contract evaluated prior to authentication flows.
pub trait RegionLoginGate: Send + Sync {
    /// Evaluates the active connection's exit country before proceeding with `touchpoint`.
    fn evaluate_before_login(
        &self,
        touchpoint: LoginTouchpoint,
        transport: &ProbeTransport,
        one_time_override: Option<&ContinueAnywayOnceToken>,
    ) -> impl Future<Output = SamResult<RegionVerdict>> + Send;
}

struct OverrideGrant {
    touchpoint: LoginTouchpoint,
    transport_fingerprint: String,
    remaining_uses: usize,
}

/// Enforces the mandatory Vietnam region login advisory across all 7 login touchpoints.
pub struct VietnamLoginGuard {
    prober: Arc<GeoIpProber>,
    enabled: bool,
    pending_overrides: Mutex<HashMap<Uuid, OverrideGrant>>,
}

impl VietnamLoginGuard {
    /// Creates a new guard backed by `prober`.
    pub fn new(prober: Arc<GeoIpProber>, enabled: bool) -> Self {
        Self {
            prober,
            enabled,
            pending_overrides: Mutex::new(HashMap::new()),
        }
    }

    /// Updates whether Direct Geo-IP checks respect OS/environment system proxies.
    pub fn set_respect_system_proxy(&self, enabled: bool) {
        self.prober.set_respect_system_proxy(enabled);
    }

    /// Clears all cached Geo-IP entries across transports.
    pub fn invalidate_all(&self) {
        self.prober.invalidate_all();
    }

    /// Returns the cached or probed two-letter ISO country code for `transport` without blocking login.
    pub async fn current_country_code(&self, transport: &ProbeTransport) -> Option<String> {
        self.prober
            .probe(transport, false)
            .await
            .ok()
            .map(|obs| obs.country_code)
    }

    /// Mints a single-use `ContinueAnywayOnce` token bound to `(touchpoint, transport)`.
    pub fn issue_continue_anyway_once(
        &self,
        touchpoint: LoginTouchpoint,
        transport: &ProbeTransport,
    ) -> SamResult<ContinueAnywayOnceToken> {
        self.issue_continue_anyway_batch(touchpoint, transport, 1)
    }

    /// Mints a strictly bounded `ContinueAnywayOnce` token covering `max_uses` accounts in ONE batch
    /// run (clamped `1..=200`), never disabling future warnings once exhausted.
    pub fn issue_continue_anyway_batch(
        &self,
        touchpoint: LoginTouchpoint,
        transport: &ProbeTransport,
        max_uses: usize,
    ) -> SamResult<ContinueAnywayOnceToken> {
        let token_id = Uuid::new_v4();
        let mut guard = self
            .pending_overrides
            .lock()
            .map_err(|_| SamError::internal("VietnamLoginGuard override mutex was poisoned"))?;
        guard.insert(
            token_id,
            OverrideGrant {
                touchpoint,
                transport_fingerprint: transport.cache_fingerprint(),
                remaining_uses: max_uses.clamp(1, 200),
            },
        );
        Ok(ContinueAnywayOnceToken { token_id })
    }

    /// Forces a fresh Geo-IP check by evicting cache for `transport` (wired to `Re-check Connection`).
    pub async fn recheck_connection(
        &self,
        touchpoint: LoginTouchpoint,
        transport: &ProbeTransport,
    ) -> SamResult<RegionVerdict> {
        self.prober.invalidate_transport(transport);
        self.evaluate_internal(touchpoint, transport, None, true).await
    }

    async fn evaluate_internal(
        &self,
        touchpoint: LoginTouchpoint,
        transport: &ProbeTransport,
        one_time_override: Option<&ContinueAnywayOnceToken>,
        force_refresh: bool,
    ) -> SamResult<RegionVerdict> {
        let mut observation = self.prober.probe(transport, force_refresh).await?;

        // Never block a user solely on a cached pre-VPN VN observation: always perform a live re-probe.
        if self.enabled && !force_refresh && observation.country_code.eq_ignore_ascii_case("VN") {
            observation = self.prober.probe(transport, true).await?;
        }

        if !self.enabled || !observation.country_code.eq_ignore_ascii_case("VN") {
            return Ok(RegionVerdict::Allowed {
                observation,
                used_one_time_override: false,
            });
        }

        if let Some(token) = one_time_override
            && self.consume_override(token, touchpoint, &transport.cache_fingerprint())?
        {
            return Ok(RegionVerdict::Allowed {
                observation,
                used_one_time_override: true,
            });
        }

        Ok(RegionVerdict::VietnamWarning(VietnamLoginAdvisory {
            title: VIETNAM_WARNING_TITLE.to_owned(),
            body: VIETNAM_WARNING_BODY.to_owned(),
            touchpoint,
            connection_mode: self.prober.display_mode_for(transport),
            country_code: "VN".to_owned(),
            detected_country_label: "Vietnam (VN)".to_owned(),
            masked_exit_ip: mask_ip(&observation.exit_ip),
            exit_ip: observation.exit_ip,
            provider: observation.provider,
        }))
    }

    fn consume_override(
        &self,
        token: &ContinueAnywayOnceToken,
        touchpoint: LoginTouchpoint,
        transport_fingerprint: &str,
    ) -> SamResult<bool> {
        let mut guard = self
            .pending_overrides
            .lock()
            .map_err(|_| SamError::internal("VietnamLoginGuard override mutex was poisoned"))?;
        let mut remove = false;
        let matched = if let Some(grant) = guard.get_mut(&token.token_id) {
            if grant.touchpoint == touchpoint
                && grant.transport_fingerprint == transport_fingerprint
                && grant.remaining_uses > 0
            {
                grant.remaining_uses -= 1;
                if grant.remaining_uses == 0 {
                    remove = true;
                }
                true
            } else {
                false
            }
        } else {
            false
        };
        if remove {
            guard.remove(&token.token_id);
        }
        Ok(matched)
    }
}

impl RegionLoginGate for VietnamLoginGuard {
    async fn evaluate_before_login(
        &self,
        touchpoint: LoginTouchpoint,
        transport: &ProbeTransport,
        one_time_override: Option<&ContinueAnywayOnceToken>,
    ) -> SamResult<RegionVerdict> {
        self.evaluate_internal(touchpoint, transport, one_time_override, false)
            .await
    }
}

fn mask_ip(ip: &str) -> String {
    let parts: Vec<&str> = ip.split('.').collect();
    if parts.len() == 4 {
        return format!("{}.{}.*.*", parts[0], parts[1]);
    }
    if ip.contains(':') {
        let prefix: String = ip.chars().take(9).collect();
        return format!("{prefix}::****");
    }
    "hidden".to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::method;
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[tokio::test]
    async fn blocks_vn_allows_single_continue_once_and_warns_again_next_time()
    -> Result<(), Box<dyn std::error::Error>> {
        let vn_server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_string(
                r#"{"success":true,"ip":"14.161.22.99","country_code":"VN","country":"Vietnam"}"#,
            ))
            .mount(&vn_server)
            .await;

        let prober = Arc::new(GeoIpProber::new(vn_server.uri(), vn_server.uri(), 1_000, 300));
        let guard = VietnamLoginGuard::new(prober, true);
        let direct = ProbeTransport::Direct;

        // 1st click: blocked with exact canonical English warning.
        let first = guard
            .evaluate_before_login(LoginTouchpoint::BrowserInteractiveLogin, &direct, None)
            .await?;
        match first {
            RegionVerdict::VietnamWarning(advisory) => {
                assert_eq!(advisory.title, VIETNAM_WARNING_TITLE);
                assert_eq!(advisory.body, VIETNAM_WARNING_BODY);
                assert_eq!(advisory.masked_exit_ip, "14.161.*.*");
                assert_eq!(advisory.connection_mode, "Direct");
            }
            other => panic!("Expected VietnamWarning, got {other:?}"),
        }

        // User clicks "Continue Anyway" -> single-use token allows ONLY this click.
        let token = guard.issue_continue_anyway_once(LoginTouchpoint::BrowserInteractiveLogin, &direct)?;
        let allowed_once = guard
            .evaluate_before_login(LoginTouchpoint::BrowserInteractiveLogin, &direct, Some(&token))
            .await?;
        assert!(matches!(
            allowed_once,
            RegionVerdict::Allowed {
                used_one_time_override: true,
                ..
            }
        ));

        // Reusing the same token OR clicking login a 2nd time MUST show the warning again!
        let reused = guard
            .evaluate_before_login(LoginTouchpoint::BrowserInteractiveLogin, &direct, Some(&token))
            .await?;
        assert!(matches!(reused, RegionVerdict::VietnamWarning(_)));

        let second_click = guard
            .evaluate_before_login(LoginTouchpoint::PasswordLogin, &direct, None)
            .await?;
        assert!(matches!(second_click, RegionVerdict::VietnamWarning(_)));

        // Switching to a non-VN exit IP (SG) automatically passes without warning.
        let sg_server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_string(
                r#"{"success":true,"ip":"128.199.10.5","country_code":"SG","country":"Singapore"}"#,
            ))
            .mount(&sg_server)
            .await;
        let sg_prober = Arc::new(GeoIpProber::new(sg_server.uri(), sg_server.uri(), 1_000, 300));
        let sg_guard = VietnamLoginGuard::new(sg_prober, true);
        let sg_verdict = sg_guard
            .evaluate_before_login(LoginTouchpoint::CookieImportOrValidate, &direct, None)
            .await?;
        assert!(matches!(
            sg_verdict,
            RegionVerdict::Allowed {
                used_one_time_override: false,
                ..
            }
        ));
        Ok(())
    }
}
