//! Roblox Hardware-Backed Authentication (`x-bound-auth-token` v1) and `secureAuthenticationIntent` signer.
//!
//! Signs outbound `*.roblox.com` requests with IEEE P1363 ECDSA P-256 SHA-256 signatures matching
//! Roblox's native WebCrypto BAT `v1` specification so bound sessions remain valid across VPN/IP changes.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-15): Initial BoundAuthTokenSigner (v1 5-part BAT header) and SecureAuthIntentBuilder (getServerNonce + SAI signature).

use crate::error::{SamError, SamResult};
use crate::region::RegionLoginGate;
use crate::roblox_api::pipeline::{PipelineRequest, RobloxHttpPipeline};
use crate::security::{HbaKeyPair, SecretString};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use chrono::Utc;
use reqwest::Method;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// HTTP header name carrying the Roblox Bound Auth Token signature.
pub const BOUND_AUTH_TOKEN_HEADER: &str = "x-bound-auth-token";

/// Wire version prefix for Roblox Bound Auth Tokens.
const BAT_SIGNATURE_VERSION: &str = "v1";

/// Field separator used in both BAT `v1` and `secureAuthenticationIntent` payloads.
const AUTH_TOKEN_SEPARATOR: &str = "|";

/// Signed `secureAuthenticationIntent` object attached to Roblox login / re-authentication payloads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecureAuthenticationIntent {
    /// Base64-encoded RFC 5480 SPKI public key.
    #[serde(rename = "clientPublicKey")]
    pub client_public_key: String,
    /// Unix epoch timestamp in seconds when the intent was signed.
    #[serde(rename = "clientEpochTimestamp")]
    pub client_epoch_timestamp: i64,
    /// Base64-encoded ECDSA P-256 SHA-256 signature over `"{spki}|{timestamp}|{serverNonce}"`.
    #[serde(rename = "saiSignature")]
    pub sai_signature: String,
    /// Server-issued nonce returned by `GET apis.roblox.com/hba-service/v1/getServerNonce`.
    #[serde(rename = "serverNonce")]
    pub server_nonce: String,
}

/// Stateless signer for Roblox `x-bound-auth-token` (`v1`) headers and `secureAuthenticationIntent` payloads.
pub struct BoundAuthTokenSigner;

impl BoundAuthTokenSigner {
    /// Returns `true` strictly when `raw_url` targets a `roblox.com` host (or local mock loopback in tests).
    pub fn should_sign_url(raw_url: &str) -> bool {
        let Ok(parsed) = url::Url::parse(raw_url) else {
            return false;
        };
        let Some(host) = parsed.host_str() else {
            return false;
        };
        let lower = host.to_ascii_lowercase();
        lower == "roblox.com"
            || lower.ends_with(".roblox.com")
            || (cfg!(test) && (lower == "127.0.0.1" || lower == "localhost"))
    }

    /// Computes Base64(SHA-256(`body_bytes`)) matching browser `TextEncoder` + `crypto.subtle.digest("SHA-256")`.
    pub fn hash_body_sha256_base64(body_bytes: &[u8]) -> String {
        let digest = Sha256::digest(body_bytes);
        BASE64_STD.encode(digest)
    }

    /// Generates an `x-bound-auth-token` (`v1`) header value using a PKCS#8 Base64 private key.
    pub fn sign_request_with_pkcs8(
        pkcs8_b64: &SecretString,
        request_url: &str,
        method: &Method,
        body_bytes: &[u8],
    ) -> SamResult<String> {
        let keypair = HbaKeyPair::from_pkcs8_base64(pkcs8_b64)?;
        Self::sign_request_at(&keypair, request_url, method, body_bytes, Utc::now().timestamp())
    }

    /// Generates an `x-bound-auth-token` (`v1`) header value at explicit `epoch_sec`.
    pub fn sign_request_at(
        keypair: &HbaKeyPair,
        request_url: &str,
        method: &Method,
        body_bytes: &[u8],
        epoch_sec: i64,
    ) -> SamResult<String> {
        let hashed_body = Self::hash_body_sha256_base64(body_bytes);
        let ts = epoch_sec.to_string();
        let verb = method.as_str().to_ascii_uppercase();

        let payload1 = format!(
            "{hashed_body}{AUTH_TOKEN_SEPARATOR}{ts}{AUTH_TOKEN_SEPARATOR}{request_url}{AUTH_TOKEN_SEPARATOR}{verb}"
        );
        let payload2 = format!(
            "{AUTH_TOKEN_SEPARATOR}{ts}{AUTH_TOKEN_SEPARATOR}{request_url}{AUTH_TOKEN_SEPARATOR}{verb}"
        );

        let sig1 = keypair.sign_fixed_base64(payload1.as_bytes())?;
        let sig2 = keypair.sign_fixed_base64(payload2.as_bytes())?;

        Ok(format!(
            "{BAT_SIGNATURE_VERSION}{AUTH_TOKEN_SEPARATOR}{hashed_body}{AUTH_TOKEN_SEPARATOR}{ts}{AUTH_TOKEN_SEPARATOR}{sig1}{AUTH_TOKEN_SEPARATOR}{sig2}"
        ))
    }

