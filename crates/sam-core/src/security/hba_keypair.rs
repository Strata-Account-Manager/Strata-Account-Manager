//! ECDSA P-256 (`secp256r1`) Hardware-Backed Authentication (`HBA`) keypair engine.
//!
//! Generates, loads, and signs with IEEE P1363 64-byte `(r || s)` ECDSA P-256 SHA-256 keys
//! compatible with browser WebCrypto (`crypto.subtle`) and Roblox Account Session Protection.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-15): Initial HbaKeyPair supporting PKCS#8 persistence, RFC 5480 SPKI Base64 export, zeroized JWK export for WebView seeding, and IEEE P1363 ECDSA P-256 signing.

use crate::error::{SamError, SamResult};
use crate::security::SecretString;
use base64::Engine;
use base64::engine::general_purpose::{STANDARD as BASE64_STD, URL_SAFE_NO_PAD as BASE64_URL};
use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair};
use zeroize::Zeroizing;

/// Fixed 26-byte RFC 5480 ASN.1 DER SubjectPublicKeyInfo header for ECDSA P-256 (`prime256v1`).
const P256_SPKI_HEADER: [u8; 26] = [
    0x30, 0x59, // SEQUENCE (89 bytes)
    0x30, 0x13, // SEQUENCE (19 bytes) AlgorithmIdentifier
    0x06, 0x07, 0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x02, 0x01, // OID 1.2.840.10045.2.1 (id-ecPublicKey)
    0x06, 0x08, 0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x03, 0x01, 0x07, // OID 1.2.840.10045.3.1.7 (prime256v1)
    0x03, 0x42, 0x00, // BIT STRING (66 bytes, 0 unused bits)
];

/// Zeroized ECDSA P-256 JWK coordinate set used strictly in RAM to seed isolated WebView WebCrypto.
#[derive(Clone)]
pub struct HbaJwkExport {
    /// Base64url-encoded 32-byte X public coordinate.
    pub x: String,
    /// Base64url-encoded 32-byte Y public coordinate.
    pub y: String,
    /// Base64url-encoded 32-byte private scalar `d` (zeroized on drop).
    pub d: SecretString,
}

/// Cryptographic ECDSA P-256 keypair bound to a single Roblox account session.
pub struct HbaKeyPair {
    pkcs8_der: Zeroizing<Vec<u8>>,
    key_pair: EcdsaKeyPair,
}

impl HbaKeyPair {
    /// Generates a fresh cryptographically random ECDSA P-256 keypair.
    pub fn generate() -> SamResult<Self> {
        let rng = SystemRandom::new();
        let doc = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng)
            .map_err(|_| SamError::crypto("Failed to generate ECDSA P-256 HBA keypair"))?;
        Self::from_pkcs8_der(doc.as_ref())
    }

    /// Loads an ECDSA P-256 keypair from standard Base64-encoded PKCS#8 DER stored in `vault.samv`.
    pub fn from_pkcs8_base64(encoded: &SecretString) -> SamResult<Self> {
        let raw = Zeroizing::new(
            BASE64_STD
                .decode(encoded.expose_secret().trim())
                .map_err(|err| SamError::crypto(format!("Invalid HBA PKCS#8 base64: {err}")))?,
        );
        Self::from_pkcs8_der(&raw)
    }

    /// Loads an ECDSA P-256 keypair from raw PKCS#8 DER bytes.
    pub fn from_pkcs8_der(der: &[u8]) -> SamResult<Self> {
        let rng = SystemRandom::new();
        let key_pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, der, &rng)
            .map_err(|_| SamError::crypto("Invalid ECDSA P-256 PKCS#8 private key"))?;
        Ok(Self {
            pkcs8_der: Zeroizing::new(der.to_vec()),
            key_pair,
        })
    }

    /// Exports the private key as Base64-encoded PKCS#8 DER wrapped in [`SecretString`].
    pub fn to_pkcs8_base64(&self) -> SecretString {
        SecretString::new(BASE64_STD.encode(self.pkcs8_der.as_slice()))
    }

    /// Exports the uncompressed 65-byte SEC1 public key (`0x04 || X || Y`).
    pub fn public_key_uncompressed(&self) -> &[u8] {
        self.key_pair.public_key().as_ref()
    }

    /// Exports the public key in RFC 5480 SPKI DER format encoded as standard Base64
    /// (byte-exact match for `crypto.subtle.exportKey("spki", keyPair.publicKey)`).
    pub fn public_key_spki_base64(&self) -> SamResult<String> {
        let pub_bytes = self.public_key_uncompressed();
        if pub_bytes.len() != 65 || pub_bytes[0] != 0x04 {
            return Err(SamError::crypto(
                "Unexpected uncompressed ECDSA P-256 public key length",
            ));
        }
        let mut spki = Vec::with_capacity(P256_SPKI_HEADER.len() + pub_bytes.len());
        spki.extend_from_slice(&P256_SPKI_HEADER);
        spki.extend_from_slice(pub_bytes);
        Ok(BASE64_STD.encode(spki))
    }

    /// Signs `message` with ECDSA P-256 SHA-256 producing a Base64-encoded IEEE P1363 64-byte `(r || s)` signature.
    pub fn sign_fixed_base64(&self, message: &[u8]) -> SamResult<String> {
        let rng = SystemRandom::new();
        let sig = self
            .key_pair
            .sign(&rng, message)
            .map_err(|_| SamError::crypto("ECDSA P-256 HBA signing failed"))?;
        Ok(BASE64_STD.encode(sig.as_ref()))
    }

    /// Exports `(x, y, d)` JWK parameters strictly for ephemeral WebCrypto `importKey("jwk", ...)` seeding.
    pub fn export_jwk(&self) -> SamResult<HbaJwkExport> {
        let pub_bytes = self.public_key_uncompressed();
        if pub_bytes.len() != 65 || pub_bytes[0] != 0x04 {
            return Err(SamError::crypto("Unexpected P-256 public key point encoding"));
        }
        let scalar_d = extract_p256_scalar_from_pkcs8(&self.pkcs8_der)?;
        Ok(HbaJwkExport {
            x: BASE64_URL.encode(&pub_bytes[1..33]),
            y: BASE64_URL.encode(&pub_bytes[33..65]),
            d: SecretString::new(BASE64_URL.encode(scalar_d.as_slice())),
        })
    }
}

