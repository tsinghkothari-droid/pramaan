//! Native Ed25519 signing for Pramaan proof bundles.
//!
//! Pramaan's promise is "evidence, not vibes". A bundle that merely *claims* to
//! be signed is vibes. This module makes the claim real and offline-verifiable:
//! it produces a standard [DSSE] envelope over the bundle's in-toto Statement,
//! signed with an Ed25519 key, and verifies it back with strict Ed25519
//! verification. No network, no OIDC, no trusted third party required.
//!
//! The envelope and key material are intentionally interoperable with the
//! wider supply-chain ecosystem:
//!
//! * the envelope is a spec-pure DSSE v1 envelope with payload type
//!   `application/vnd.in-toto+json`, consumable by `cosign
//!   verify-blob-attestation`;
//! * public keys are emitted as SPKI PEM (`BEGIN PUBLIC KEY`) and private keys
//!   as PKCS#8 PEM (`BEGIN PRIVATE KEY`), the encodings cosign and OpenSSL
//!   expect.
//!
//! [DSSE]: https://github.com/secure-systems-lab/dsse/blob/master/protocol.md

use crate::{BundleError, Digest, Result};
use base64::engine::general_purpose::{
    STANDARD as BASE64_STANDARD, STANDARD_NO_PAD as BASE64_STANDARD_NO_PAD,
    URL_SAFE as BASE64_URL_SAFE, URL_SAFE_NO_PAD as BASE64_URL_SAFE_NO_PAD,
};
use base64::Engine;
use ed25519_dalek::pkcs8::spki::der::pem::LineEnding;
use ed25519_dalek::pkcs8::{DecodePrivateKey, EncodePrivateKey};
use ed25519_dalek::pkcs8::{DecodePublicKey, EncodePublicKey};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};

/// DSSE payload type for an in-toto Statement, per the in-toto attestation
/// spec. Signing this into the PAE prevents cross-protocol confusion.
pub const DSSE_PAYLOAD_TYPE: &str = "application/vnd.in-toto+json";
/// The DSSE v1 Pre-Authentication Encoding prefix.
pub const DSSE_PAE_PREFIX: &str = "DSSEv1";
pub const SIGNING_KEY_SCHEMA_VERSION: &str = "pramaan.signing_key.v1";
pub const PUBLIC_KEY_SCHEMA_VERSION: &str = "pramaan.public_key.v1";
pub const ALGORITHM_ED25519: &str = "ed25519";

const ED25519_SECRET_LEN: usize = 32;
const ED25519_PUBLIC_LEN: usize = 32;

/// A private signing key file (`pramaan-signing-key.json`).
///
/// This holds secret key material. Callers are responsible for restricting
/// filesystem permissions; the CLI writes it `0600`. `Debug` is implemented
/// by hand so the private key never leaks into a log or error message.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SigningKeyFile {
    pub schema_version: String,
    pub algorithm: String,
    pub key_id: String,
    pub public_key_b64: String,
    pub private_key_b64: String,
    pub created: String,
    pub warning: String,
}

impl std::fmt::Debug for SigningKeyFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SigningKeyFile")
            .field("schema_version", &self.schema_version)
            .field("algorithm", &self.algorithm)
            .field("key_id", &self.key_id)
            .field("public_key_b64", &self.public_key_b64)
            .field("private_key_b64", &"<redacted>")
            .field("created", &self.created)
            .finish_non_exhaustive()
    }
}

/// A public key file (`pramaan-signing-key.pub.json`) safe to share.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicKeyFile {
    pub schema_version: String,
    pub algorithm: String,
    pub key_id: String,
    pub public_key_b64: String,
    pub created: String,
}

/// A single DSSE signature entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DsseSignature {
    /// Opaque key hint. Pramaan uses `sha256:<hex of raw public key>`.
    pub keyid: String,
    /// Base64 (standard, padded) of the raw 64-byte Ed25519 signature.
    pub sig: String,
}

/// A DSSE v1 envelope. Field names/casing match the DSSE spec exactly so the
/// document round-trips through cosign and other DSSE tooling.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DsseEnvelope {
    /// Base64 (standard, padded) of the payload bytes.
    pub payload: String,
    #[serde(rename = "payloadType")]
    pub payload_type: String,
    pub signatures: Vec<DsseSignature>,
}

