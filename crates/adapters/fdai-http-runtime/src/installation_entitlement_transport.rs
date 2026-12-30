// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Confidential transport for existing issuer-signed bytes. This codec does not verify
//! an entitlement, register trust, or grant authority.

use std::fmt;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use curve25519_dalek::montgomery::MontgomeryPoint;
use rand::SecureRandom as _;
use ring::{aead, digest, hkdf, rand};
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq as _;
use zeroize::Zeroizing;

pub const ENTITLEMENT_CARRIER_SCHEMA: &str = "fdai.lifecycle.entitlement-carrier.v1";
pub const ENTITLEMENT_CARRIER_PURPOSE: &str = "fdai.installation-entitlement.transport.v1";
pub const MAX_ENTITLEMENT_CARRIER_BYTES: usize = 16_384;
pub const MAX_ENTITLEMENT_TOKEN_BYTES: usize = 8192;
const TAG_BYTES: usize = 16;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EntitlementTransportError {
    InvalidBinding,
    InvalidTokenSize,
    InvalidCarrierSize,
    InvalidCarrier,
    RecipientMismatch,
    AuthenticationFailed,
    EncryptionFailed,
}

use EntitlementTransportError as Error;

impl fmt::Display for EntitlementTransportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidBinding => "entitlement recipient requires exact SHA-256 bindings",
            Self::InvalidTokenSize => "entitlement token is empty or exceeds 8192 bytes",
            Self::InvalidCarrierSize => "entitlement carrier is empty or exceeds 16384 bytes",
            Self::InvalidCarrier => "entitlement carrier is not canonical or has the wrong purpose",
            Self::RecipientMismatch => "entitlement carrier or key does not match its recipient",
            Self::AuthenticationFailed => "entitlement carrier authentication failed",
            Self::EncryptionFailed => "entitlement carrier encryption failed",
        })
    }
}

impl std::error::Error for EntitlementTransportError {}

/// Exact public digests for a recipient selected independently of the carrier.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EntitlementRecipient {
    installation_binding: String,
    deployment_binding: String,
    fingerprint: String,
}

impl EntitlementRecipient {
    /// Validate lowercase SHA-256 hex digests without inferring trust or key purpose.
    pub fn new(
        installation_binding: &str,
        deployment_binding: &str,
        fingerprint: &str,
    ) -> Result<Self, EntitlementTransportError> {
        if [installation_binding, deployment_binding, fingerprint]
            .into_iter()
            .any(|value| {
                value.len() != 64
                    || !value
                        .bytes()
                        .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            })
        {
            return Err(Error::InvalidBinding);
        }
        Ok(Self {
            installation_binding: installation_binding.into(),
            deployment_binding: deployment_binding.into(),
            fingerprint: fingerprint.into(),
        })
    }

    pub fn installation_binding(&self) -> &str {
        &self.installation_binding
    }

    pub fn deployment_binding(&self) -> &str {
        &self.deployment_binding
    }

    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }
}

/// Bind the raw public bytes of an independently provisioned X25519 encryption key.
pub fn entitlement_recipient(
    public_key: &[u8; 32],
    installation_binding: &str,
    deployment_binding: &str,
) -> Result<EntitlementRecipient, EntitlementTransportError> {
    let fingerprint: String = digest::digest(&digest::SHA256, public_key)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    EntitlementRecipient::new(installation_binding, deployment_binding, &fingerprint)
}

/// Derive the raw public key from independently provisioned X25519 private bytes.
pub fn entitlement_recipient_public_key(private_key: &[u8; 32]) -> [u8; 32] {
    MontgomeryPoint::mul_base_clamped(*private_key).to_bytes()
}

/// Public, unauthenticated metadata from a structurally valid v1 carrier.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EntitlementCarrierHeader {
    pub schema_version: &'static str,
    pub purpose: &'static str,
    pub recipient: EntitlementRecipient,
    pub ephemeral_public_key: [u8; 32],
    pub nonce: [u8; 12],
}

