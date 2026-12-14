//! Cryptographically verified staged auto-updater (`SHA-256` + `Ed25519`) with automatic rollback.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-13): Use CORE_VERSION constant for User-Agent header.
//! - 1.0.0 (2026-12-13): Initial SafeAutoUpdater verifying SHA-256 + Ed25519 before promoting from staging/ to ready/ with rollback swap.

use crate::error::{SamError, SamResult};
use crate::updates::manifest_checker::ReleaseManifest;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use sha2::{Digest, Sha256};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Snapshot of staged update directories and status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedUpdateArtifact {
    /// Verified release version string.
    pub version: String,
    /// Path to the verified artifact inside `ready/`.
    pub ready_path: PathBuf,
    /// Verified SHA-256 lowercase hex digest.
    pub sha256_hex: String,
}

/// Downloads, cryptographically verifies, stages, and swaps updates with rollback safety.
pub struct SafeAutoUpdater {
    update_root: PathBuf,
    verifying_key: VerifyingKey,
    client: reqwest::Client,
}

impl SafeAutoUpdater {
    /// Creates a new `SafeAutoUpdater` anchored at `update_root` with a pinned Ed25519 public key.
    pub fn new(
        update_root: impl Into<PathBuf>,
        public_key_bytes: [u8; 32],
        timeout_ms: u64,
    ) -> SamResult<Self> {
        let verifying_key = VerifyingKey::from_bytes(&public_key_bytes).map_err(|err| {
            SamError::update_verification(format!("Invalid pinned Ed25519 public key: {err}"))
        })?;
        let client = reqwest::Client::builder()
            .timeout(Duration::from_millis(timeout_ms.clamp(2_000, 120_000)))
            .user_agent(format!("SAM/{}", crate::CORE_VERSION))
            .build()
            .map_err(|err| SamError::network(format!("Failed building updater client: {err}")))?;
        Ok(Self {
            update_root: update_root.into(),
            verifying_key,
            client,
        })
    }

    /// Returns the `staging/` directory path.
    pub fn staging_dir(&self) -> PathBuf {
        self.update_root.join("staging")
    }

    /// Returns the `ready/` directory path.
    pub fn ready_dir(&self) -> PathBuf {
        self.update_root.join("ready")
    }

    /// Downloads the artifact described by `manifest` into `staging/`, verifies both SHA-256 and
    /// Ed25519 signature, and promotes it into `ready/`. Deletes staged files immediately on failure.
    pub async fn download_and_verify(&self, manifest: &ReleaseManifest) -> SamResult<StagedUpdateArtifact> {
        let resp = self
            .client
            .get(&manifest.download_url)
            .send()
            .await
            .map_err(|err| SamError::network(format!("Update package download failed: {err}")))?;
        if !resp.status().is_success() {
            return Err(SamError::network(format!(
                "Update download returned HTTP {}",
                resp.status().as_u16()
            )));
        }
        let bytes = resp
            .bytes()
            .await
            .map_err(|err| SamError::network(format!("Failed reading update payload: {err}")))?;

        self.stage_and_verify_bytes(manifest, &bytes)
    }

    /// Writes `bytes` to `staging/`, enforces SHA-256 + Ed25519 checks, and moves to `ready/` only on pass.
    pub fn stage_and_verify_bytes(
        &self,
        manifest: &ReleaseManifest,
        bytes: &[u8],
    ) -> SamResult<StagedUpdateArtifact> {
        let staging_dir = self.staging_dir();
        let ready_dir = self.ready_dir();
        fs::create_dir_all(&staging_dir)?;
        fs::create_dir_all(&ready_dir)?;

        let safe_ver = sanitize_version_filename(&manifest.version);
        let staged_file = staging_dir.join(format!("sam-{safe_ver}.pkg"));
        {
            let mut file = OpenOptions::new()
                .create(true)
                .truncate(true)
                .write(true)
                .open(&staged_file)?;
            file.write_all(bytes)?;
            file.sync_all()?;
        }

        if let Err(err) = self.verify_integrity(bytes, manifest) {
            let _ = fs::remove_file(&staged_file);
            return Err(err);
        }

        let ready_path = ready_dir.join(format!("sam-{safe_ver}.pkg"));
        if fs::rename(&staged_file, &ready_path).is_err() {
            fs::copy(&staged_file, &ready_path)?;
            let _ = fs::remove_file(&staged_file);
        }

        Ok(StagedUpdateArtifact {
            version: manifest.version.clone(),
            ready_path,
            sha256_hex: manifest.sha256_hex.to_ascii_lowercase(),
        })
    }

    /// Verifies both SHA-256 hex digest and Ed25519 signature over `bytes`.
    pub fn verify_integrity(&self, bytes: &[u8], manifest: &ReleaseManifest) -> SamResult<()> {
        let actual_sha = hex_encode_lower(&Sha256::digest(bytes));
        let expected_sha = manifest.sha256_hex.trim().to_ascii_lowercase();
        if actual_sha != expected_sha {
            return Err(SamError::update_verification(format!(
                "SHA-256 digest mismatch: expected '{expected_sha}', computed '{actual_sha}'"
            )));
        }

        let sig_bytes = STANDARD
            .decode(manifest.ed25519_signature_b64.trim())
            .map_err(|err| {
                SamError::update_verification(format!("Invalid Base64 Ed25519 signature: {err}"))
            })?;
        let signature = Signature::from_slice(&sig_bytes).map_err(|err| {
            SamError::update_verification(format!("Malformed Ed25519 signature length: {err}"))
        })?;

        self.verifying_key.verify(bytes, &signature).map_err(|_| {
            SamError::update_verification("Ed25519 cryptographic signature verification failed")
        })
    }