    /// Builds a signed [`SecureAuthenticationIntent`] payload for `server_nonce` at `epoch_sec`.
    pub fn build_secure_auth_intent_at(
        keypair: &HbaKeyPair,
        server_nonce: &str,
        epoch_sec: i64,
    ) -> SamResult<SecureAuthenticationIntent> {
        let clean_nonce = server_nonce.trim().trim_matches('"').trim();
        if clean_nonce.is_empty() {
            return Err(SamError::roblox_api("HBA getServerNonce returned an empty nonce"));
        }
        let spki_b64 = keypair.public_key_spki_base64()?;
        let payload = format!(
            "{spki_b64}{AUTH_TOKEN_SEPARATOR}{epoch_sec}{AUTH_TOKEN_SEPARATOR}{clean_nonce}"
        );
        let sai_signature = keypair.sign_fixed_base64(payload.as_bytes())?;
        Ok(SecureAuthenticationIntent {
            client_public_key: spki_b64,
            client_epoch_timestamp: epoch_sec,
            sai_signature,
            server_nonce: clean_nonce.to_owned(),
        })
    }

    /// Fetches a fresh server nonce from `apis.roblox.com/hba-service/v1/getServerNonce` via `pipeline`
    /// and signs a [`SecureAuthenticationIntent`] using `keypair`.
    pub async fn fetch_and_build_intent<R: RegionLoginGate>(
        pipeline: &RobloxHttpPipeline<R>,
        apis_base_url: &str,
        account_id: Option<uuid::Uuid>,
        keypair: &HbaKeyPair,
    ) -> SamResult<SecureAuthenticationIntent> {
        let base = apis_base_url.trim_end_matches('/');
        let mut req = PipelineRequest::new(
            Method::GET,
            format!("{base}/hba-service/v1/getServerNonce"),
        );
        req.account_id = account_id;
        let resp = pipeline.execute(&req).await?;
        if resp.status != 200 {
            return Err(SamError::roblox_api(format!(
                "HBA getServerNonce failed with HTTP {}",
                resp.status
            )));
        }
        let nonce: String = serde_json::from_str::<String>(&resp.body)
            .unwrap_or_else(|_| resp.body.trim().trim_matches('"').to_owned());
        Self::build_secure_auth_intent_at(keypair, &nonce, Utc::now().timestamp())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{ECDSA_P256_SHA256_FIXED, UnparsedPublicKey};

    #[test]
    fn generates_verifiable_bat_v1_for_get_and_post_and_sai_payload()
    -> Result<(), Box<dyn std::error::Error>> {
        let kp = HbaKeyPair::generate()?;
        let spki_bytes = BASE64_STD.decode(kp.public_key_spki_base64()?)?;
        let verifier = UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, &spki_bytes[26..]);

        // 1. GET with empty body MUST hash empty slice to exact SHA-256("") Base64.
        let get_url = "https://users.roblox.com/v1/users/authenticated";
        let get_bat = BoundAuthTokenSigner::sign_request_at(&kp, get_url, &Method::GET, &[], 1_738_602_391)?;
        let parts: Vec<&str> = get_bat.split('|').collect();
        assert_eq!(parts.len(), 5);
        assert_eq!(parts[0], "v1");
        assert_eq!(parts[1], "47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=");
        assert_eq!(parts[2], "1738602391");

        let p1 = format!("{}|1738602391|{get_url}|GET", parts[1]);
        let p2 = format!("|1738602391|{get_url}|GET");
        verifier
            .verify(p1.as_bytes(), &BASE64_STD.decode(parts[3])?)
            .map_err(|_| "BAT GET sig1 invalid")?;
        verifier
            .verify(p2.as_bytes(), &BASE64_STD.decode(parts[4])?)
            .map_err(|_| "BAT GET sig2 invalid")?;

        // 2. POST with JSON body hashes exact payload bytes.
        let post_url = "https://auth.roblox.com/v2/user/passwords/change";
        let body = br#"{"currentPassword":"old","newPassword":"new"}"#;
        let post_bat = BoundAuthTokenSigner::sign_request_at(&kp, post_url, &Method::POST, body, 1_738_602_400)?;
        let pparts: Vec<&str> = post_bat.split('|').collect();
        assert_eq!(pparts.len(), 5);
        assert_ne!(pparts[1], "47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=");
        let pp1 = format!("{}|1738602400|{post_url}|POST", pparts[1]);
        verifier
            .verify(pp1.as_bytes(), &BASE64_STD.decode(pparts[3])?)
            .map_err(|_| "BAT POST sig1 invalid")?;

        // 3. SecureAuthenticationIntent signature verification.
        let sai = BoundAuthTokenSigner::build_secure_auth_intent_at(&kp, "\"nonce-jwt-123\"", 1_738_602_500)?;
        assert_eq!(sai.server_nonce, "nonce-jwt-123");
        let sai_payload = format!("{}|1738602500|nonce-jwt-123", sai.client_public_key);
        verifier
            .verify(sai_payload.as_bytes(), &BASE64_STD.decode(&sai.sai_signature)?)
            .map_err(|_| "SAI signature invalid")?;

        // 4. Non-Roblox hosts MUST NOT receive BAT headers.
        assert!(BoundAuthTokenSigner::should_sign_url("https://auth.roblox.com/v2/login"));
        assert!(BoundAuthTokenSigner::should_sign_url("https://www.roblox.com/home"));
        assert!(!BoundAuthTokenSigner::should_sign_url("https://ipwho.is/"));
        assert!(!BoundAuthTokenSigner::should_sign_url("https://api.github.com/repos/x/y"));
        Ok(())
    }
}