/// Inspect the bounded, canonical v1 carrier without authenticating its content.
pub fn inspect_entitlement_carrier(
    carrier: &[u8],
) -> Result<EntitlementCarrierHeader, EntitlementTransportError> {
    let (header, _, _) = parse_carrier(carrier)?;
    Ok(header)
}

/// Verify public structure and exact recipient scope, not AEAD or issuer authenticity.
pub fn verify_entitlement_carrier_header(
    carrier: &[u8],
    recipient: &EntitlementRecipient,
) -> Result<EntitlementCarrierHeader, EntitlementTransportError> {
    let header = inspect_entitlement_carrier(carrier)?;
    check_recipient(&header.recipient, recipient)?;
    Ok(header)
}

/// Seal bounded original bytes without verifying their issuer or eligibility.
pub fn seal_entitlement_token(
    token: &[u8],
    recipient: &EntitlementRecipient,
    public_key: &[u8; 32],
) -> Result<Vec<u8>, EntitlementTransportError> {
    check_token_size(token.len())?;
    check_recipient_key(recipient, public_key)?;

    let rng = rand::SystemRandom::new();
    let mut ephemeral_private_key = Zeroizing::new([0; 32]);
    let mut nonce = [0; 12];
    rng.fill(ephemeral_private_key.as_mut())
        .and_then(|_| rng.fill(&mut nonce))
        .map_err(|_| Error::EncryptionFailed)?;
    seal_with_material(token, recipient, public_key, &ephemeral_private_key, nonce)
}

/// Authenticate and open for the exact expected recipient; the returned bytes remain untrusted.
pub fn unseal_entitlement_token(
    carrier: &[u8],
    recipient: &EntitlementRecipient,
    private_key: &[u8; 32],
) -> Result<Vec<u8>, EntitlementTransportError> {
    let (header, wire, ciphertext) = parse_carrier(carrier)?;
    check_recipient(&header.recipient, recipient)?;
    let public_key = entitlement_recipient_public_key(private_key);
    check_recipient_key(recipient, &public_key)?;

    let key = derive_key(
        private_key,
        &header.ephemeral_public_key,
        &public_key,
        &header.ephemeral_public_key,
    )
    .map_err(|_| Error::AuthenticationFailed)?;
    let mut ciphertext = Zeroizing::new(ciphertext);
    let token = key
        .open_in_place(
            aead::Nonce::assume_unique_for_key(header.nonce),
            aead::Aad::from(wire.aad()?),
            &mut ciphertext,
        )
        .map_err(|_| Error::AuthenticationFailed)?;
    Ok(token.to_vec())
}

// Field order is the v1 lexicographic canonical JSON order, with ciphertext omitted for AAD.
#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct WireCarrier<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    ciphertext: Option<&'a str>,
    deployment_binding: &'a str,
    ephemeral_public_key: &'a str,
    installation_binding: &'a str,
    nonce: &'a str,
    purpose: &'a str,
    recipient_fingerprint: &'a str,
    schema_version: &'a str,
}

impl WireCarrier<'_> {
    fn aad(mut self) -> Result<Vec<u8>, EntitlementTransportError> {
        self.ciphertext = None;
        serde_json::to_vec(&self).map_err(|_| Error::InvalidCarrier)
    }
}

