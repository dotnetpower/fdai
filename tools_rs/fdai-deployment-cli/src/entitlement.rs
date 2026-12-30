// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust cryptographic entitlement verifier and durable 30-day CLI trial engine for `fdaictl`.
//!
//! Security & licensing contract:
//! - Embedded Ed25519 upstream public key (`assets/trust/upstream-signing-key.pub`) via `include_bytes!`.
//! - If `FDAI_INTEGRITY_KEY` or `secrets/integrity-signing-key.pem` is present:
//!   - Verifies regular non-symlink file (and strict owner-only mode `0600` on Unix).
//!   - Parses PKCS#8 Ed25519 private key via `ring` and proves public key equality with the embedded key.
//!   - Any corrupt, mismatched, or unreadable present key FAILS CLOSED (never silently falls back to Trial).
//! - If `FDAI_LICENSE_TOKEN` or a local `license.token` file is present:
//!   - Verifies Ed25519 signature over canonical payload (`<b64url(payload)>.<b64url(sig)>`) and optional expiry.
//!   - Invalid or expired tokens FAIL CLOSED.
//! - If neither key nor license token exists:
//!   - Automatically initializes and enforces a durable 30-day Trial anchored to first activation time
//!     in the OS-standard per-user data directory (Linux XDG / Windows `%LOCALAPPDATA%`), with
//!     HMAC tamper detection and system clock regression protection (`ClockBlocked`).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static TRIAL_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine;
use ring::digest;
use ring::hmac;
use ring::signature::{Ed25519KeyPair, KeyPair, UnparsedPublicKey, ED25519};
use serde::{Deserialize, Serialize};

pub const TRIAL_DURATION_SECS: i64 = 30 * 86_400;
pub const MAX_CLOCK_REGRESSION_SECS: i64 = 300;
pub const TRIAL_STATE_SCHEMA_V1: &str = "fdai.cli-trial-state.v1";
pub const MAX_KEY_FILE_BYTES: u64 = 65_536;
pub const MAX_TOKEN_BYTES: usize = 8_192;

const EMBEDDED_UPSTREAM_PUBLIC_KEY_PEM: &[u8] =
    include_bytes!("../assets/trust/upstream-signing-key.pub");
const EMBEDDED_TRUST_CAPABILITIES_JSON: &[u8] =
    include_bytes!("../assets/trust/capabilities.json");
const EMBEDDED_BUNDLE_ROOT_PUB: &[u8] =
    include_bytes!("../assets/trust/deployment-bundle-root.pub");
const EMBEDDED_RELEASE_ROOT_PUB: &[u8] =
    include_bytes!("../assets/trust/deployment-release-root.pub");

/// Returns embedded trust asset summary `(count, total_bytes)` so standalone Windows/Linux binaries
/// can run `fdaictl verify-assets` without requiring a local source checkout.
pub fn verify_embedded_trust_assets() -> Result<(usize, usize), String> {
    let assets: [(&str, &[u8]); 4] = [
        ("capabilities.json", EMBEDDED_TRUST_CAPABILITIES_JSON),
        ("deployment-bundle-root.pub", EMBEDDED_BUNDLE_ROOT_PUB),
        ("deployment-release-root.pub", EMBEDDED_RELEASE_ROOT_PUB),
        ("upstream-signing-key.pub", EMBEDDED_UPSTREAM_PUBLIC_KEY_PEM),
    ];
    let mut total = 0_usize;
    for (name, bytes) in assets {
        if bytes.is_empty() {
            return Err(format!("embedded trust asset `{name}` is empty"));
        }
        total = total.saturating_add(bytes.len());
    }
    let _ = parse_ed25519_spki_pem_public_key(EMBEDDED_UPSTREAM_PUBLIC_KEY_PEM)?;
    Ok((assets.len(), total))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EntitlementMode {
    KeyHolder,
    Licensed,
    TrialActive,
    TrialExpired,
    TrialClockBlocked,
}

impl EntitlementMode {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::KeyHolder => "key-holder",
            Self::Licensed => "licensed",
            Self::TrialActive => "trial-active",
            Self::TrialExpired => "trial-expired",
            Self::TrialClockBlocked => "trial-clock-blocked",
        }
    }

    #[must_use]
    pub const fn allows_full_execution(self) -> bool {
        matches!(self, Self::KeyHolder | Self::Licensed | Self::TrialActive)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntitlementDecision {
    pub schema_version: String,
    pub mode: EntitlementMode,
    pub allows_execution: bool,
    pub source: String,
    pub license_id: Option<String>,
    pub activated_at_utc: Option<String>,
    pub expires_at_utc: Option<String>,
    pub days_remaining: Option<i64>,
    pub trial_state_path: Option<String>,
    pub notice: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct PersistedTrialState {
    schema_version: String,
    binding_digest: String,
    activated_at_unix_s: i64,
    expires_at_unix_s: i64,
    last_observed_at_unix_s: i64,
    revision: u64,
    clock_blocked: bool,
    integrity_mac: String,
}

#[derive(Clone, Debug, Deserialize)]
struct LicenseTokenPayload {
    schema_version: String,
    #[serde(default)]
    license_id: Option<String>,
    #[serde(default)]
    entitlement_id: Option<String>,
    #[serde(default)]
    not_before_unix_s: Option<i64>,
    #[serde(default)]
    not_after_unix_s: Option<i64>,
}

/// Configuration override struct enabling deterministic offline unit tests without mutating process env.
#[derive(Clone, Debug, Default)]
pub struct EntitlementResolveConfig {
    pub explicit_key_path: Option<PathBuf>,
    pub search_root: Option<PathBuf>,
    pub explicit_license_token: Option<String>,
    pub explicit_license_token_path: Option<PathBuf>,
    pub license_token_path: Option<PathBuf>,
    pub trial_state_path: Option<PathBuf>,
    pub public_key_pem_override: Option<Vec<u8>>,
    pub now_unix_s_override: Option<i64>,
    pub enforce_unix_0600: bool,
}

impl EntitlementResolveConfig {
    #[must_use]
    pub fn from_env() -> Self {
        let explicit_key_path = env::var("FDAI_INTEGRITY_KEY")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        let explicit_license_token = env::var("FDAI_LICENSE_TOKEN")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());
        let explicit_license_token_path = env::var("FDAI_LICENSE_TOKEN_PATH")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        let license_token_path = default_license_token_path();
        let trial_state_path = env::var("FDAI_TRIAL_STATE_PATH")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        let search_root = env::current_dir().ok();
        Self {
            explicit_key_path,
            search_root,
            explicit_license_token,
            explicit_license_token_path,
            license_token_path,
            trial_state_path,
            public_key_pem_override: None,
            now_unix_s_override: None,
            enforce_unix_0600: true,
        }
    }
}

/// Extract raw 32-byte Ed25519 public key from a standard SubjectPublicKeyInfo PEM block.
pub fn parse_ed25519_spki_pem_public_key(pem_bytes: &[u8]) -> Result<[u8; 32], String> {
    let der = decode_pem_der(pem_bytes, "PUBLIC KEY")?;
    const ED25519_SPKI_PREFIX: [u8; 12] = [
        0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
    ];
    if der.len() == 44 && der[..12] == ED25519_SPKI_PREFIX {
        let mut out = [0_u8; 32];
        out.copy_from_slice(&der[12..44]);
        return Ok(out);
    }
    Err(String::from("invalid Ed25519 SPKI public key DER structure"))
}

fn decode_pem_der(pem_bytes: &[u8], expected_label: &str) -> Result<Vec<u8>, String> {
    let text = std::str::from_utf8(pem_bytes)
        .map_err(|_| String::from("PEM input is not valid UTF-8"))?;
    let begin_marker = format!("-----BEGIN {expected_label}-----");
    let end_marker = format!("-----END {expected_label}-----");
    let mut in_block = false;
    let mut b64 = String::new();
    let mut saw_end = false;
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if !in_block {
            if line == begin_marker {
                in_block = true;
            }
            continue;
        }
        if line == end_marker {
            saw_end = true;
            break;
        }
        if !line.is_empty() {
            b64.push_str(line);
        }
    }
    if !in_block || !saw_end || b64.is_empty() {
        return Err(format!("missing valid PEM block for {expected_label}"));
    }
    STANDARD
        .decode(b64.as_bytes())
        .map_err(|_| format!("invalid base64 payload in PEM block for {expected_label}"))
}