/// Freshly generated key material, in every encoding a caller may want.
pub struct GeneratedKeyPair {
    pub signing_key_file: SigningKeyFile,
    pub public_key_file: PublicKeyFile,
    /// PKCS#8 PEM of the private key (`BEGIN PRIVATE KEY`).
    pub private_key_pem: String,
    /// SPKI PEM of the public key (`BEGIN PUBLIC KEY`).
    pub public_key_pem: String,
    pub key_id: String,
}

/// Outcome of verifying a DSSE envelope's signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedEnvelope {
    pub key_id: String,
    pub payload: Vec<u8>,
}

/// Derive a stable, opaque DSSE keyid from raw public key bytes:
/// `sha256:<hex>`. This is a *hint*, never a trust root — verification always
/// checks the signature against actual key bytes.
pub fn key_id_for_public_key(public_key: &[u8]) -> String {
    Digest::sha256(public_key).prefixed()
}

/// DSSE v1 Pre-Authentication Encoding.
///
/// ```text
/// PAE(t, m) = "DSSEv1" SP LEN(t) SP t SP LEN(m) SP m
/// ```
///
/// `SP` is a single 0x20 byte and `LEN` is the ASCII-decimal UTF-8 byte length
/// with no leading zeros. Ed25519 signs this buffer directly (no pre-hash).
pub fn pae(payload_type: &str, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + payload_type.len() + 32);
    out.extend_from_slice(DSSE_PAE_PREFIX.as_bytes());
    out.push(b' ');
    out.extend_from_slice(payload_type.len().to_string().as_bytes());
    out.push(b' ');
    out.extend_from_slice(payload_type.as_bytes());
    out.push(b' ');
    out.extend_from_slice(payload.len().to_string().as_bytes());
    out.push(b' ');
    out.extend_from_slice(payload);
    out
}

/// Generate a new Ed25519 key pair from the OS CSPRNG.
pub fn generate_keypair(created: String) -> Result<GeneratedKeyPair> {
    let mut csprng = rand_core::OsRng;
    let signing_key = SigningKey::generate(&mut csprng);
    materialize_keypair(signing_key, created)
}

fn materialize_keypair(signing_key: SigningKey, created: String) -> Result<GeneratedKeyPair> {
    let verifying_key = signing_key.verifying_key();
    let public_key_bytes = verifying_key.to_bytes();
    let private_key_bytes = signing_key.to_bytes();
    let key_id = key_id_for_public_key(&public_key_bytes);

    let private_key_pem = signing_key
        .to_pkcs8_pem(LineEnding::LF)
        .map_err(|source| BundleError::Signing(format!("PKCS#8 PEM export failed: {source}")))?
        .to_string();
    let public_key_pem = verifying_key
        .to_public_key_pem(LineEnding::LF)
        .map_err(|source| BundleError::Signing(format!("SPKI PEM export failed: {source}")))?;

    let signing_key_file = SigningKeyFile {
        schema_version: SIGNING_KEY_SCHEMA_VERSION.to_string(),
        algorithm: ALGORITHM_ED25519.to_string(),
        key_id: key_id.clone(),
        public_key_b64: BASE64_STANDARD.encode(public_key_bytes),
        private_key_b64: BASE64_STANDARD.encode(private_key_bytes),
        created: created.clone(),
        warning: "SECRET KEY MATERIAL. Do not commit, share, or paste this file. \
                  Anyone with this key can forge Pramaan signatures."
            .to_string(),
    };
    let public_key_file = PublicKeyFile {
        schema_version: PUBLIC_KEY_SCHEMA_VERSION.to_string(),
        algorithm: ALGORITHM_ED25519.to_string(),
        key_id: key_id.clone(),
        public_key_b64: BASE64_STANDARD.encode(public_key_bytes),
        created,
    };

    Ok(GeneratedKeyPair {
        signing_key_file,
        public_key_file,
        private_key_pem,
        public_key_pem,
        key_id,
    })
}

fn decode_fixed<const N: usize>(b64: &str, what: &str) -> Result<[u8; N]> {
    let bytes = BASE64_STANDARD
        .decode(b64.trim())
        .map_err(|source| BundleError::Signing(format!("{what} is not valid base64: {source}")))?;
    bytes.try_into().map_err(|bytes: Vec<u8>| {
        BundleError::Signing(format!(
            "{what} must be {N} bytes, found {}",
            bytes.len()
        ))
    })
}