fn parse_carrier(
    carrier: &[u8],
) -> Result<(EntitlementCarrierHeader, WireCarrier<'_>, Vec<u8>), EntitlementTransportError> {
    check_carrier_size(carrier.len())?;
    let wire: WireCarrier<'_> =
        serde_json::from_slice(carrier).map_err(|_| Error::InvalidCarrier)?;
    let ciphertext = wire.ciphertext.ok_or(Error::InvalidCarrier)?;
    if wire.schema_version != ENTITLEMENT_CARRIER_SCHEMA
        || wire.purpose != ENTITLEMENT_CARRIER_PURPOSE
        || serde_json::to_vec(&wire).map_err(|_| Error::InvalidCarrier)? != carrier
    {
        return Err(Error::InvalidCarrier);
    }
    let header = EntitlementCarrierHeader {
        schema_version: ENTITLEMENT_CARRIER_SCHEMA,
        purpose: ENTITLEMENT_CARRIER_PURPOSE,
        recipient: EntitlementRecipient::new(
            wire.installation_binding,
            wire.deployment_binding,
            wire.recipient_fingerprint,
        )?,
        ephemeral_public_key: decode(wire.ephemeral_public_key)?
            .try_into()
            .map_err(|_| Error::InvalidCarrier)?,
        nonce: decode(wire.nonce)?
            .try_into()
            .map_err(|_| Error::InvalidCarrier)?,
    };
    let ciphertext = decode(ciphertext)?;
    if !(1 + TAG_BYTES..=MAX_ENTITLEMENT_TOKEN_BYTES + TAG_BYTES).contains(&ciphertext.len()) {
        return Err(Error::InvalidCarrier);
    }
    Ok((header, wire, ciphertext))
}

fn seal_with_material(
    token: &[u8],
    recipient: &EntitlementRecipient,
    public_key: &[u8; 32],
    ephemeral_private_key: &[u8; 32],
    nonce: [u8; 12],
) -> Result<Vec<u8>, EntitlementTransportError> {
    let ephemeral_public_key = entitlement_recipient_public_key(ephemeral_private_key);
    let mut wire = WireCarrier {
        ciphertext: None,
        deployment_binding: recipient.deployment_binding(),
        ephemeral_public_key: &URL_SAFE_NO_PAD.encode(ephemeral_public_key),
        installation_binding: recipient.installation_binding(),
        nonce: &URL_SAFE_NO_PAD.encode(nonce),
        purpose: ENTITLEMENT_CARRIER_PURPOSE,
        recipient_fingerprint: recipient.fingerprint(),
        schema_version: ENTITLEMENT_CARRIER_SCHEMA,
    };
    let key = derive_key(
        ephemeral_private_key,
        public_key,
        public_key,
        &ephemeral_public_key,
    )
    .map_err(|_| Error::EncryptionFailed)?;
    let mut ciphertext = Zeroizing::new(token.to_vec());
    key.seal_in_place_append_tag(
        aead::Nonce::assume_unique_for_key(nonce),
        aead::Aad::from(wire.aad()?),
        &mut *ciphertext,
    )
    .map_err(|_| Error::EncryptionFailed)?;
    let encoded = URL_SAFE_NO_PAD.encode(&*ciphertext);
    wire.ciphertext = Some(&encoded);
    let carrier = serde_json::to_vec(&wire).map_err(|_| Error::EncryptionFailed)?;
    check_carrier_size(carrier.len())?;
    Ok(carrier)
}

fn derive_key(
    private_key: &[u8; 32],
    peer_public_key: &[u8; 32],
    recipient_public_key: &[u8; 32],
    ephemeral_public_key: &[u8; 32],
) -> Result<aead::LessSafeKey, ring::error::Unspecified> {
    let shared = Zeroizing::new(
        MontgomeryPoint(*peer_public_key)
            .mul_clamped(*private_key)
            .to_bytes(),
    );
    // Reject non-contributory peers, as the legacy X25519 exchange does.
    if bool::from(shared.ct_eq(&[0; 32])) {
        return Err(ring::error::Unspecified);
    }
    let info: &[&[u8]] = &[
        ENTITLEMENT_CARRIER_PURPOSE.as_bytes(),
        b"\0",
        recipient_public_key,
        ephemeral_public_key,
    ];
    let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, &[]).extract(shared.as_ref());
    let okm = prk.expand(info, &aead::AES_256_GCM)?;
    Ok(aead::LessSafeKey::new(aead::UnboundKey::from(okm)))
}

fn check_recipient_key(
    recipient: &EntitlementRecipient,
    public_key: &[u8; 32],
) -> Result<(), EntitlementTransportError> {
    let actual = entitlement_recipient(
        public_key,
        recipient.installation_binding(),
        recipient.deployment_binding(),
    )?;
    check_recipient(&actual, recipient)
}