fn verify_regular_private_file(path: &Path, enforce_unix_0600: bool) -> Result<Vec<u8>, String> {
    let meta = fs::symlink_metadata(path)
        .map_err(|e| format!("failed to inspect key file `{}`: {e}", path.display()))?;
    if meta.file_type().is_symlink() || !meta.file_type().is_file() {
        return Err(format!(
            "refusing non-regular or symlink key file `{}`",
            path.display()
        ));
    }
    if meta.len() == 0 || meta.len() > MAX_KEY_FILE_BYTES {
        return Err(format!(
            "key file `{}` size ({}) is out of allowed bounds (1..={MAX_KEY_FILE_BYTES})",
            path.display(),
            meta.len()
        ));
    }
    #[cfg(unix)]
    if enforce_unix_0600 {
        use std::os::unix::fs::PermissionsExt;
        let mode = meta.permissions().mode() & 0o777;
        if (mode & 0o077) != 0 {
            return Err(format!(
                "integrity key `{}` has overly broad permissions ({mode:04o}); restrict to 0600",
                path.display()
            ));
        }
    }
    #[cfg(not(unix))]
    let _ = enforce_unix_0600;

    fs::read(path).map_err(|e| format!("failed to read key file `{}`: {e}", path.display()))
}

fn discover_checkout_integrity_key(search_root: &Path) -> Option<PathBuf> {
    for anc in search_root.ancestors().take(16) {
        let candidate = anc.join("secrets").join("integrity-signing-key.pem");
        if fs::symlink_metadata(&candidate).is_ok() {
            return Some(candidate);
        }
    }
    None
}

fn verify_private_key_matches_public(
    key_path: &Path,
    expected_pub: &[u8; 32],
    enforce_unix_0600: bool,
) -> Result<(), String> {
    let raw = verify_regular_private_file(key_path, enforce_unix_0600)?;
    let der = decode_pem_der(&raw, "PRIVATE KEY")?;
    let pair = Ed25519KeyPair::from_pkcs8_maybe_unchecked(&der).map_err(|_| {
        format!(
            "integrity key `{}` is not a valid PKCS#8 Ed25519 private key",
            key_path.display()
        )
    })?;
    if pair.public_key().as_ref() != expected_pub {
        return Err(format!(
            "integrity key `{}` public key does not match the trusted upstream Ed25519 key (fail-closed)",
            key_path.display()
        ));
    }
    Ok(())
}

/// Sign a license token payload with an Ed25519 PKCS#8 keypair (used for testing & local token issuance).
pub fn sign_license_token_with_keypair(keypair: &Ed25519KeyPair, payload_json: &[u8]) -> String {
    let sig = keypair.sign(payload_json);
    format!(
        "{}.{}",
        URL_SAFE_NO_PAD.encode(payload_json),
        URL_SAFE_NO_PAD.encode(sig.as_ref())
    )
}

