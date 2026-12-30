// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use crate::base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use crate::ring::{
    digest::{digest, SHA256},
    signature::{Ed25519KeyPair, UnparsedPublicKey, ED25519},
};
use serde::{Deserialize, Serialize};

const ALPHABET: &[u8; 32] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
const SPKI_PREFIX: &[u8] = &[
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
];
pub const KEY_DOCUMENT_LIMIT: usize = 8192;

pub fn serial_origin(value: &str) -> Option<String> {
    let uri: crate::axum::http::Uri = value.trim().trim_end_matches('/').parse().ok()?;
    let authority = uri.authority()?;
    if uri.path() != "/" || uri.query().is_some() || authority.as_str().contains('@') {
        return None;
    }
    let host = authority.host().to_ascii_lowercase();
    let scheme = uri.scheme_str()?;
    let port = authority.port_u16();
    let loopback = matches!(host.as_str(), "localhost" | "127.0.0.1" | "[::1]");
    match (scheme, port, loopback) {
        ("https", None | Some(443), _) | ("http", None | Some(80), true) => {
            Some(format!("{scheme}://{host}"))
        }
        ("https", Some(port), _) | ("http", Some(port), true) if port != 0 => {
            Some(format!("{scheme}://{host}:{port}"))
        }
        _ => None,
    }
}

pub fn parse_ed25519_public_pem(pem: &str) -> Option<[u8; 32]> {
    let mut lines = pem.trim().lines();
    if lines.next()?.trim() != "-----BEGIN PUBLIC KEY-----"
        || lines.next_back()?.trim() != "-----END PUBLIC KEY-----"
    {
        return None;
    }
    let body: String = lines.map(str::trim).collect();
    let der = B64.decode(body).ok()?;
    der.strip_prefix(SPKI_PREFIX)?.try_into().ok()
}

pub fn normalize_serial(value: &str) -> Option<String> {
    if !value.is_ascii() || value.len() != 19 {
        return None;
    }
    let result = value.to_ascii_uppercase();
    result
        .bytes()
        .enumerate()
        .all(|(i, b)| {
            if matches!(i, 4 | 9 | 14) {
                b == b'-'
            } else {
                ALPHABET.contains(&b)
            }
        })
        .then_some(result)
}

pub fn key_fingerprint(key: &[u8; 32]) -> String {
    digest(&SHA256, key)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseKeyBinding {
    pub origin: String,
    pub serial: String,
    pub fingerprint_sha256: String,
    pub public_key_pem: String,
}

impl ReleaseKeyBinding {
    pub fn new(origin: &str, pem: &str) -> Option<Self> {
        let fingerprint_sha256 = key_fingerprint(&parse_ed25519_public_pem(pem)?);
        let input = format!("fdai-release-key-serial/v1\n{origin}\n{fingerprint_sha256}");
        let hash = digest(&SHA256, input.as_bytes());
        let mut serial = String::with_capacity(19);
        for i in 0..16 {
            if i != 0 && i % 4 == 0 {
                serial.push('-');
            }
            let bit = i * 5;
            let bytes = hash.as_ref();
            let pair = u16::from_be_bytes([bytes[bit / 8], bytes[bit / 8 + 1]]);
            serial.push(char::from(
                ALPHABET[usize::from((pair >> (11 - bit % 8)) & 31)],
            ));
        }
        Some(Self {
            origin: origin.into(),
            serial,
            fingerprint_sha256,
            public_key_pem: pem.into(),
        })
    }

    fn signed_message(&self) -> String {
        format!(
            "fdai-release-key-binding/v1\n{}\n{}\n{}",
            self.origin, self.serial, self.fingerprint_sha256
        )
    }

    pub fn sign(self, signer: &Ed25519KeyPair) -> SignedReleaseKeyBinding {
        let signature = B64.encode(signer.sign(self.signed_message().as_bytes()).as_ref());
        SignedReleaseKeyBinding {
            binding: self,
            signature,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SignedReleaseKeyBinding {
    pub binding: ReleaseKeyBinding,
    pub signature: String,
}

impl SignedReleaseKeyBinding {
    pub fn verify(
        &self,
        origin: &str,
        serial: &str,
        trusted_signer: &[u8; 32],
    ) -> Result<(), &'static str> {
        if self.binding.origin != origin {
            return Err("release_key_origin_mismatch");
        }

        if self.binding.serial != serial {
            return Err("release_key_serial_mismatch");
        }
        let expected = ReleaseKeyBinding::new(origin, &self.binding.public_key_pem)
            .ok_or("release_key_pem_invalid")?;
        if expected.fingerprint_sha256 != self.binding.fingerprint_sha256
            || expected.serial != serial
        {
            return Err("release_key_fingerprint_mismatch");
        }
        let signature = B64
            .decode(&self.signature)
            .map_err(|_| "release_key_binding_signature_invalid")?;
        UnparsedPublicKey::new(&ED25519, trusted_signer)
            .verify(self.binding.signed_message().as_bytes(), &signature)
            .map_err(|_| "release_key_binding_signature_invalid")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ring::signature::KeyPair as _;

    fn public_pem(bytes: &[u8]) -> String {
        let der = [SPKI_PREFIX, bytes].concat();
        format!(
            "-----BEGIN PUBLIC KEY-----\n{}\n-----END PUBLIC KEY-----\n",
            B64.encode(der)
        )
    }

    #[test]
    fn release_key_serial_requires_the_exact_pem_environment_and_pinned_signer(
    ) -> Result<(), &'static str> {
        let issuer = Ed25519KeyPair::from_seed_unchecked(&[23; 32]).map_err(|_| "issuer")?;
        let release = Ed25519KeyPair::from_seed_unchecked(&[47; 32]).map_err(|_| "release")?;
        let key = issuer
            .public_key()
            .as_ref()
            .try_into()
            .map_err(|_| "issuer length")?;
        let origin = "https://example.com";
        let pem = public_pem(release.public_key().as_ref());
        let binding = ReleaseKeyBinding::new(origin, &pem).ok_or("binding")?;
        let serial = binding.serial.clone();
        assert_eq!(
            normalize_serial(&serial.to_ascii_lowercase()).as_deref(),
            Some(serial.as_str())
        );
        assert!(normalize_serial("OOOO-0000-IIII-1111").is_none());
        let other = ReleaseKeyBinding::new("http://127.0.0.1:8022", &pem).ok_or("local")?;
        assert_ne!(serial, other.serial);
        let mut signed = binding.sign(&issuer);
        assert_eq!(signed.verify(origin, &serial, key), Ok(()));
        assert_eq!(
            signed.verify(origin, &other.serial, key),
            Err("release_key_serial_mismatch")
        );
        assert_eq!(
            signed.verify("http://127.0.0.1:8022", &serial, key),
            Err("release_key_origin_mismatch")
        );
        assert_eq!(
            signed.verify(origin, &serial, &[42; 32]),
            Err("release_key_binding_signature_invalid")
        );
        signed.binding.public_key_pem = public_pem(issuer.public_key().as_ref());
        assert_eq!(
            signed.verify(origin, &serial, key),
            Err("release_key_fingerprint_mismatch")
        );
        Ok(())
    }
}