fn check_recipient(
    actual: &EntitlementRecipient,
    expected: &EntitlementRecipient,
) -> Result<(), EntitlementTransportError> {
    if actual != expected {
        return Err(Error::RecipientMismatch);
    }
    Ok(())
}

fn check_token_size(size: usize) -> Result<(), EntitlementTransportError> {
    if !(1..=MAX_ENTITLEMENT_TOKEN_BYTES).contains(&size) {
        return Err(Error::InvalidTokenSize);
    }
    Ok(())
}

fn check_carrier_size(size: usize) -> Result<(), EntitlementTransportError> {
    if !(1..=MAX_ENTITLEMENT_CARRIER_BYTES).contains(&size) {
        return Err(Error::InvalidCarrierSize);
    }
    Ok(())
}

fn decode(value: &str) -> Result<Vec<u8>, EntitlementTransportError> {
    URL_SAFE_NO_PAD
        .decode(value)
        .map_err(|_| Error::InvalidCarrier)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PRIVATE_KEY: [u8; 32] = [0x13; 32]; // Synthetic fixture, not an installation key.
    const TOKEN: &[u8] = b"legacy\0fixture\xff";
    // Archived Python codec at f603b317ad^; ephemeral private bytes [0x42; 32], nonce [0x37; 12].
    const LEGACY: &[u8] = concat!(
        r#"{"ciphertext":"fsYtok-EpEJh4P6ALzZmw3ddhqwTUCfRWRE0DfmCZA","#,
        r#""deployment_binding":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","#,
        r#""ephemeral_public_key":"EyxEK-AQ-9V-cmAzKKp25x_MwVA6riGTJ9FNnJmT9HI","#,
        r#""installation_binding":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","#,
        r#""nonce":"Nzc3Nzc3Nzc3Nzc3","purpose":"fdai.installation-entitlement.transport.v1","#,
        r#""recipient_fingerprint":"462fd7511e4af049415063635a32ef6621e06e90944a4c1d6717fd4c64d9f963","#,
        r#""schema_version":"fdai.lifecycle.entitlement-carrier.v1"}"#,
    ).as_bytes();

    fn test_recipient() -> EntitlementRecipient {
        entitlement_recipient(
            &entitlement_recipient_public_key(&PRIVATE_KEY),
            &"a".repeat(64),
            &"b".repeat(64),
        )
        .unwrap()
    }

    fn change(field: &str, value: &str) -> Vec<u8> {
        let mut wire: std::collections::BTreeMap<String, String> =
            serde_json::from_slice(LEGACY).unwrap();
        wire.insert(field.to_owned(), value.to_owned());
        serde_json::to_vec(&wire).unwrap()
    }

    #[test]
    fn interoperates_with_legacy_python_in_both_directions() {
        let recipient = test_recipient();
        let public_key = entitlement_recipient_public_key(&PRIVATE_KEY);
        let header = verify_entitlement_carrier_header(LEGACY, &recipient).unwrap();
        assert_eq!(header.recipient, recipient);
        assert_eq!(
            unseal_entitlement_token(LEGACY, &recipient, &PRIVATE_KEY).unwrap(),
            TOKEN
        );
        assert_eq!(
            seal_with_material(TOKEN, &recipient, &public_key, &[0x42; 32], [0x37; 12]).unwrap(),
            LEGACY,
        );
    }

    #[test]
    fn seals_original_bytes_at_both_token_bounds() {
        let recipient = test_recipient();
        let public_key = entitlement_recipient_public_key(&PRIVATE_KEY);
        for size in [1, MAX_ENTITLEMENT_TOKEN_BYTES] {
            let token = vec![0xff; size];
            let carrier = seal_entitlement_token(&token, &recipient, &public_key).unwrap();
            assert_eq!(
                unseal_entitlement_token(&carrier, &recipient, &PRIVATE_KEY).unwrap(),
                token
            );
        }
        for size in [0, MAX_ENTITLEMENT_TOKEN_BYTES + 1] {
            assert_eq!(
                seal_entitlement_token(&vec![0; size], &recipient, &public_key),
                Err(Error::InvalidTokenSize),
            );
        }
    }

    #[test]
    fn rejects_wrong_scope_key_and_purpose() {
        let recipient = test_recipient();
        let other_private_key = [0x24; 32];
        let other_public_key = entitlement_recipient_public_key(&other_private_key);
        assert_eq!(
            seal_entitlement_token(TOKEN, &recipient, &other_public_key),
            Err(Error::RecipientMismatch)
        );
        assert_eq!(
            unseal_entitlement_token(LEGACY, &recipient, &other_private_key),
            Err(Error::RecipientMismatch)
        );
        for field in [
            "installation_binding",
            "deployment_binding",
            "recipient_fingerprint",
        ] {
            let altered = change(field, &"c".repeat(64));
            assert_eq!(
                verify_entitlement_carrier_header(&altered, &recipient),
                Err(Error::RecipientMismatch)
            );
            assert_eq!(
                unseal_entitlement_token(&altered, &recipient, &PRIVATE_KEY),
                Err(Error::RecipientMismatch)
            );
        }
        for field in ["schema_version", "purpose"] {
            assert_eq!(
                inspect_entitlement_carrier(&change(field, "configuration")),
                Err(Error::InvalidCarrier)
            );
        }
    }

    #[test]
    fn authenticated_fields_and_ciphertext_cannot_be_modified() {
        let recipient = test_recipient();
        for (field, bytes) in [
            (
                "ephemeral_public_key",
                entitlement_recipient_public_key(&[0x25; 32]).to_vec(),
            ),
            ("ephemeral_public_key", vec![0; 32]),
            ("nonce", vec![0; 12]),
            ("ciphertext", vec![0; TOKEN.len() + TAG_BYTES]),
        ] {
            let altered = change(field, &URL_SAFE_NO_PAD.encode(bytes));
            assert!(verify_entitlement_carrier_header(&altered, &recipient).is_ok());
            assert_eq!(
                unseal_entitlement_token(&altered, &recipient, &PRIVATE_KEY),
                Err(Error::AuthenticationFailed)
            );
        }
        let low_order_public_key = [0; 32];
        let low_order_recipient =
            entitlement_recipient(&low_order_public_key, &"a".repeat(64), &"b".repeat(64)).unwrap();
        assert_eq!(
            seal_entitlement_token(TOKEN, &low_order_recipient, &low_order_public_key),
            Err(Error::EncryptionFailed)
        );
    }

    #[test]
    fn rejects_noncanonical_or_out_of_bounds_wire() {
        for carrier in [vec![], vec![0; MAX_ENTITLEMENT_CARRIER_BYTES + 1]] {
            assert_eq!(
                inspect_entitlement_carrier(&carrier),
                Err(Error::InvalidCarrierSize)
            );
        }
        for carrier in [
            [b" ", LEGACY].concat(),
            [b"{\"nonce\":\"Nzc3Nzc3Nzc3Nzc3\",", &LEGACY[1..]].concat(),
            change("unknown", "value"),
            change(
                "ephemeral_public_key",
                "EyxEK-AQ-9V-cmAzKKp25x_MwVA6riGTJ9FNnJmT9HI=",
            ),
            change(
                "ephemeral_public_key",
                "EyxEK-AQ-9V-cmAzKKp25x_MwVA6riGTJ9FNnJmT9HJ",
            ),
            change("ciphertext", &URL_SAFE_NO_PAD.encode([0; TAG_BYTES])),
            change(
                "ciphertext",
                &URL_SAFE_NO_PAD.encode(vec![0; MAX_ENTITLEMENT_TOKEN_BYTES + TAG_BYTES + 1]),
            ),
        ] {
            assert_eq!(
                inspect_entitlement_carrier(&carrier),
                Err(Error::InvalidCarrier)
            );
        }
    }
}