fn verify_signed_license_token(
    token: &str,
    expected_pub: &[u8; 32],
    now_unix_s: i64,
) -> Result<(String, Option<String>), String> {
    let trimmed = token.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_TOKEN_BYTES {
        return Err(String::from("license token is empty or exceeds maximum length"));
    }
    let Some((payload_b64, sig_b64)) = trimmed.split_once('.') else {
        return Err(String::from(
            "license token must have `<payload>.<signature>` format",
        ));
    };
    if sig_b64.contains('.') {
        return Err(String::from("license token has unexpected extra segments"));
    }
    let payload_bytes = URL_SAFE_NO_PAD
        .decode(payload_b64.as_bytes())
        .map_err(|_| String::from("license token payload is not valid base64url"))?;
    let sig_bytes = URL_SAFE_NO_PAD
        .decode(sig_b64.as_bytes())
        .map_err(|_| String::from("license token signature is not valid base64url"))?;
    let verifier = UnparsedPublicKey::new(&ED25519, expected_pub);
    verifier
        .verify(&payload_bytes, &sig_bytes)
        .map_err(|_| String::from("license token Ed25519 signature verification failed"))?;

    let payload: LicenseTokenPayload = serde_json::from_slice(&payload_bytes)
        .map_err(|e| format!("license token payload JSON invalid: {e}"))?;
    if payload.schema_version != "fdai.license.v1"
        && payload.schema_version != "fdai.installation-entitlement.v1"
    {
        return Err(format!(
            "unsupported license token schema `{}`",
            payload.schema_version
        ));
    }
    if let Some(nbf) = payload.not_before_unix_s {
        if now_unix_s < nbf {
            return Err(String::from(
                "license token is not yet valid (not_before in future)",
            ));
        }
    }
    let expires_utc = if let Some(exp) = payload.not_after_unix_s {
        if now_unix_s >= exp {
            return Err(format!(
                "license token expired at {}",
                unix_secs_to_iso_utc(exp)
            ));
        }
        Some(unix_secs_to_iso_utc(exp))
    } else {
        None
    };
    let id = payload
        .license_id
        .or(payload.entitlement_id)
        .unwrap_or_else(|| String::from("verified-entitlement"));
    Ok((id, expires_utc))
}

#[must_use]
pub fn default_trial_state_path() -> PathBuf {
    #[cfg(windows)]
    {
        if let Ok(local_app_data) = env::var("LOCALAPPDATA") {
            let trimmed = local_app_data.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed)
                    .join("FDAI")
                    .join("fdaictl")
                    .join("trial-state.json");
            }
        }
        if let Ok(profile) = env::var("USERPROFILE") {
            let trimmed = profile.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed)
                    .join("AppData")
                    .join("Local")
                    .join("FDAI")
                    .join("fdaictl")
                    .join("trial-state.json");
            }
        }
        env::temp_dir().join("fdai-fdaictl-trial-state.json")
    }
    #[cfg(not(windows))]
    {
        if let Ok(xdg) = env::var("XDG_DATA_HOME") {
            let trimmed = xdg.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed)
                    .join("fdai")
                    .join("fdaictl")
                    .join("trial-state.json");
            }
        }
        if let Ok(home) = env::var("HOME") {
            let trimmed = home.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed)
                    .join(".local")
                    .join("share")
                    .join("fdai")
                    .join("fdaictl")
                    .join("trial-state.json");
            }
        }
        env::temp_dir().join("fdai-fdaictl-trial-state.json")
    }
}

#[must_use]
pub fn default_license_token_path() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if let Ok(app_data) = env::var("APPDATA") {
            let trimmed = app_data.trim();
            if !trimmed.is_empty() {
                return Some(PathBuf::from(trimmed).join("FDAI").join("license.token"));
            }
        }
        env::var("USERPROFILE")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .map(|p| {
                PathBuf::from(p)
                    .join(".config")
                    .join("fdai")
                    .join("license.token")
            })
    }
    #[cfg(not(windows))]
    {
        if let Ok(xdg) = env::var("XDG_CONFIG_HOME") {
            let trimmed = xdg.trim();
            if !trimmed.is_empty() {
                return Some(PathBuf::from(trimmed).join("fdai").join("license.token"));
            }
        }
        env::var("HOME")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .map(|h| {
                PathBuf::from(h)
                    .join(".config")
                    .join("fdai")
                    .join("license.token")
            })
    }
}

fn read_deterministic_hostname() -> String {
    #[cfg(unix)]
    {
        for p in ["/proc/sys/kernel/hostname", "/etc/hostname"] {
            if let Ok(raw) = fs::read_to_string(p) {
                let trimmed = raw.trim();
                if !trimmed.is_empty() {
                    return trimmed.to_ascii_lowercase();
                }
            }
        }
    }
    env::var("HOSTNAME")
        .or_else(|_| env::var("COMPUTERNAME"))
        .ok()
        .map(|v| v.trim().to_ascii_lowercase())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| String::from("local-host"))
}

fn compute_local_binding_digest() -> String {
    let os = env::consts::OS;
    let arch = env::consts::ARCH;
    let user = env::var("USER")
        .or_else(|_| env::var("USERNAME"))
        .ok()
        .map(|v| v.trim().to_ascii_lowercase())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| String::from("local-user"));
    let host = read_deterministic_hostname();
    let seed = format!("fdai.cli-trial-binding.v1|{os}|{arch}|{user}|{host}");
    hex_encode(digest::digest(&digest::SHA256, seed.as_bytes()).as_ref())
}

