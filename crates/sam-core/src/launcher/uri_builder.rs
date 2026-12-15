//! Constructs RFC-encoded `roblox-player:` launch URIs for all supported join modes.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-15): Handle LaunchTarget::ShareLinkFallback cleanly alongside UniversalDeepLinkBuilder.
//! - 1.0.0 (2026-12-13): Initial RobloxLaunchUriBuilder supporting Place, Job, PrivateServer, FollowUser, and AppHome modes.

use crate::error::{SamError, SamResult};
use crate::launcher::runtime_contract::{LaunchRequest, LaunchTarget};
use crate::security::SecretString;
use chrono::Utc;
use url::form_urlencoded;

/// Built launch URI paired with a ticket-redacted diagnostic preview.
#[derive(Debug, Clone)]
pub struct BuiltLaunchUri {
    /// Complete executable URI containing the single-use `gameinfo` ticket.
    pub uri: SecretString,
    /// Ticket-scrubbed preview safe for logs and UI status messages.
    pub redacted_preview: String,
    /// Effective `launchmode` segment (`play` or `app`).
    pub launch_mode: &'static str,
}

/// Builds standards-compliant `roblox-player:` protocol URIs.
pub struct RobloxLaunchUriBuilder;

impl RobloxLaunchUriBuilder {
    /// Builds a `roblox-player:` URI using the current UTC epoch milliseconds.
    pub fn build_now(request: &LaunchRequest) -> SamResult<BuiltLaunchUri> {
        let now_ms = Utc::now().timestamp_millis().max(0) as u64;
        Self::build(request, now_ms)
    }

    /// Builds a deterministic `roblox-player:` URI using an explicit `launch_time_ms`.
    pub fn build(request: &LaunchRequest, launch_time_ms: u64) -> SamResult<BuiltLaunchUri> {
        let ticket = request.auth_ticket.expose_secret().trim();
        if ticket.is_empty() {
            return Err(SamError::invalid_input(
                "Authentication ticket must not be empty when building launch URI",
            ));
        }

        let tracker = request.browser_tracker_id.trim();
        if tracker.is_empty() || !tracker.chars().all(|c| c.is_ascii_digit()) {
            return Err(SamError::invalid_input(
                "browser_tracker_id must contain only ASCII digits",
            ));
        }

        let locale = if request.locale.trim().is_empty() {
            "en_us"
        } else {
            request.locale.trim()
        };

        let (launch_mode, place_launcher_url) = match &request.target {
            LaunchTarget::AppHome | LaunchTarget::ShareLinkFallback { .. } => ("app", None),
            target => ("play", Some(Self::build_place_launcher_url(target, tracker)?)),
        };

        let channel_segment = request
            .channel
            .as_deref()
            .map(str::trim)
            .filter(|c| !c.is_empty())
            .map(|c| format!("+channel:{}", encode_component(c)))
            .unwrap_or_default();

        let (uri_str, preview_str) = if let Some(pl_url) = place_launcher_url {
            let encoded_pl = encode_component(&pl_url);
            let full = format!(
                "roblox-player:1+launchmode:{launch_mode}+gameinfo:{ticket}+launchtime:{launch_time_ms}+placelauncherurl:{encoded_pl}+browsertrackerid:{tracker}+robloxLocale:{locale}+gameLocale:{locale}{channel_segment}+LaunchExp:InApp"
            );
            let redacted = format!(
                "roblox-player:1+launchmode:{launch_mode}+gameinfo:[REDACTED]+launchtime:{launch_time_ms}+placelauncherurl:{encoded_pl}+browsertrackerid:{tracker}+robloxLocale:{locale}+gameLocale:{locale}{channel_segment}+LaunchExp:InApp"
            );
            (full, redacted)
        } else {
            let full = format!(
                "roblox-player:1+launchmode:{launch_mode}+gameinfo:{ticket}+launchtime:{launch_time_ms}+browsertrackerid:{tracker}+robloxLocale:{locale}+gameLocale:{locale}{channel_segment}"
            );
            let redacted = format!(
                "roblox-player:1+launchmode:{launch_mode}+gameinfo:[REDACTED]+launchtime:{launch_time_ms}+browsertrackerid:{tracker}+robloxLocale:{locale}+gameLocale:{locale}{channel_segment}"
            );
            (full, redacted)
        };

        Ok(BuiltLaunchUri {
            uri: SecretString::new(uri_str),
            redacted_preview: preview_str,
            launch_mode,
        })
    }

