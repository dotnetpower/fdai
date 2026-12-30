// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Installation Ed25519 key custody for Lifecycle Agent.
//!
//! Sources (first match wins): `FDAI_AGENT_KEY_PKCS8_B64` (e.g. a Kubernetes Secret env),
//! then the on-disk PKCS#8 key file. A key is only generated on a genuine first boot; once an
//! installation has enrolled (enrollment marker or transition journal present) a missing key is
//! a hard error, because a silently regenerated key would be rejected by Lifecycle Hub and lose
//! replay protection. `FDAI_AGENT_ALLOW_REKEY=1` explicitly opts into re-keying.

use crate::fs_atomic::write_private_atomic;
use fdai_http_runtime::base64::engine::general_purpose::STANDARD as B64;
use fdai_http_runtime::base64::Engine as _;
use fdai_http_runtime::ring::rand::SystemRandom;
use fdai_http_runtime::ring::signature::{Ed25519KeyPair, KeyPair as _};
use std::path::{Path, PathBuf};

pub const ENV_KEY_PKCS8_B64: &str = "FDAI_AGENT_KEY_PKCS8_B64";
pub const ENV_ALLOW_REKEY: &str = "FDAI_AGENT_ALLOW_REKEY";

#[derive(Clone, Debug, Default)]
pub struct KeySourceOptions {
    /// Base64 PKCS#8 key material supplied out-of-band (K8s Secret / Key Vault reference).
    pub env_pkcs8_b64: Option<String>,
    /// Explicit operator opt-in to generate a replacement key after enrollment.
    pub allow_rekey: bool,
    /// Transition journal whose presence proves this installation already operated.
    pub journal_path: Option<PathBuf>,
}

impl KeySourceOptions {
    #[must_use]
    pub fn from_env(journal_path: Option<PathBuf>) -> Self {
        Self {
            env_pkcs8_b64: std::env::var(ENV_KEY_PKCS8_B64)
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            allow_rekey: std::env::var(ENV_ALLOW_REKEY)
                .is_ok_and(|v| matches!(v.trim(), "1" | "true" | "yes")),
            journal_path,
        }
    }
}

/// Sidecar recording the enrolled public key; survives as proof of enrollment.
#[must_use]
pub fn enrollment_marker_path(key_file: &Path) -> PathBuf {
    let mut os = key_file.as_os_str().to_owned();
    os.push(".pub");
    PathBuf::from(os)
}

pub fn parse_pkcs8(bytes: &[u8], origin: &str) -> Result<Ed25519KeyPair, String> {
    Ed25519KeyPair::from_pkcs8(bytes)
        .or_else(|_| Ed25519KeyPair::from_pkcs8_maybe_unchecked(bytes))
        .map_err(|_| format!("invalid PKCS#8 Ed25519 key in {origin}"))
}

fn decode_env_key(b64: &str) -> Result<Ed25519KeyPair, String> {
    let bytes = B64
        .decode(b64.trim())
        .map_err(|_| format!("{ENV_KEY_PKCS8_B64} is not valid base64"))?;
    parse_pkcs8(&bytes, ENV_KEY_PKCS8_B64)
}

fn public_b64(kp: &Ed25519KeyPair) -> String {
    B64.encode(kp.public_key().as_ref())
}

/// Generates a fresh key, persisting the PKCS#8 (0600, atomic) and the public-key marker.
pub fn generate_and_persist(key_file: &Path) -> Result<Ed25519KeyPair, String> {
    let rng = SystemRandom::new();
    let doc = Ed25519KeyPair::generate_pkcs8(&rng)
        .map_err(|_| String::from("failed to generate Ed25519 keypair"))?;
    write_private_atomic(key_file, doc.as_ref())?;
    let kp = parse_pkcs8(doc.as_ref(), "newly generated key")?;
    write_private_atomic(&enrollment_marker_path(key_file), public_b64(&kp).as_bytes())?;
    Ok(kp)
}

fn record_marker_if_missing(key_file: &Path, kp: &Ed25519KeyPair) {
    let marker = enrollment_marker_path(key_file);
    if !marker.exists() {
        let _ = write_private_atomic(&marker, public_b64(kp).as_bytes());
    }
}