fn compute_trial_state_mac(pub_key: &[u8; 32], st: &PersistedTrialState) -> String {
    let mac_key = hmac::Key::new(hmac::HMAC_SHA256, pub_key);
    let canonical = format!(
        "{}|{}|{}|{}|{}|{}|{}",
        st.schema_version,
        st.binding_digest,
        st.activated_at_unix_s,
        st.expires_at_unix_s,
        st.last_observed_at_unix_s,
        st.revision,
        st.clock_blocked
    );
    let tag = hmac::sign(&mac_key, canonical.as_bytes());
    hex_encode(tag.as_ref())
}

fn constant_time_str_eq(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0_u8;
    for (x, y) in a.bytes().zip(b.bytes()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn write_private_trial_state(path: &Path, state: &PersistedTrialState) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            format!(
                "failed to create trial directory `{}`: {e}",
                parent.display()
            )
        })?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
        }
    }
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() || !meta.file_type().is_file() {
            return Err(format!(
                "refusing to write trial state over non-regular/symlink path `{}`",
                path.display()
            ));
        }
    }
    let body = serde_json::to_string_pretty(state)
        .map_err(|e| format!("failed to serialize trial state: {e}"))?;
    let seq = TRIAL_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!("json.tmp.{}.{seq}", std::process::id()));
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)
            .map_err(|e| format!("failed to open temp trial state `{}`: {e}", tmp.display()))?;
        file.set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(|e| format!("failed to set 0600 on `{}`: {e}", tmp.display()))?;
        file.write_all(body.as_bytes())
            .map_err(|e| format!("failed to write temp trial state: {e}"))?;
    }
    #[cfg(not(unix))]
    {
        fs::write(&tmp, body.as_bytes())
            .map_err(|e| format!("failed to write temp trial state `{}`: {e}", tmp.display()))?;
    }
    #[cfg(windows)]
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("failed to commit trial state `{}`: {e}", path.display())
    })
}

