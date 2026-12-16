//! Platform-agnostic Roblox deep-link builder producing universal `roblox://`, HTTPS fallback,
//! and Android `intent://` payloads without OS-specific imports.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-16): Fix FollowUser deep link to use `roblox://experiences/start?userId=<uid>` and HTTPS fallback `https://www.roblox.com/games/start?userId=<uid>` per official Roblox deep linking spec.
//! - 1.0.0 (2026-12-15): Initial UniversalDeepLinkBuilder covering Place, Job, PrivateServer, FollowUser, ShareLinkFallback, and AppHome across all 5 OSes.

use crate::error::{SamError, SamResult};
use crate::launcher::runtime_contract::LaunchTarget;
use serde::{Deserialize, Serialize};
use url::form_urlencoded;

/// Complete cross-platform deep-link payload built strictly in platform-agnostic core logic.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlatformDeepLinkBundle {
    /// Universal custom scheme URI (`roblox://experiences/start?...` or `roblox://navigation/...`).
    pub universal_scheme_uri: String,
    /// Universal HTTPS fallback link (`https://www.roblox.com/games/start?...` or `/share?...`)
    /// suitable for iOS Universal Links or desktop browser fallback.
    pub universal_https_fallback: String,
    /// Scheme-less path + query segment used by Android `intent://<segment>#Intent;...;end`.
    pub intent_authority_and_query: String,
}

/// Builds clean RFC-encoded Roblox deep links for all 5 operating systems.
pub struct UniversalDeepLinkBuilder;

impl UniversalDeepLinkBuilder {
    /// Builds universal scheme, HTTPS fallback, and Android intent segment for `target`.
    pub fn build(target: &LaunchTarget) -> SamResult<PlatformDeepLinkBundle> {
        match target {
            LaunchTarget::Place { place_id, .. } => {
                if *place_id == 0 {
                    return Err(SamError::invalid_input("place_id must be greater than zero"));
                }
                let q = encode_pairs(&[("placeId", &place_id.to_string())]);
                let seg = format!("experiences/start?{q}");
                Ok(PlatformDeepLinkBundle {
                    universal_scheme_uri: format!("roblox://{seg}"),
                    universal_https_fallback: format!("https://www.roblox.com/games/start?{q}"),
                    intent_authority_and_query: seg,
                })
            }
            LaunchTarget::Job {
                place_id, job_id, ..
            } => {
                let job = job_id.trim();
                if *place_id == 0 || job.is_empty() {
                    return Err(SamError::invalid_input(
                        "Job launch requires a non-zero place_id and non-empty job_id",
                    ));
                }
                let pid_str = place_id.to_string();
                let q = encode_pairs(&[("placeId", &pid_str), ("gameInstanceId", job)]);
                let seg = format!("experiences/start?{q}");
                Ok(PlatformDeepLinkBundle {
                    universal_scheme_uri: format!("roblox://{seg}"),
                    universal_https_fallback: format!("https://www.roblox.com/games/start?{q}"),
                    intent_authority_and_query: seg,
                })
            }
            LaunchTarget::PrivateServer {
                place_id,
                access_code,
                link_code,
            } => {
                let acc = access_code.as_deref().map(str::trim).unwrap_or("");
                let lnk = link_code.as_deref().map(str::trim).unwrap_or("");
                if *place_id == 0 || (acc.is_empty() && lnk.is_empty()) {
                    return Err(SamError::invalid_input(
                        "PrivateServer launch requires place_id and either access_code or link_code",
                    ));
                }
                let pid_str = place_id.to_string();
                let mut pairs: Vec<(&str, &str)> = vec![("placeId", &pid_str)];
                if !lnk.is_empty() {
                    pairs.push(("linkCode", lnk));
                }
                if !acc.is_empty() {
                    pairs.push(("accessCode", acc));
                }
                let q = encode_pairs(&pairs);
                let seg = format!("experiences/start?{q}");
                let https_fallback = if !lnk.is_empty() {
                    format!(
                        "https://www.roblox.com/games/{place_id}?privateServerLinkCode={}",
                        encode_component(lnk)
                    )
                } else {
                    format!("https://www.roblox.com/games/start?{q}")
                };
                Ok(PlatformDeepLinkBundle {
                    universal_scheme_uri: format!("roblox://{seg}"),
                    universal_https_fallback: https_fallback,
                    intent_authority_and_query: seg,
                })
            }
            LaunchTarget::FollowUser { target_user_id } => {
                if *target_user_id == 0 {
                    return Err(SamError::invalid_input(
                        "target_user_id must be greater than zero",
                    ));
                }
                let uid_str = target_user_id.to_string();
                let q = encode_pairs(&[("userId", &uid_str)]);
                let seg = format!("experiences/start?{q}");
                Ok(PlatformDeepLinkBundle {
                    universal_scheme_uri: format!("roblox://{seg}"),
                    universal_https_fallback: format!(
                        "https://www.roblox.com/games/start?{q}"
                    ),
                    intent_authority_and_query: seg,
                })
            }
            LaunchTarget::ShareLinkFallback {
                share_code,
                share_type,
            } => {
                let code = share_code.trim();
                let kind = if share_type.trim().is_empty() {
                    "Server"
                } else {
                    share_type.trim()
                };
                if code.is_empty() {
                    return Err(SamError::invalid_input(
                        "ShareLinkFallback requires a non-empty share_code",
                    ));
                }
                let q = encode_pairs(&[("code", code), ("type", kind)]);
                let seg = format!("navigation/share_links?{q}");
                Ok(PlatformDeepLinkBundle {
                    universal_scheme_uri: format!("roblox://{seg}"),
                    universal_https_fallback: format!("https://www.roblox.com/share?{q}"),
                    intent_authority_and_query: seg,
                })
            }
            LaunchTarget::AppHome => Ok(PlatformDeepLinkBundle {
                universal_scheme_uri: "roblox://navigation/home".to_owned(),
                universal_https_fallback: "https://www.roblox.com/home".to_owned(),
                intent_authority_and_query: "navigation/home".to_owned(),
            }),
        }
    }