/// Loads the installation key for the reconcile/daemon path (never silently re-keys).
pub fn load_installation_keypair(key_file: &Path, opts: &KeySourceOptions) -> Result<Ed25519KeyPair, String> {
    let marker = enrollment_marker_path(key_file);
    let enrolled_pub = std::fs::read_to_string(&marker).ok().map(|s| s.trim().to_string());
    if let Some(ref b64) = opts.env_pkcs8_b64 {
        let kp = decode_env_key(b64)?;
        if let Some(ref expected) = enrolled_pub {
            if !opts.allow_rekey && expected != &public_b64(&kp) {
                return Err(format!(
                    "{ENV_KEY_PKCS8_B64} public key does not match enrolled key recorded in {} \
                     (set {ENV_ALLOW_REKEY}=1 to re-key and re-enroll)",
                    marker.display()
                ));
            }
        }
        return Ok(kp);
    }
    if key_file.exists() {
        let bytes = std::fs::read(key_file)
            .map_err(|e| format!("failed to read installation key {}: {e}", key_file.display()))?;
        let kp = parse_pkcs8(&bytes, &key_file.display().to_string())?;
        record_marker_if_missing(key_file, &kp);
        return Ok(kp);
    }
    let journal_exists = opts.journal_path.as_deref().is_some_and(Path::exists);
    if (enrolled_pub.is_some() || journal_exists) && !opts.allow_rekey {
        return Err(format!(
            "installation key {} is missing but this installation is already enrolled \
             (enrollment marker or transition journal present); refusing to regenerate a key the \
             Hub would reject. Restore the key, provide {ENV_KEY_PKCS8_B64}, or set {ENV_ALLOW_REKEY}=1 \
             and re-enroll",
            key_file.display()
        ));
    }
    generate_and_persist(key_file)
}

/// Loads or generates the key for explicit `enroll` (an enrollment is an operator action).
pub fn load_or_generate_for_enrollment(key_file: Option<&Path>, env_pkcs8_b64: Option<&str>) -> Result<Ed25519KeyPair, String> {
    if let Some(b64) = env_pkcs8_b64.map(str::trim).filter(|s| !s.is_empty()) {
        return decode_env_key(b64);
    }
    match key_file {
        Some(path) if path.exists() => {
            let bytes = std::fs::read(path)
                .map_err(|e| format!("failed to read --key-file {}: {e}", path.display()))?;
            let kp = parse_pkcs8(&bytes, &path.display().to_string())?;
            record_marker_if_missing(path, &kp);
            Ok(kp)
        }
        Some(path) => generate_and_persist(path),
        None => {
            let rng = SystemRandom::new();
            let doc = Ed25519KeyPair::generate_pkcs8(&rng)
                .map_err(|_| String::from("failed to generate Ed25519 keypair"))?;
            parse_pkcs8(doc.as_ref(), "ephemeral key")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "fdai-keystore-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::create_dir_all(&d);
        d
    }

    #[test]
    fn first_boot_generates_then_reloads_same_key() -> Result<(), String> {
        let dir = tmp("first");
        let key = dir.join("agent.pkcs8");
        let opts = KeySourceOptions { journal_path: Some(dir.join("journal.json")), ..Default::default() };
        let a = load_installation_keypair(&key, &opts)?;
        let b = load_installation_keypair(&key, &opts)?;
        assert_eq!(public_b64(&a), public_b64(&b));
        assert!(enrollment_marker_path(&key).exists());
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn missing_key_after_enrollment_fails_closed_unless_rekey_allowed() -> Result<(), String> {
        let dir = tmp("enrolled");
        let key = dir.join("agent.pkcs8");
        let journal = dir.join("journal.json");
        std::fs::write(&journal, b"{}").map_err(|e| e.to_string())?;
        let opts = KeySourceOptions { journal_path: Some(journal), ..Default::default() };
        let err = load_installation_keypair(&key, &opts).err().unwrap_or_default();
        assert!(err.contains("already enrolled"), "{err}");
        assert!(!key.exists());
        let rekey = KeySourceOptions { allow_rekey: true, ..opts.clone() };
        assert!(load_installation_keypair(&key, &rekey).is_ok());
        // Marker alone (journal gone) is also proof of enrollment.
        std::fs::remove_file(&key).map_err(|e| e.to_string())?;
        let no_journal = KeySourceOptions::default();
        assert!(load_installation_keypair(&key, &no_journal).is_err());
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn env_key_is_used_and_must_match_enrolled_marker() -> Result<(), String> {
        let dir = tmp("env");
        let key = dir.join("agent.pkcs8");
        let rng = SystemRandom::new();
        let doc = Ed25519KeyPair::generate_pkcs8(&rng).map_err(|_| "gen")?;
        let b64 = B64.encode(doc.as_ref());
        let opts = KeySourceOptions { env_pkcs8_b64: Some(b64.clone()), ..Default::default() };
        let kp = load_installation_keypair(&key, &opts)?;
        assert!(!key.exists(), "env key must never be written to disk");
        write_private_atomic(&enrollment_marker_path(&key), b"different-key")?;
        assert!(load_installation_keypair(&key, &opts).is_err());
        write_private_atomic(&enrollment_marker_path(&key), public_b64(&kp).as_bytes())?;
        assert!(load_installation_keypair(&key, &opts).is_ok());
        assert!(load_installation_keypair(&key, &KeySourceOptions { env_pkcs8_b64: Some("!!".into()), ..Default::default() }).is_err());
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}