fn current_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Resolve current CLI entitlement mode deterministically (KeyHolder -> Licensed -> 30-day Trial).
pub fn resolve_entitlement(cfg: &EntitlementResolveConfig) -> Result<EntitlementDecision, String> {
    let pub_pem = cfg
        .public_key_pem_override
        .as_deref()
        .unwrap_or(EMBEDDED_UPSTREAM_PUBLIC_KEY_PEM);
    let expected_pub = parse_ed25519_spki_pem_public_key(pub_pem)?;
    let now_unix_s = cfg.now_unix_s_override.unwrap_or_else(current_unix_secs);
    if now_unix_s <= 0 {
        return Err(String::from(
            "system UTC clock is invalid (<= 0); refusing to evaluate CLI entitlement (fail-closed)",
        ));
    }

    if let Some(ref explicit_path) = cfg.explicit_key_path {
        if !explicit_path.exists() {
            return Err(format!(
                "FDAI_INTEGRITY_KEY points to non-existent file `{}` (fail-closed)",
                explicit_path.display()
            ));
        }
        verify_private_key_matches_public(explicit_path, &expected_pub, cfg.enforce_unix_0600)?;
        return Ok(EntitlementDecision {
            schema_version: String::from("fdai.cli-entitlement-decision.v1"),
            mode: EntitlementMode::KeyHolder,
            allows_execution: true,
            source: String::from("integrity-signing-key-env"),
            license_id: Some(String::from("key-holder")),
            activated_at_utc: None,
            expires_at_utc: None,
            days_remaining: None,
            trial_state_path: None,
            notice: String::from(
                "Full CLI entitlement active (verified upstream Ed25519 key-holder).",
            ),
        });
    }

    if let Some(ref root) = cfg.search_root {
        if let Some(found_key) = discover_checkout_integrity_key(root) {
            verify_private_key_matches_public(&found_key, &expected_pub, cfg.enforce_unix_0600)?;
            return Ok(EntitlementDecision {
                schema_version: String::from("fdai.cli-entitlement-decision.v1"),
                mode: EntitlementMode::KeyHolder,
                allows_execution: true,
                source: String::from("secrets/integrity-signing-key.pem"),
                license_id: Some(String::from("key-holder")),
                activated_at_utc: None,
                expires_at_utc: None,
                days_remaining: None,
                trial_state_path: None,
                notice: String::from(
                    "Full CLI entitlement active (verified checkout Ed25519 key-holder).",
                ),
            });
        }
    }

    if let Some(ref token) = cfg.explicit_license_token {
        let (lic_id, exp_utc) = verify_signed_license_token(token, &expected_pub, now_unix_s)?;
        return Ok(EntitlementDecision {
            schema_version: String::from("fdai.cli-entitlement-decision.v1"),
            mode: EntitlementMode::Licensed,
            allows_execution: true,
            source: String::from("license-token-env"),
            license_id: Some(lic_id),
            activated_at_utc: None,
            expires_at_utc: exp_utc,
            days_remaining: None,
            trial_state_path: None,
            notice: String::from(
                "Full CLI entitlement active (verified Ed25519 signed license token).",
            ),
        });
    }
    if let Some(ref explicit_tok_path) = cfg.explicit_license_token_path {
        let meta = fs::symlink_metadata(explicit_tok_path).map_err(|e| {
            format!(
                "FDAI_LICENSE_TOKEN_PATH `{}` is unreadable or missing (fail-closed): {e}",
                explicit_tok_path.display()
            )
        })?;
        if meta.file_type().is_symlink() || !meta.file_type().is_file() {
            return Err(format!(
                "refusing non-regular or symlink FDAI_LICENSE_TOKEN_PATH `{}` (fail-closed)",
                explicit_tok_path.display()
            ));
        }
        // fdai-ignore: fdai-ql/rust-toctou-race reason=the user owns this file and its signature decides, not its path
        let token_str = fs::read_to_string(explicit_tok_path).map_err(|e| {
            format!(
                "failed to read FDAI_LICENSE_TOKEN_PATH `{}`: {e}",
                explicit_tok_path.display()
            )
        })?;
        let (lic_id, exp_utc) =
            verify_signed_license_token(&token_str, &expected_pub, now_unix_s)?;
        return Ok(EntitlementDecision {
            schema_version: String::from("fdai.cli-entitlement-decision.v1"),
            mode: EntitlementMode::Licensed,
            allows_execution: true,
            source: String::from("license-token-path-env"),
            license_id: Some(lic_id),
            activated_at_utc: None,
            expires_at_utc: exp_utc,
            days_remaining: None,
            trial_state_path: None,
            notice: String::from(
                "Full CLI entitlement active (verified signed license token from FDAI_LICENSE_TOKEN_PATH).",
            ),
        });
    }
    if let Some(ref tok_path) = cfg.license_token_path {
        if fs::symlink_metadata(tok_path).is_ok() {
            let meta = fs::symlink_metadata(tok_path).map_err(|e| {
                format!(
                    "failed to inspect license token `{}`: {e}",
                    tok_path.display()
                )
            })?;
            if meta.file_type().is_symlink() || !meta.file_type().is_file() {
                return Err(format!(
                    "refusing non-regular or symlink license token `{}`",
                    tok_path.display()
                ));
            }
            // fdai-ignore: fdai-ql/rust-toctou-race reason=the user owns this file and its signature decides, not its path
            let token_str = fs::read_to_string(tok_path).map_err(|e| {
                format!("failed to read license token `{}`: {e}", tok_path.display())
            })?;
            let (lic_id, exp_utc) =
                verify_signed_license_token(&token_str, &expected_pub, now_unix_s)?;
            return Ok(EntitlementDecision {
                schema_version: String::from("fdai.cli-entitlement-decision.v1"),
                mode: EntitlementMode::Licensed,
                allows_execution: true,
                source: String::from("license-token-file"),
                license_id: Some(lic_id),
                activated_at_utc: None,
                expires_at_utc: exp_utc,
                days_remaining: None,
                trial_state_path: None,
                notice: String::from(
                    "Full CLI entitlement active (verified local signed license token).",
                ),
            });
        }
    }

    let state_path = cfg
        .trial_state_path
        .clone()
        .unwrap_or_else(default_trial_state_path);
    let binding = compute_local_binding_digest();

    let mut state = if fs::symlink_metadata(&state_path).is_ok() {
        let meta = fs::symlink_metadata(&state_path).map_err(|e| {
            format!(
                "failed to inspect trial state `{}`: {e}",
                state_path.display()
            )
        })?;
        if meta.file_type().is_symlink() || !meta.file_type().is_file() {
            return Err(format!(
                "trial state `{}` is not a regular file (fail-closed)",
                state_path.display()
            ));
        }
        // fdai-ignore: fdai-ql/rust-toctou-race reason=the user owns this file, exchanging it gains nothing over editing it
        let raw = fs::read_to_string(&state_path).map_err(|e| {
            format!(
                "failed to read trial state `{}`: {e}",
                state_path.display()
            )
        })?;
        let parsed: PersistedTrialState = serde_json::from_str(&raw).map_err(|e| {
            format!(
                "corrupted trial state `{}` (fail-closed): {e}",
                state_path.display()
            )
        })?;
        if parsed.schema_version != TRIAL_STATE_SCHEMA_V1 {
            return Err(format!(
                "unsupported trial state schema `{}` (fail-closed)",
                parsed.schema_version
            ));
        }
        let expected_mac = compute_trial_state_mac(&expected_pub, &parsed);
        if !constant_time_str_eq(&parsed.integrity_mac, &expected_mac) {
            return Err(format!(
                "trial state integrity verification failed at `{}` (tampering detected; fail-closed)",
                state_path.display()
            ));
        }
        if !constant_time_str_eq(&parsed.binding_digest, &binding) {
            return Err(format!(
                "trial state at `{}` is bound to a different host/user identity (fail-closed)",
                state_path.display()
            ));
        }
        if parsed.activated_at_unix_s <= 0
            || parsed.expires_at_unix_s <= parsed.activated_at_unix_s
            || parsed.expires_at_unix_s.saturating_sub(parsed.activated_at_unix_s)
                > TRIAL_DURATION_SECS
            || parsed.last_observed_at_unix_s < parsed.activated_at_unix_s
        {
            return Err(format!(
                "trial state at `{}` violates timestamp invariants (fail-closed)",
                state_path.display()
            ));
        }
        parsed
    } else {
        let mut initial = PersistedTrialState {
            schema_version: String::from(TRIAL_STATE_SCHEMA_V1),
            binding_digest: binding,
            activated_at_unix_s: now_unix_s,
            expires_at_unix_s: now_unix_s.saturating_add(TRIAL_DURATION_SECS),
            last_observed_at_unix_s: now_unix_s,
            revision: 1,
            clock_blocked: false,
            integrity_mac: String::new(),
        };
        initial.integrity_mac = compute_trial_state_mac(&expected_pub, &initial);
        write_private_trial_state(&state_path, &initial)?;
        initial
    };

    let mut dirty = false;
    if now_unix_s + MAX_CLOCK_REGRESSION_SECS < state.last_observed_at_unix_s {
        if !state.clock_blocked {
            state.clock_blocked = true;
            state.revision = state.revision.saturating_add(1);
            dirty = true;
        }
    } else if now_unix_s >= state.last_observed_at_unix_s {
        if state.clock_blocked {
            state.clock_blocked = false;
            dirty = true;
        }
        if now_unix_s > state.last_observed_at_unix_s {
            state.last_observed_at_unix_s = now_unix_s;
            dirty = true;
        }
        if dirty {
            state.revision = state.revision.saturating_add(1);
        }
    }
    if dirty {
        state.integrity_mac = compute_trial_state_mac(&expected_pub, &state);
        write_private_trial_state(&state_path, &state)?;
    }

    let activated_utc = unix_secs_to_iso_utc(state.activated_at_unix_s);
    let expires_utc = unix_secs_to_iso_utc(state.expires_at_unix_s);
    let remaining_secs = state.expires_at_unix_s.saturating_sub(now_unix_s);
    let days_remaining = if remaining_secs > 0 {
        (remaining_secs + 86_399) / 86_400
    } else {
        0
    };

    let (mode, notice) = if state.clock_blocked {
        (
            EntitlementMode::TrialClockBlocked,
            String::from(
                "30-day CLI Trial is blocked due to system clock regression. Restore accurate UTC time or supply a verified license token / integrity signing key.",
            ),
        )
    } else if now_unix_s >= state.expires_at_unix_s {
        (
            EntitlementMode::TrialExpired,
            format!(
                "30-day CLI Trial expired on {expires_utc}. Supply a verified `secrets/integrity-signing-key.pem` or signed `FDAI_LICENSE_TOKEN` to continue full analysis."
            ),
        )
    } else {
        (
            EntitlementMode::TrialActive,
            format!(
                "30-day CLI Trial active ({days_remaining} day(s) remaining, expires {expires_utc})."
            ),
        )
    };

    Ok(EntitlementDecision {
        schema_version: String::from("fdai.cli-entitlement-decision.v1"),
        mode,
        allows_execution: mode.allows_full_execution(),
        source: String::from("local-30-day-trial"),
        license_id: None,
        activated_at_utc: Some(activated_utc),
        expires_at_utc: Some(expires_utc),
        days_remaining: Some(days_remaining),
        trial_state_path: Some(state_path.display().to_string()),
        notice,
    })
}