    /// Formats a package-targeted Android `intent://` URI using a pre-validated `package_name`.
    pub fn build_android_intent(bundle: &PlatformDeepLinkBundle, package_name: &str) -> SamResult<String> {
        let cleaned = package_name.trim();
        let parts: Vec<&str> = cleaned.split('.').collect();
        let ok = parts.len() >= 2
            && cleaned.len() <= 128
            && parts.iter().all(|seg| {
                !seg.is_empty()
                    && seg.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
                    && seg.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            });
        if !ok {
            return Err(SamError::invalid_input(
                "Invalid Android package name (expected e.g. com.roblox.client)",
            ));
        }
        Ok(format!(
            "intent://{}#Intent;scheme=roblox;package={cleaned};end",
            bundle.intent_authority_and_query
        ))
    }
}

fn encode_pairs(pairs: &[(&str, &str)]) -> String {
    let mut ser = form_urlencoded::Serializer::new(String::new());
    for (k, v) in pairs {
        ser.append_pair(k, v);
    }
    ser.finish()
}

fn encode_component(raw: &str) -> String {
    form_urlencoded::byte_serialize(raw.as_bytes()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_universal_and_android_intent_links_for_all_targets()
    -> Result<(), Box<dyn std::error::Error>> {
        let vip = UniversalDeepLinkBuilder::build(&LaunchTarget::PrivateServer {
            place_id: 2753915549,
            access_code: None,
            link_code: Some("83910482".to_owned()),
        })?;
        assert_eq!(
            vip.universal_scheme_uri,
            "roblox://experiences/start?placeId=2753915549&linkCode=83910482"
        );
        let intent = UniversalDeepLinkBuilder::build_android_intent(&vip, "com.roblox.client.vnggames")?;
        assert!(intent.starts_with("intent://experiences/start?placeId=2753915549&linkCode=83910482#Intent;"));
        assert!(intent.contains("package=com.roblox.client.vnggames"));

        let invite = UniversalDeepLinkBuilder::build(&LaunchTarget::ShareLinkFallback {
            share_code: "9f4a21bc".to_owned(),
            share_type: "ExperienceInvite".to_owned(),
        })?;
        assert_eq!(
            invite.universal_scheme_uri,
            "roblox://navigation/share_links?code=9f4a21bc&type=ExperienceInvite"
        );
        assert_eq!(
            invite.universal_https_fallback,
            "https://www.roblox.com/share?code=9f4a21bc&type=ExperienceInvite"
        );

        let follow = UniversalDeepLinkBuilder::build(&LaunchTarget::FollowUser {
            target_user_id: 99112233,
        })?;
        assert_eq!(
            follow.universal_scheme_uri,
            "roblox://experiences/start?userId=99112233"
        );
        assert_eq!(
            follow.universal_https_fallback,
            "https://www.roblox.com/games/start?userId=99112233"
        );
        Ok(())
    }
}