/// Decode base64 accepting either standard or URL-safe alphabets, padded or
/// not. The DSSE spec REQUIRES verifiers to accept both variants for `payload`
/// and `sig`, so envelope material must go through this, not a single engine.
fn b64_decode_any(value: &str, what: &str) -> Result<Vec<u8>> {
    let trimmed = value.trim();
    for engine in [
        &BASE64_STANDARD,
        &BASE64_URL_SAFE,
        &BASE64_STANDARD_NO_PAD,
        &BASE64_URL_SAFE_NO_PAD,
    ] {
        if let Ok(bytes) = engine.decode(trimmed) {
            return Ok(bytes);
        }
    }
    Err(BundleError::Signing(format!(
        "{what} is not valid standard or URL-safe base64"
    )))
}

impl SigningKeyFile {
    fn signing_key(&self) -> Result<SigningKey> {
        if self.algorithm != ALGORITHM_ED25519 {
            return Err(BundleError::Signing(format!(
                "unsupported signing algorithm {}",
                self.algorithm
            )));
        }
        let secret: [u8; ED25519_SECRET_LEN] =
            decode_fixed(&self.private_key_b64, "private_key_b64")?;
        Ok(SigningKey::from_bytes(&secret))
    }
}

impl PublicKeyFile {
    fn verifying_key(&self) -> Result<VerifyingKey> {
        if self.algorithm != ALGORITHM_ED25519 {
            return Err(BundleError::Signing(format!(
                "unsupported public key algorithm {}",
                self.algorithm
            )));
        }
        verifying_key_from_b64(&self.public_key_b64)
    }
}

fn verifying_key_from_b64(b64: &str) -> Result<VerifyingKey> {
    let public: [u8; ED25519_PUBLIC_LEN] = decode_fixed(b64, "public_key_b64")?;
    VerifyingKey::from_bytes(&public)
        .map_err(|source| BundleError::Signing(format!("invalid Ed25519 public key: {source}")))
}

/// Sign `payload` under `payload_type` with the given key, returning a
/// single-signature DSSE envelope.
pub fn sign_payload(
    signing_key_file: &SigningKeyFile,
    payload_type: &str,
    payload: &[u8],
) -> Result<DsseEnvelope> {
    let signing_key = signing_key_file.signing_key()?;
    let signature: Signature = signing_key.sign(&pae(payload_type, payload));
    Ok(DsseEnvelope {
        payload: BASE64_STANDARD.encode(payload),
        payload_type: payload_type.to_string(),
        signatures: vec![DsseSignature {
            keyid: signing_key_file.key_id.clone(),
            sig: BASE64_STANDARD.encode(signature.to_bytes()),
        }],
    })
}

/// Verify a DSSE envelope against a specific public key using strict Ed25519
/// verification (which rejects non-canonical signatures and small-order keys).
///
/// This checks the *cryptography only*. Callers remain responsible for pinning
/// which key they trust — a valid signature by an unknown key proves only that
/// *someone* signed it.
pub fn verify_envelope(
    envelope: &DsseEnvelope,
    verifying_key: &VerifyingKey,
) -> Result<VerifiedEnvelope> {
    if envelope.payload_type != DSSE_PAYLOAD_TYPE {
        return Err(BundleError::Signing(format!(
            "unexpected DSSE payloadType {}",
            envelope.payload_type
        )));
    }
    let payload = b64_decode_any(&envelope.payload, "envelope payload")?;
    let message = pae(&envelope.payload_type, &payload);

    let expected_key_id = key_id_for_public_key(&verifying_key.to_bytes());
    let mut last_error = "envelope has no signatures".to_string();
    for entry in &envelope.signatures {
        let sig_bytes: [u8; 64] = match b64_decode_any(&entry.sig, "signature")
            .and_then(|bytes| {
                bytes.try_into().map_err(|bytes: Vec<u8>| {
                    BundleError::Signing(format!("signature must be 64 bytes, found {}", bytes.len()))
                })
            }) {
            Ok(bytes) => bytes,
            Err(error) => {
                last_error = error.to_string();
                continue;
            }
        };
        let signature = Signature::from_bytes(&sig_bytes);
        match verifying_key.verify_strict(&message, &signature) {
            Ok(()) => {
                return Ok(VerifiedEnvelope {
                    key_id: expected_key_id,
                    payload,
                })
            }
            Err(error) => last_error = format!("signature {} did not verify: {error}", entry.keyid),
        }
    }
    Err(BundleError::Signing(format!(
        "no signature verified against key {expected_key_id}: {last_error}"
    )))
}