/// Gate function called before analysis/reporting commands (`log analyze`, `log interactive`, `report`, `analyze`).
pub fn enforce_active_entitlement(command_label: &str) -> Result<EntitlementDecision, String> {
    let cfg = EntitlementResolveConfig::from_env();
    let decision = resolve_entitlement(&cfg)?;
    if !decision.allows_execution {
        return Err(format!(
            "`fdaictl {command_label}` blocked ({}): {}",
            decision.mode.as_str(),
            decision.notice
        ));
    }
    Ok(decision)
}

const ENTITLEMENT_HELP: &str = "\
fdaictl entitlement - Inspect CLI license key / signed token / 30-day Trial state

Usage:
  fdaictl entitlement status [--output text|json]
  fdaictl entitlement --help
";

pub fn run_entitlement_cli(args: &[String]) -> Result<String, String> {
    if args.is_empty() || args.iter().any(|a| matches!(a.as_str(), "--help" | "-h" | "help")) {
        return Ok(String::from(ENTITLEMENT_HELP));
    }
    let rest = if args[0] == "status" {
        &args[1..]
    } else if args[0].starts_with('-') {
        args
    } else {
        return Err(format!(
            "unknown entitlement subcommand `{}` (expected `status`)",
            args[0]
        ));
    };
    let mut json_out = false;
    let mut i = 0_usize;
    while i < rest.len() {
        let arg = rest[i].as_str();
        if let Some(fmt) = arg.strip_prefix("--output=") {
            match fmt {
                "json" => json_out = true,
                "text" => json_out = false,
                other => {
                    return Err(format!(
                        "invalid --output value `{other}` (expected `text` or `json`)"
                    ))
                }
            }
            i += 1;
            continue;
        }
        match arg {
            "--output" => {
                i += 1;
                let Some(fmt) = rest.get(i).map(String::as_str) else {
                    return Err(String::from("--output requires `text` or `json`"));
                };
                match fmt {
                    "json" => json_out = true,
                    "text" => json_out = false,
                    other => {
                        return Err(format!(
                            "invalid --output value `{other}` (expected `text` or `json`)"
                        ))
                    }
                }
            }
            "--json" => json_out = true,
            other => {
                return Err(format!(
                    "unknown option `{other}` for `fdaictl entitlement status`"
                ))
            }
        }
        i += 1;
    }

    let decision = resolve_entitlement(&EntitlementResolveConfig::from_env())?;
    if json_out {
        serde_json::to_string_pretty(&decision)
            .map_err(|e| format!("failed to serialize entitlement status: {e}"))
    } else {
        let mut lines = vec![
            format!("Entitlement Mode : {}", decision.mode.as_str()),
            format!("Allows Execution : {}", decision.allows_execution),
            format!("Source           : {}", decision.source),
        ];
        if let Some(ref id) = decision.license_id {
            lines.push(format!("License ID       : {id}"));
        }
        if let Some(ref act) = decision.activated_at_utc {
            lines.push(format!("Activated (UTC)  : {act}"));
        }
        if let Some(ref exp) = decision.expires_at_utc {
            lines.push(format!("Expires (UTC)    : {exp}"));
        }
        if let Some(days) = decision.days_remaining {
            lines.push(format!("Days Remaining   : {days}"));
        }
        if let Some(ref p) = decision.trial_state_path {
            lines.push(format!("Trial State Path : {p}"));
        }
        lines.push(format!("Notice           : {}", decision.notice));
        Ok(lines.join("\n"))
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    const LUT: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(LUT[(b >> 4) as usize] as char);
        out.push(LUT[(b & 0x0f) as usize] as char);
    }
    out
}