    /// Constructs the inner `PlaceLauncher.ashx` HTTPS URL before URI encoding.
    pub fn build_place_launcher_url(target: &LaunchTarget, tracker_id: &str) -> SamResult<String> {
        let base = "https://assetgame.roblox.com/game/PlaceLauncher.ashx";
        let mut ser = form_urlencoded::Serializer::new(String::new());

        match target {
            LaunchTarget::Place {
                place_id,
                is_teleport,
            } => {
                if *place_id == 0 {
                    return Err(SamError::invalid_input("place_id must be greater than zero"));
                }
                ser.append_pair("request", "RequestGame")
                    .append_pair("browserTrackerId", tracker_id)
                    .append_pair("placeId", &place_id.to_string())
                    .append_pair("isPlayTogetherGame", "false");
                if *is_teleport {
                    ser.append_pair("isTeleport", "true");
                }
            }
            LaunchTarget::Job {
                place_id,
                job_id,
                is_teleport,
            } => {
                if *place_id == 0 || job_id.trim().is_empty() {
                    return Err(SamError::invalid_input(
                        "Job launch requires a non-zero place_id and non-empty job_id",
                    ));
                }
                ser.append_pair("request", "RequestGameJob")
                    .append_pair("browserTrackerId", tracker_id)
                    .append_pair("placeId", &place_id.to_string())
                    .append_pair("gameId", job_id.trim())
                    .append_pair("isPlayTogetherGame", "false");
                if *is_teleport {
                    ser.append_pair("isTeleport", "true");
                }
            }
            LaunchTarget::PrivateServer {
                place_id,
                access_code,
                link_code,
            } => {
                let acc = access_code.as_deref().map(str::trim).unwrap_or("");
                let link = link_code.as_deref().map(str::trim).unwrap_or("");
                if *place_id == 0 || (acc.is_empty() && link.is_empty()) {
                    return Err(SamError::invalid_input(
                        "PrivateServer launch requires place_id and either access_code or link_code",
                    ));
                }
                ser.append_pair("request", "RequestPrivateGame")
                    .append_pair("browserTrackerId", tracker_id)
                    .append_pair("placeId", &place_id.to_string())
                    .append_pair("accessCode", acc)
                    .append_pair("linkCode", link);
            }
            LaunchTarget::FollowUser { target_user_id } => {
                if *target_user_id == 0 {
                    return Err(SamError::invalid_input(
                        "target_user_id must be greater than zero",
                    ));
                }
                ser.append_pair("request", "RequestFollowUser")
                    .append_pair("browserTrackerId", tracker_id)
                    .append_pair("userId", &target_user_id.to_string());
            }
            LaunchTarget::AppHome | LaunchTarget::ShareLinkFallback { .. } => {
                return Err(SamError::invalid_input(
                    "AppHome and ShareLinkFallback modes do not use PlaceLauncher.ashx",
                ));
            }
        }

        Ok(format!("{base}?{}", ser.finish()))
    }
}

fn encode_component(raw: &str) -> String {
    form_urlencoded::byte_serialize(raw.as_bytes()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn sample_request(target: LaunchTarget) -> LaunchRequest {
        LaunchRequest {
            account_id: Uuid::new_v4(),
            username: "player_one".to_owned(),
            alias: None,
            auth_ticket: SecretString::new("TICKET_SECRET_XYZ"),
            browser_tracker_id: "123456789012".to_owned(),
            target,
            channel: Some("zlive".to_owned()),
            preferred_executable: None,
            locale: "en_us".to_owned(),
        }
    }

    #[test]
    fn builds_all_four_join_modes_and_redacts_ticket_preview()
    -> Result<(), Box<dyn std::error::Error>> {
        let place = RobloxLaunchUriBuilder::build(
            &sample_request(LaunchTarget::Place {
                place_id: 2753915549,
                is_teleport: false,
            }),
            1_700_000_000_000,
        )?;
        assert_eq!(place.launch_mode, "play");
        assert!(place.uri.expose_secret().contains("gameinfo:TICKET_SECRET_XYZ"));
        assert!(place.uri.expose_secret().contains("RequestGame"));
        assert!(place.uri.expose_secret().contains("+channel:zlive"));
        assert!(!place.redacted_preview.contains("TICKET_SECRET_XYZ"));
        assert!(place.redacted_preview.contains("gameinfo:[REDACTED]"));

        let job = RobloxLaunchUriBuilder::build(
            &sample_request(LaunchTarget::Job {
                place_id: 2753915549,
                job_id: "job-abc-123".to_owned(),
                is_teleport: true,
            }),
            1_700_000_000_001,
        )?;
        assert!(job.uri.expose_secret().contains("RequestGameJob"));
        assert!(job.uri.expose_secret().contains("gameId%3Djob-abc-123"));
        assert!(job.uri.expose_secret().contains("isTeleport%3Dtrue"));

        let vip = RobloxLaunchUriBuilder::build(
            &sample_request(LaunchTarget::PrivateServer {
                place_id: 2753915549,
                access_code: Some("acc-99".to_owned()),
                link_code: Some("lnk-77".to_owned()),
            }),
            1_700_000_000_002,
        )?;
        assert!(vip.uri.expose_secret().contains("RequestPrivateGame"));
        assert!(vip.uri.expose_secret().contains("accessCode%3Dacc-99"));
        assert!(vip.uri.expose_secret().contains("linkCode%3Dlnk-77"));

        let follow = RobloxLaunchUriBuilder::build(
            &sample_request(LaunchTarget::FollowUser {
                target_user_id: 424242,
            }),
            1_700_000_000_003,
        )?;
        assert!(follow.uri.expose_secret().contains("RequestFollowUser"));
        assert!(follow.uri.expose_secret().contains("userId%3D424242"));

        let app = RobloxLaunchUriBuilder::build(&sample_request(LaunchTarget::AppHome), 100)?;
        assert_eq!(app.launch_mode, "app");
        assert!(!app.uri.expose_secret().contains("placelauncherurl"));
        Ok(())
    }
}