/// Verify an envelope against a raw base64 Ed25519 public key.
pub fn verify_envelope_with_public_key_b64(
    envelope: &DsseEnvelope,
    public_key_b64: &str,
) -> Result<VerifiedEnvelope> {
    let verifying_key = verifying_key_from_b64(public_key_b64)?;
    verify_envelope(envelope, &verifying_key)
}

/// Verify an envelope against a `PublicKeyFile`.
pub fn verify_envelope_with_public_key_file(
    envelope: &DsseEnvelope,
    key: &PublicKeyFile,
) -> Result<VerifiedEnvelope> {
    let verifying_key = key.verifying_key()?;
    verify_envelope(envelope, &verifying_key)
}

/// Load a public key for verification from either a `PublicKeyFile` JSON, a
/// `SigningKeyFile` JSON (public half only), or an SPKI PEM file's contents.
pub fn verifying_key_from_file_contents(contents: &str) -> Result<VerifyingKey> {
    let trimmed = contents.trim_start();
    if trimmed.starts_with("-----BEGIN") {
        return VerifyingKey::from_public_key_pem(contents.trim()).map_err(|source| {
            BundleError::Signing(format!("invalid SPKI PEM public key: {source}"))
        });
    }
    if let Ok(public) = serde_json::from_str::<PublicKeyFile>(contents) {
        return public.verifying_key();
    }
    if let Ok(signing) = serde_json::from_str::<SigningKeyFile>(contents) {
        return verifying_key_from_b64(&signing.public_key_b64);
    }
    Err(BundleError::Signing(
        "public key file is not a Pramaan key JSON or an SPKI PEM".to_string(),
    ))
}

/// Load a [`PublicKeyFile`] from either a Pramaan public-key JSON, the public
/// half of a signing-key JSON, or an SPKI PEM. Used to pin an expected key.
pub fn public_key_file_from_contents(contents: &str, created: String) -> Result<PublicKeyFile> {
    if let Ok(public) = serde_json::from_str::<PublicKeyFile>(contents) {
        // Validate the encoded bytes before trusting the file.
        public.verifying_key()?;
        return Ok(public);
    }
    let verifying_key = verifying_key_from_file_contents(contents)?;
    let public_key_bytes = verifying_key.to_bytes();
    Ok(PublicKeyFile {
        schema_version: PUBLIC_KEY_SCHEMA_VERSION.to_string(),
        algorithm: ALGORITHM_ED25519.to_string(),
        key_id: key_id_for_public_key(&public_key_bytes),
        public_key_b64: BASE64_STANDARD.encode(public_key_bytes),
        created,
    })
}