/// Convert Unix epoch seconds to ISO-8601 UTC (`YYYY-MM-DDTHH:MM:SSZ`) using Howard Hinnant's algorithm.
#[must_use]
pub fn unix_secs_to_iso_utc(secs: i64) -> String {
    let clamped = secs.max(0) as u64;
    let days = (clamped / 86_400) as i64;
    let rem = clamped % 86_400;
    let hour = rem / 3600;
    let minute = (rem % 3600) / 60;
    let second = rem % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(month <= 2);

    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use ring::rand::SystemRandom;

    fn make_spki_pem(raw_pub: &[u8]) -> Vec<u8> {
        const PREFIX: [u8; 12] = [
            0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
        ];
        let mut der = Vec::with_capacity(44);
        der.extend_from_slice(&PREFIX);
        der.extend_from_slice(raw_pub);
        let b64 = STANDARD.encode(&der);
        format!("-----BEGIN PUBLIC KEY-----\n{b64}\n-----END PUBLIC KEY-----\n").into_bytes()
    }

    fn make_pkcs8_pem(pkcs8_der: &[u8]) -> Vec<u8> {
        let b64 = STANDARD.encode(pkcs8_der);
        let head = ["-----", "BEGIN PRIVATE ", "KEY-----"].concat();
        let foot = ["-----", "END PRIVATE ", "KEY-----"].concat();
        format!("{head}\n{b64}\n{foot}\n").into_bytes()
    }

    fn unique_tmp_dir(tag: &str) -> PathBuf {
        let p = env::temp_dir().join(format!(
            "fdai_entitlement_test_{tag}_{}_{}",
            std::process::id(),
            current_unix_secs()
        ));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn embedded_trust_assets_and_public_key_parse_cleanly() {
        let (count, bytes) = verify_embedded_trust_assets().expect("embedded trust assets valid");
        assert_eq!(count, 4);
        assert!(bytes > 100);
        let pk = parse_ed25519_spki_pem_public_key(EMBEDDED_UPSTREAM_PUBLIC_KEY_PEM)
            .expect("embedded upstream Ed25519 public key must parse");
        assert_eq!(pk.len(), 32);
    }

    #[test]
    fn key_holder_valid_key_succeeds_and_mismatched_key_fails_closed() {
        let rng = SystemRandom::new();
        let pkcs8_a = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let pair_a = Ed25519KeyPair::from_pkcs8(pkcs8_a.as_ref()).unwrap();
        let pub_pem_a = make_spki_pem(pair_a.public_key().as_ref());

        let pkcs8_b = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();

        let dir = unique_tmp_dir("keyholder");
        let secrets_dir = dir.join("secrets");
        fs::create_dir_all(&secrets_dir).unwrap();
        let key_path = secrets_dir.join("integrity-signing-key.pem");
        fs::write(&key_path, make_pkcs8_pem(pkcs8_a.as_ref())).unwrap();

        let cfg = EntitlementResolveConfig {
            search_root: Some(dir.clone()),
            public_key_pem_override: Some(pub_pem_a.clone()),
            trial_state_path: Some(dir.join("trial-state.json")),
            now_unix_s_override: Some(1_760_000_000),
            enforce_unix_0600: false,
            ..Default::default()
        };
        let dec = resolve_entitlement(&cfg).expect("matching key must activate KeyHolder");
        assert_eq!(dec.mode, EntitlementMode::KeyHolder);
        assert!(dec.allows_execution);

        fs::write(&key_path, make_pkcs8_pem(pkcs8_b.as_ref())).unwrap();
        let err = resolve_entitlement(&cfg).expect_err("mismatched key must fail closed");
        assert!(err.contains("does not match"));
        assert!(!dir.join("trial-state.json").exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn signed_license_token_verifies_and_rejects_forgery_and_expiry() {
        let rng = SystemRandom::new();
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let pub_pem = make_spki_pem(pair.public_key().as_ref());

        let payload = br#"{"schema_version":"fdai.license.v1","license_id":"lic-win-001","not_before_unix_s":1760000000,"not_after_unix_s":1765000000}"#;
        let token = sign_license_token_with_keypair(&pair, payload);

        let dir = unique_tmp_dir("token");
        let cfg = EntitlementResolveConfig {
            explicit_license_token: Some(token.clone()),
            public_key_pem_override: Some(pub_pem.clone()),
            trial_state_path: Some(dir.join("trial.json")),
            now_unix_s_override: Some(1_760_100_000),
            ..Default::default()
        };
        let dec = resolve_entitlement(&cfg).expect("valid license token must succeed");
        assert_eq!(dec.mode, EntitlementMode::Licensed);
        assert_eq!(dec.license_id.as_deref(), Some("lic-win-001"));

        let mut expired_cfg = cfg.clone();
        expired_cfg.now_unix_s_override = Some(1_765_000_001);
        let err_exp = resolve_entitlement(&expired_cfg).expect_err("expired token must fail");
        assert!(err_exp.contains("expired"));

        let mut forged_cfg = cfg;
        forged_cfg.explicit_license_token = Some(format!("{token}A"));
        assert!(resolve_entitlement(&forged_cfg).is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn keyless_30_day_trial_lifecycle_expiry_clock_regression_and_tamper_detection() {
        let dir = unique_tmp_dir("trial");
        let state_path = dir.join("trial-state.json");
        let base_t = 1_760_000_000_i64;

        let make_cfg = |now: i64| EntitlementResolveConfig {
            search_root: Some(dir.clone()),
            trial_state_path: Some(state_path.clone()),
            now_unix_s_override: Some(now),
            ..Default::default()
        };

        let d0 = resolve_entitlement(&make_cfg(base_t)).expect("day 0 trial active");
        assert_eq!(d0.mode, EntitlementMode::TrialActive);
        assert!(d0.allows_execution);
        assert_eq!(d0.days_remaining, Some(30));

        let d15 = resolve_entitlement(&make_cfg(base_t + 15 * 86_400)).expect("day 15 trial");
        assert_eq!(d15.mode, EntitlementMode::TrialActive);
        assert_eq!(d15.days_remaining, Some(15));
        assert_eq!(d15.activated_at_utc, d0.activated_at_utc);

        let d30 =
            resolve_entitlement(&make_cfg(base_t + TRIAL_DURATION_SECS)).expect("day 30 expired");
        assert_eq!(d30.mode, EntitlementMode::TrialExpired);
        assert!(!d30.allows_execution);
        assert_eq!(d30.days_remaining, Some(0));

        let d_back = resolve_entitlement(&make_cfg(base_t + 10 * 86_400)).expect("clock blocked");
        assert_eq!(d_back.mode, EntitlementMode::TrialClockBlocked);
        assert!(!d_back.allows_execution);

        let raw = fs::read_to_string(&state_path).unwrap();
        let tampered = raw.replace("\"clock_blocked\": true", "\"clock_blocked\": false");
        fs::write(&state_path, tampered).unwrap();
        let err = resolve_entitlement(&make_cfg(base_t + 86_400))
            .expect_err("tampered trial state must fail closed");
        assert!(err.contains("integrity verification failed"));

        // Foreign host binding_digest (even with valid MAC) MUST fail closed.
        let expected_pub = parse_ed25519_spki_pem_public_key(EMBEDDED_UPSTREAM_PUBLIC_KEY_PEM).unwrap();
        let mut foreign = PersistedTrialState {
            schema_version: String::from(TRIAL_STATE_SCHEMA_V1),
            binding_digest: String::from("0000000000000000000000000000000000000000000000000000000000000000"),
            activated_at_unix_s: base_t,
            expires_at_unix_s: base_t + TRIAL_DURATION_SECS,
            last_observed_at_unix_s: base_t,
            revision: 1,
            clock_blocked: false,
            integrity_mac: String::new(),
        };
        foreign.integrity_mac = compute_trial_state_mac(&expected_pub, &foreign);
        write_private_trial_state(&state_path, &foreign).unwrap();
        let foreign_err = resolve_entitlement(&make_cfg(base_t + 60))
            .expect_err("foreign host trial state must fail closed");
        assert!(foreign_err.contains("different host/user identity"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn clock_regression_recovers_on_utc_restore_without_extending_expiry_and_explicit_token_path_fails_closed() {
        let dir = unique_tmp_dir("clock_recover_and_token_path");
        let state_path = dir.join("trial-state.json");
        let base_t = 1_760_000_000_i64;
        let make_cfg = |now: i64| EntitlementResolveConfig {
            search_root: Some(dir.clone()),
            trial_state_path: Some(state_path.clone()),
            now_unix_s_override: Some(now),
            ..Default::default()
        };

        let d0 = resolve_entitlement(&make_cfg(base_t)).expect("day 0");
        assert_eq!(d0.mode, EntitlementMode::TrialActive);

        // Advance watermark to day 10, then regress clock to day 5 -> TrialClockBlocked.
        let d10 = resolve_entitlement(&make_cfg(base_t + 10 * 86_400)).expect("day 10");
        assert_eq!(d10.mode, EntitlementMode::TrialActive);
        let d_reg = resolve_entitlement(&make_cfg(base_t + 5 * 86_400)).expect("regressed");
        assert_eq!(d_reg.mode, EntitlementMode::TrialClockBlocked);
        assert!(!d_reg.allows_execution);

        // Restoring UTC clock back to day 10 recovers TrialActive while preserving original expires_at_utc.
        let d_rec = resolve_entitlement(&make_cfg(base_t + 10 * 86_400)).expect("recovered");
        assert_eq!(d_rec.mode, EntitlementMode::TrialActive);
        assert!(d_rec.allows_execution);
        assert_eq!(d_rec.expires_at_utc, d0.expires_at_utc);

        // Explicit missing FDAI_LICENSE_TOKEN_PATH must fail closed and never fall back to Trial.
        let missing_tok_cfg = EntitlementResolveConfig {
            search_root: Some(dir.clone()),
            explicit_license_token_path: Some(dir.join("missing.token")),
            trial_state_path: Some(dir.join("should-not-create.json")),
            now_unix_s_override: Some(base_t),
            ..Default::default()
        };
        let err = resolve_entitlement(&missing_tok_cfg).expect_err("missing explicit token path must fail closed");
        assert!(err.contains("FDAI_LICENSE_TOKEN_PATH"));
        assert!(!dir.join("should-not-create.json").exists());

        // Invalid system clock <= 0 must fail closed.
        assert!(resolve_entitlement(&make_cfg(0)).is_err());

        // Unknown entitlement subcommand fails clearly.
        let cli_err = run_entitlement_cli(&[String::from("bogus")]).expect_err("unknown subcommand");
        assert!(cli_err.contains("unknown entitlement subcommand"));

        let _ = fs::remove_dir_all(&dir);
    }
}