/// Extracts the 32-byte private scalar `d` from an RFC 5958 PKCS#8 v1 or v2 ECPrivateKey DER buffer.
fn extract_p256_scalar_from_pkcs8(der: &[u8]) -> SamResult<Zeroizing<[u8; 32]>> {
    let (outer_tag, outer_body, _) = read_asn1_tlv(der)?;
    if outer_tag != 0x30 {
        return Err(SamError::crypto("PKCS#8 outer ASN.1 tag is not SEQUENCE"));
    }
    let (ver_tag, _, rest) = read_asn1_tlv(outer_body)?;
    if ver_tag != 0x02 {
        return Err(SamError::crypto("PKCS#8 version field is not INTEGER"));
    }
    let (alg_tag, _, rest) = read_asn1_tlv(rest)?;
    if alg_tag != 0x30 {
        return Err(SamError::crypto("PKCS#8 AlgorithmIdentifier is not SEQUENCE"));
    }
    let (oct_tag, inner_ec_der, _) = read_asn1_tlv(rest)?;
    if oct_tag != 0x04 {
        return Err(SamError::crypto("PKCS#8 privateKey wrapper is not OCTET STRING"));
    }
    let (ec_seq_tag, ec_body, _) = read_asn1_tlv(inner_ec_der)?;
    if ec_seq_tag != 0x30 {
        return Err(SamError::crypto("ECPrivateKey is not SEQUENCE"));
    }
    let (ec_ver_tag, _, rest) = read_asn1_tlv(ec_body)?;
    if ec_ver_tag != 0x02 {
        return Err(SamError::crypto("ECPrivateKey version is not INTEGER"));
    }
    let (priv_tag, scalar_slice, _) = read_asn1_tlv(rest)?;
    if priv_tag != 0x04 || scalar_slice.len() != 32 {
        return Err(SamError::crypto(
            "ECPrivateKey private scalar is not a 32-byte OCTET STRING",
        ));
    }
    let mut scalar = Zeroizing::new([0u8; 32]);
    scalar.copy_from_slice(scalar_slice);
    Ok(scalar)
}

fn read_asn1_tlv(input: &[u8]) -> SamResult<(u8, &[u8], &[u8])> {
    if input.len() < 2 {
        return Err(SamError::crypto("Truncated ASN.1 DER element"));
    }
    let tag = input[0];
    let len_byte = input[1];
    let (len, header_len) = if len_byte & 0x80 == 0 {
        (usize::from(len_byte), 2usize)
    } else {
        let count = usize::from(len_byte & 0x7F);
        if count == 0 || count > 4 || input.len() < 2 + count {
            return Err(SamError::crypto("Unsupported ASN.1 DER length encoding"));
        }
        let mut parsed = 0usize;
        for &b in &input[2..2 + count] {
            parsed = (parsed << 8) | usize::from(b);
        }
        (parsed, 2 + count)
    };
    let end = header_len
        .checked_add(len)
        .ok_or_else(|| SamError::crypto("ASN.1 DER length overflow"))?;
    if input.len() < end {
        return Err(SamError::crypto("ASN.1 DER payload exceeds buffer"));
    }
    Ok((tag, &input[header_len..end], &input[end..]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{ECDSA_P256_SHA256_FIXED, UnparsedPublicKey};

    #[test]
    fn generates_roundtrips_spki_jwk_and_verifies_p1363_signature()
    -> Result<(), Box<dyn std::error::Error>> {
        let kp = HbaKeyPair::generate()?;
        let pkcs8_b64 = kp.to_pkcs8_base64();
        let reloaded = HbaKeyPair::from_pkcs8_base64(&pkcs8_b64)?;

        let spki_b64 = reloaded.public_key_spki_base64()?;
        let spki_bytes = BASE64_STD.decode(&spki_b64)?;
        assert_eq!(spki_bytes.len(), 91);
        assert_eq!(&spki_bytes[..26], &P256_SPKI_HEADER);

        let payload = b"47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=|1738602391|https://users.roblox.com/v1/users/authenticated|GET";
        let sig_b64 = reloaded.sign_fixed_base64(payload)?;
        let sig_bytes = BASE64_STD.decode(&sig_b64)?;
        assert_eq!(sig_bytes.len(), 64);

        let verifier = UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, &spki_bytes[26..]);
        verifier
            .verify(payload, &sig_bytes)
            .map_err(|_| "ECDSA P-256 signature verification failed")?;

        let jwk = reloaded.export_jwk()?;
        assert_eq!(BASE64_URL.decode(&jwk.x)?.len(), 32);
        assert_eq!(BASE64_URL.decode(&jwk.y)?.len(), 32);
        assert_eq!(BASE64_URL.decode(jwk.d.expose_secret())?.len(), 32);
        Ok(())
    }
}