/// Load a signing key from either a `SigningKeyFile` JSON or a PKCS#8 PEM.
pub fn signing_key_from_file_contents(contents: &str, created: String) -> Result<SigningKeyFile> {
    let trimmed = contents.trim_start();
    if trimmed.starts_with("-----BEGIN") {
        let signing_key = SigningKey::from_pkcs8_pem(contents.trim()).map_err(|source| {
            BundleError::Signing(format!("invalid PKCS#8 PEM private key: {source}"))
        })?;
        return Ok(materialize_keypair(signing_key, created)?.signing_key_file);
    }
    let file: SigningKeyFile = serde_json::from_str(contents)
        .map_err(|source| BundleError::Signing(format!("invalid signing key JSON: {source}")))?;
    // Validate it decodes before handing it back.
    file.signing_key()?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixed_key() -> SigningKeyFile {
        // Deterministic 32-byte seed so tests are reproducible.
        let seed = [7u8; ED25519_SECRET_LEN];
        let signing_key = SigningKey::from_bytes(&seed);
        materialize_keypair(signing_key, "2026-07-04T00:00:00Z".to_string())
            .unwrap()
            .signing_key_file
    }

    #[test]
    fn pae_matches_dsse_spec_known_answer() {
        // The canonical example from the DSSE protocol spec.
        let encoded = pae("http://example.com/HelloWorld", b"hello world");
        assert_eq!(
            encoded,
            b"DSSEv1 29 http://example.com/HelloWorld 11 hello world".to_vec()
        );
    }

    #[test]
    fn pae_uses_byte_length_not_char_length() {
        // "é" is two UTF-8 bytes; LEN must count bytes.
        let encoded = pae("t", "é".as_bytes());
        assert_eq!(encoded, b"DSSEv1 1 t 2 \xc3\xa9".to_vec());
    }

    #[test]
    fn pae_matches_dsse_unicode_known_answer() {
        // From the go-securesystemslib DSSE test suite: "ಠ" is one code point
        // but three UTF-8 bytes, so LEN must be 3.
        let encoded = pae("http://example.com/HelloWorld", "ಠ".as_bytes());
        let mut want = b"DSSEv1 29 http://example.com/HelloWorld 3 ".to_vec();
        want.extend_from_slice("ಠ".as_bytes());
        assert_eq!(encoded, want);
    }

    #[test]
    fn verification_accepts_url_safe_base64() {
        // The DSSE spec REQUIRES verifiers to accept URL-safe base64 too.
        let key = fixed_key();
        let payload = b"\xfb\xff\xfe url-safe forces - and _ chars";
        let mut envelope = sign_payload(&key, DSSE_PAYLOAD_TYPE, payload).unwrap();
        let raw_payload = BASE64_STANDARD.decode(&envelope.payload).unwrap();
        let raw_sig = BASE64_STANDARD.decode(&envelope.signatures[0].sig).unwrap();
        envelope.payload = BASE64_URL_SAFE.encode(&raw_payload);
        envelope.signatures[0].sig = BASE64_URL_SAFE.encode(&raw_sig);
        let verifying_key = verifying_key_from_b64(&key.public_key_b64).unwrap();
        let verified = verify_envelope(&envelope, &verifying_key).unwrap();
        assert_eq!(verified.payload, payload.to_vec());
    }

    #[test]
    fn sign_then_verify_roundtrips() {
        let key = fixed_key();
        let payload = br#"{"_type":"https://in-toto.io/Statement/v1"}"#;
        let envelope = sign_payload(&key, DSSE_PAYLOAD_TYPE, payload).unwrap();
        let verifying_key = verifying_key_from_b64(&key.public_key_b64).unwrap();
        let verified = verify_envelope(&envelope, &verifying_key).unwrap();
        assert_eq!(verified.payload, payload.to_vec());
        assert_eq!(verified.key_id, key.key_id);
    }

    #[test]
    fn tampered_payload_fails_verification() {
        let key = fixed_key();
        let envelope = sign_payload(&key, DSSE_PAYLOAD_TYPE, b"original").unwrap();
        let mut tampered = envelope.clone();
        tampered.payload = BASE64_STANDARD.encode(b"tampered");
        let verifying_key = verifying_key_from_b64(&key.public_key_b64).unwrap();
        assert!(verify_envelope(&tampered, &verifying_key).is_err());
    }

    #[test]
    fn wrong_key_fails_verification() {
        let key = fixed_key();
        let envelope = sign_payload(&key, DSSE_PAYLOAD_TYPE, b"payload").unwrap();
        let attacker = materialize_keypair(
            SigningKey::from_bytes(&[9u8; ED25519_SECRET_LEN]),
            "2026-07-04T00:00:00Z".to_string(),
        )
        .unwrap();
        let attacker_key = verifying_key_from_b64(&attacker.signing_key_file.public_key_b64).unwrap();
        assert!(verify_envelope(&envelope, &attacker_key).is_err());
    }

    #[test]
    fn wrong_payload_type_is_rejected() {
        let key = fixed_key();
        let mut envelope = sign_payload(&key, DSSE_PAYLOAD_TYPE, b"payload").unwrap();
        envelope.payload_type = "application/octet-stream".to_string();
        let verifying_key = verifying_key_from_b64(&key.public_key_b64).unwrap();
        assert!(verify_envelope(&envelope, &verifying_key).is_err());
    }

    #[test]
    fn key_id_is_deterministic_and_binds_public_key() {
        let key = fixed_key();
        let recomputed = key_id_for_public_key(
            &decode_fixed::<ED25519_PUBLIC_LEN>(&key.public_key_b64, "public").unwrap(),
        );
        assert_eq!(key.key_id, recomputed);
        assert!(key.key_id.starts_with("sha256:"));
    }

    #[test]
    fn pem_roundtrips_through_loaders() {
        let generated = generate_keypair("2026-07-04T00:00:00Z".to_string()).unwrap();
        // Private PKCS#8 PEM -> signing key file -> sign.
        let from_pem =
            signing_key_from_file_contents(&generated.private_key_pem, "x".to_string()).unwrap();
        assert_eq!(from_pem.key_id, generated.key_id);
        let envelope = sign_payload(&from_pem, DSSE_PAYLOAD_TYPE, b"m").unwrap();
        // Public SPKI PEM -> verifying key -> verify.
        let verifying_key = verifying_key_from_file_contents(&generated.public_key_pem).unwrap();
        assert!(verify_envelope(&envelope, &verifying_key).is_ok());
    }
}