    /// Replaces `installed_binary` with `ready_artifact`, automatically rolling back to `.rollback`
    /// if the post-swap validation callback returns `Err`.
    pub fn apply_with_rollback<F>(
        installed_binary: &Path,
        ready_artifact: &Path,
        post_swap_check: F,
    ) -> SamResult<()>
    where
        F: FnOnce(&Path) -> SamResult<()>,
    {
        if !ready_artifact.is_file() {
            return Err(SamError::storage_io(
                "Staged ready artifact does not exist for installation",
            ));
        }

        let rollback_backup = installed_binary.with_extension("rollback");
        let had_original = installed_binary.exists();
        if had_original {
            fs::copy(installed_binary, &rollback_backup)?;
        }

        if let Err(copy_err) = fs::copy(ready_artifact, installed_binary) {
            if had_original && rollback_backup.exists() {
                let _ = fs::copy(&rollback_backup, installed_binary);
                let _ = fs::remove_file(&rollback_backup);
            }
            return Err(SamError::storage_io(format!(
                "Failed swapping updated binary: {copy_err}"
            )));
        }

        if let Err(check_err) = post_swap_check(installed_binary) {
            if had_original && rollback_backup.exists() {
                let _ = fs::copy(&rollback_backup, installed_binary);
                let _ = fs::remove_file(&rollback_backup);
            }
            return Err(check_err);
        }

        let _ = fs::remove_file(&rollback_backup);
        Ok(())
    }
}

fn sanitize_version_filename(version: &str) -> String {
    let cleaned: String = version
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .collect();
    if cleaned.is_empty() {
        "unknown".to_owned()
    } else {
        cleaned
    }
}

fn hex_encode_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::updates::manifest_checker::{ReleaseManifestChecker, UpdateCheckOutcome};
    use ed25519_dalek::{Signer, SigningKey};
    use rand::rngs::OsRng;
    use tempfile::tempdir;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[tokio::test]
    async fn verifies_signed_update_rejects_one_byte_tamper_and_rolls_back_on_error()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempdir()?;
        let signing_key = SigningKey::generate(&mut OsRng);
        let pub_bytes = signing_key.verifying_key().to_bytes();

        let payload = b"SAM-RELEASE-BINARY-PAYLOAD-V1.2.0";
        let sha_hex = hex_encode_lower(&Sha256::digest(payload));
        let sig_b64 = STANDARD.encode(signing_key.sign(payload).to_bytes());

        let server = MockServer::start().await;
        let manifest = ReleaseManifest {
            version: "1.2.0".to_owned(),
            download_url: format!("{}/download/sam-1.2.0.pkg", server.uri()),
            sha256_hex: sha_hex,
            ed25519_signature_b64: sig_b64,
            release_notes: "Performance and security improvements".to_owned(),
        };

        Mock::given(method("GET"))
            .and(path("/manifest.json"))
            .and(header("If-None-Match", "\"etag-120\""))
            .respond_with(ResponseTemplate::new(304))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/manifest.json"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("ETag", "\"etag-120\"")
                    .set_body_json(&manifest),
            )
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/download/sam-1.2.0.pkg"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(payload.as_slice()))
            .mount(&server)
            .await;

        let checker = ReleaseManifestChecker::new(format!("{}/manifest.json", server.uri()), 5_000)?;
        let check1 = checker.check("1.0.0", None).await?;
        assert!(matches!(check1, UpdateCheckOutcome::UpdateAvailable { .. }));
        let check2 = checker.check("1.0.0", Some("\"etag-120\"")).await?;
        assert_eq!(check2, UpdateCheckOutcome::NotModified);

        let updater = SafeAutoUpdater::new(dir.path().join("sam-update"), pub_bytes, 5_000)?;

        // 1-byte tampered payload MUST be rejected and wiped from staging/ immediately.
        let mut tampered = payload.to_vec();
        tampered[0] ^= 0xFF;
        assert!(updater.stage_and_verify_bytes(&manifest, &tampered).is_err());
        assert!(fs::read_dir(updater.staging_dir())?.next().is_none());

        // Bad Ed25519 signature MUST be rejected and wiped from staging/ immediately.
        let mut bad_sig_manifest = manifest.clone();
        bad_sig_manifest.ed25519_signature_b64 = STANDARD.encode([0u8; 64]);
        assert!(updater.stage_and_verify_bytes(&bad_sig_manifest, payload).is_err());
        assert!(fs::read_dir(updater.staging_dir())?.next().is_none());

        // Valid signed download promotes into ready/.
        let staged = updater.download_and_verify(&manifest).await?;
        assert!(staged.ready_path.is_file());

        // Simulated failed post-swap check restores original binary automatically.
        let installed = dir.path().join("sam.exe");
        fs::write(&installed, b"OLD-BINARY-V1.0.0")?;
        let rollback_res = SafeAutoUpdater::apply_with_rollback(&installed, &staged.ready_path, |_| {
            Err(SamError::internal("Simulated smoke-test failure"))
        });
        assert!(rollback_res.is_err());
        assert_eq!(fs::read(&installed)?, b"OLD-BINARY-V1.0.0");

        // Passing post-swap check completes the update cleanly.
        SafeAutoUpdater::apply_with_rollback(&installed, &staged.ready_path, |_| Ok(()))?;
        assert_eq!(fs::read(&installed)?, payload);
        Ok(())
    }
}
