//! Fail-closed cryptographic & boundary verifier for Lifecycle Hub signed upgrade Plans.

use fdai_http_runtime::base64::engine::general_purpose::STANDARD as B64;
use fdai_http_runtime::base64::Engine as _;
use fdai_http_runtime::ring::digest::{digest, SHA256};
use fdai_http_runtime::ring::signature::{UnparsedPublicKey, ED25519};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

pub const ALLOWED_STENCIL_ENV_KEYS: &[&str] = &[
    "FDAI_STENCIL_EDITION",
    "FDAI_STENCIL_ID",
    "FDAI_STENCIL_ENABLED_PANELS",
    "FDAI_STENCIL_ENFORCE_INACTIVE_MENUS",
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedUpgradePlan {
    pub plan_id: String,
    pub installation_id: String,
    pub sequence: u64,
    pub plan_type: String,
    pub target_release_id: String,
    #[serde(default)]
    pub target_release_digest: String,
    #[serde(default)]
    pub target_images: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_source_registry: Option<String>,
    #[serde(default)]
    pub target_schema_revision: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_edition: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub target_stencil_env: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entitlement_carrier_handoff: Option<Value>,
    pub source_state_digest: String,
    pub configuration_digest: String,
    pub hub_key_id: String,
    pub entity_ids: Vec<String>,
    pub expires_at: String,
    pub exact_plan_digest: String,
    pub signature: String,
}

/// Validates that every environment variable in a stencil plan belongs strictly to the
/// allowlisted `FDAI_STENCIL_*` surface and never weakens fail-closed menu enforcement.
pub fn validate_stencil_env_map(
    env: &BTreeMap<String, String>,
    expected_edition: Option<&str>,
) -> Result<(), PlanRejection> {
    for (k, v) in env {
        if !ALLOWED_STENCIL_ENV_KEYS.contains(&k.as_str()) {
            return Err(PlanRejection::new(
                "stencil_env_key_forbidden",
                format!("Environment key '{k}' is outside the allowed FDAI_STENCIL_* boundary"),
            ));
        }
        if v.len() > 8192 || v.bytes().any(|b| b < 0x20 || b == 0x7f) {
            return Err(PlanRejection::new(
                "stencil_env_value_invalid",
                format!("Environment key '{k}' contains invalid control characters or exceeds length"),
            ));
        }
        if k == "FDAI_STENCIL_ENFORCE_INACTIVE_MENUS" && v != "1" {
            return Err(PlanRejection::new(
                "stencil_enforcement_cannot_disable",
                "FDAI_STENCIL_ENFORCE_INACTIVE_MENUS must remain '1'",
            ));
        }
        if k == "FDAI_STENCIL_EDITION" {
            let Some(canon) = fdai_contracts::console_menu_catalog::normalize_edition_id(v) else {
                return Err(PlanRejection::new(
                    "target_edition_invalid",
                    format!("Unknown FDAI_STENCIL_EDITION '{v}'"),
                ));
            };
            if let Some(exp) = expected_edition {
                if canon != exp {
                    return Err(PlanRejection::new(
                        "stencil_edition_mismatch",
                        format!("FDAI_STENCIL_EDITION '{canon}' does not match target_edition '{exp}'"),
                    ));
                }
            }
        }
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub struct LocalEffectBoundary {
    pub installation_id: String,
    pub pinned_hub_key_id: String,
    pub pinned_hub_public_key_b64: String,
    pub allowed_entities: BTreeSet<String>,
    pub allowed_namespace: String,
    pub current_schema_revision: u64,
    pub last_applied_sequence: u64,
    pub require_target_images: bool,
    /// Additional trusted Hub signing keys (`key_id` -> base64 Ed25519 public key), e.g. the
    /// current + next key during Hub key rotation. The pinned key is always trusted.
    pub additional_trusted_hub_keys: BTreeMap<String, String>,
    /// Tolerated clock skew (seconds) when evaluating plan expiry.
    pub clock_skew_secs: u64,
}

pub const DEFAULT_CLOCK_SKEW_SECS: u64 = 120;
pub const MAX_CLOCK_SKEW_SECS: u64 = 900;

impl LocalEffectBoundary {
    /// Resolves the trusted public key for `key_id` from the pinned key or the rotation keyset.
    #[must_use]
    pub fn trusted_key_for(&self, key_id: &str) -> Option<&str> {
        if key_id == self.pinned_hub_key_id && !self.pinned_hub_public_key_b64.trim().is_empty() {
            return Some(self.pinned_hub_public_key_b64.as_str());
        }
        self.additional_trusted_hub_keys
            .get(key_id)
            .map(String::as_str)
            .filter(|k| !k.trim().is_empty())
    }
}

/// Parses `FDAI_AGENT_HUB_PUBLIC_KEYS` (`kid=b64,kid2=b64`) into a validated keyset.
pub fn parse_trusted_hub_keyset(raw: &str) -> Result<BTreeMap<String, String>, String> {
    let mut out = BTreeMap::new();
    for entry in raw.split([',', ';']).map(str::trim).filter(|e| !e.is_empty()) {
        let Some((kid, key)) = entry.split_once('=') else {
            return Err(format!("trusted hub key entry '{entry}' must be key_id=base64"));
        };
        let (kid, key) = (kid.trim(), key.trim());
        let valid_kid = !kid.is_empty()
            && kid.len() <= 128
            && kid.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'));
        if !valid_kid {
            return Err(format!("invalid trusted hub key id '{kid}'"));
        }
        // base64 values may themselves end in '=' padding; split_once keeps the remainder intact.
        let decoded = B64.decode(key).map_err(|_| format!("trusted hub key '{kid}' is not base64"))?;
        if decoded.len() != 32 {
            return Err(format!("trusted hub key '{kid}' must be a 32-byte Ed25519 public key"));
        }
        out.insert(kid.to_string(), key.to_string());
    }
    Ok(out)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanRejection {
    pub reason_code: &'static str,
    pub detail: String,
}

impl PlanRejection {
    #[must_use]
    pub fn new(reason_code: &'static str, detail: impl Into<String>) -> Self {
        Self {
            reason_code,
            detail: detail.into(),
        }
    }
}

#[must_use]
pub fn sha256_hex(data: &[u8]) -> String {
    let dg = digest(&SHA256, data);
    let mut out = String::with_capacity(64);
    for b in dg.as_ref() {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

#[must_use]
pub fn canonical_json_bytes(val: &Value) -> Vec<u8> {
    fn write_canon(v: &Value, buf: &mut String) {
        match v {
            Value::Null => buf.push_str("null"),
            Value::Bool(b) => buf.push_str(if *b { "true" } else { "false" }),
            Value::Number(n) => buf.push_str(&n.to_string()),
            Value::String(s) => {
                if let Ok(encoded) = serde_json::to_string(s) {
                    buf.push_str(&encoded);
                }
            }
            Value::Array(arr) => {
                buf.push('[');
                for (i, item) in arr.iter().enumerate() {
                    if i > 0 {
                        buf.push(',');
                    }
                    write_canon(item, buf);
                }
                buf.push(']');
            }
            Value::Object(map) => {
                buf.push('{');
                let mut keys: Vec<&String> = map.keys().collect();
                keys.sort();
                for (i, k) in keys.iter().enumerate() {
                    if i > 0 {
                        buf.push(',');
                    }
                    if let Ok(ek) = serde_json::to_string(k) {
                        buf.push_str(&ek);
                    }
                    buf.push(':');
                    if let Some(val) = map.get(*k) {
                        write_canon(val, buf);
                    }
                }
                buf.push('}');
            }
        }
    }
    let mut out = String::new();
    write_canon(val, &mut out);
    out.into_bytes()
}

#[must_use]
pub fn is_valid_sha256_digest(s: &str) -> bool {
    s.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    })
}

#[must_use]
pub fn is_valid_component_slug(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b.len() <= 63
        && b[0].is_ascii_lowercase()
        && b.iter().all(|&c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

#[must_use]
pub fn is_valid_k8s_namespace(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b.len() <= 63
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && (b[b.len() - 1].is_ascii_lowercase() || b[b.len() - 1].is_ascii_digit())
        && b.iter().all(|&c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

#[must_use]
pub fn parse_rfc3339_to_unix(s: &str) -> Option<u64> {
    let bytes = s.as_bytes();
    if bytes.len() < 20 || bytes[4] != b'-' || bytes[7] != b'-' || (bytes[10] != b'T' && bytes[10] != b't') {
        return None;
    }
    let y: i64 = s.get(0..4)?.parse().ok()?;
    let m: u32 = s.get(5..7)?.parse().ok()?;
    let d: u32 = s.get(8..10)?.parse().ok()?;
    let hh: u64 = s.get(11..13)?.parse().ok()?;
    let mm: u64 = s.get(14..16)?.parse().ok()?;
    let ss: u64 = s.get(17..19)?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || hh > 23 || mm > 59 || ss > 60 {
        return None;
    }
    let y_adj = if m <= 2 { y - 1 } else { y };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = (y_adj - era * 400) as u64;
    let mp = if m > 2 { m - 3 } else { m + 9 } as u64;
    let doy = (153 * mp + 2) / 5 + u64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe as i64 - 719_468;
    if days < 0 {
        return None;
    }
    Some((days as u64) * 86_400 + hh * 3_600 + mm * 60 + ss)
}

#[must_use]
pub fn canonical_unsigned_plan_bytes(plan: &SignedUpgradePlan) -> Vec<u8> {
    let mut payload = json!({
        "plan_id": plan.plan_id,
        "installation_id": plan.installation_id,
        "sequence": plan.sequence,
        "plan_type": plan.plan_type,
        "target_release_id": plan.target_release_id,
        "target_release_digest": plan.target_release_digest,
        "target_images": plan.target_images,
        "target_schema_revision": plan.target_schema_revision,
        "source_state_digest": plan.source_state_digest,
        "configuration_digest": plan.configuration_digest,
        "hub_key_id": plan.hub_key_id,
        "entity_ids": plan.entity_ids,
        "expires_at": plan.expires_at,
    });
    if let (Some(ref src_reg), Some(obj)) = (&plan.target_source_registry, payload.as_object_mut()) {
        obj.insert(String::from("target_source_registry"), Value::String(src_reg.clone()));
    }
    if let (Some(ref ed), Some(obj)) = (&plan.target_edition, payload.as_object_mut()) {
        obj.insert(String::from("target_edition"), Value::String(ed.clone()));
    }
    if !plan.target_stencil_env.is_empty() {
        if let Some(obj) = payload.as_object_mut() {
            obj.insert(String::from("target_stencil_env"), json!(plan.target_stencil_env));
        }
    }
    if let (Some(ref handoff), Some(obj)) = (&plan.entitlement_carrier_handoff, payload.as_object_mut()) {
        obj.insert(String::from("entitlement_carrier_handoff"), handoff.clone());
    }
    canonical_json_bytes(&payload)
}

#[must_use]
pub fn verify_ed25519_b64(pub_b64: &str, msg: &[u8], sig_b64: &str) -> bool {
    let (Ok(pk), Ok(sig)) = (B64.decode(pub_b64.trim()), B64.decode(sig_b64.trim())) else {
        return false;
    };
    UnparsedPublicKey::new(&ED25519, &pk).verify(msg, &sig).is_ok()
}

/// Fail-closed verification of a Hub-signed upgrade Plan against local installation boundaries.
pub fn verify_signed_plan(
    plan: &SignedUpgradePlan,
    boundary: &LocalEffectBoundary,
    now_unix: u64,
) -> Result<(), PlanRejection> {
    if !is_valid_k8s_namespace(&boundary.allowed_namespace) {
        return Err(PlanRejection::new(
            "local_namespace_invalid",
            format!("Invalid local namespace '{}'", boundary.allowed_namespace),
        ));
    }
    if plan.installation_id != boundary.installation_id {
        return Err(PlanRejection::new(
            "plan_installation_mismatch",
            format!(
                "Plan targets '{}' but local installation is '{}'",
                plan.installation_id, boundary.installation_id
            ),
        ));
    }
    let Some(trusted_pub_b64) = boundary.trusted_key_for(&plan.hub_key_id) else {
        return Err(PlanRejection::new(
            "hub_key_id_mismatch",
            format!(
                "Plan hub_key_id '{}' is not the pinned '{}' nor in the trusted Hub keyset",
                plan.hub_key_id, boundary.pinned_hub_key_id
            ),
        ));
    };
    if !matches!(plan.plan_type.as_str(), "upgrade" | "edition-upgrade") {
        return Err(PlanRejection::new(
            "plan_type_unsupported",
            format!("Unsupported plan_type '{}'", plan.plan_type),
        ));
    }
    if plan.sequence <= boundary.last_applied_sequence {
        return Err(PlanRejection::new(
            "plan_sequence_replay",
            format!(
                "Plan sequence {} is not newer than last applied {}",
                plan.sequence, boundary.last_applied_sequence
            ),
        ));
    }
    let Some(exp_unix) = parse_rfc3339_to_unix(&plan.expires_at) else {
        return Err(PlanRejection::new(
            "plan_expiry_invalid",
            format!("Unparseable expires_at '{}'", plan.expires_at),
        ));
    };
    let skew = boundary.clock_skew_secs.min(MAX_CLOCK_SKEW_SECS);
    if exp_unix.saturating_add(skew) <= now_unix {
        return Err(PlanRejection::new(
            "plan_expired",
            format!("Plan expired at {}", plan.expires_at),
        ));
    }
    if plan.entity_ids.is_empty() {
        return Err(PlanRejection::new(
            "entity_outside_local_boundary",
            "Plan contains no target entity_ids",
        ));
    }
    if let Some(ref src_reg) = plan.target_source_registry {
        let valid_host = !src_reg.is_empty()
            && src_reg.len() <= 253
            && src_reg.contains('.')
            && src_reg
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':'));
        if !valid_host {
            return Err(PlanRejection::new(
                "source_registry_invalid",
                format!("Invalid target_source_registry '{src_reg}'"),
            ));
        }
    }
    for eid in &plan.entity_ids {
        if !boundary.allowed_entities.contains(eid) {
            return Err(PlanRejection::new(
                "entity_outside_local_boundary",
                format!("Entity '{eid}' is outside local allowed boundary"),
            ));
        }
    }
    if plan.plan_type == "edition-upgrade" {
        let Some(raw_ed) = plan.target_edition.as_deref() else {
            return Err(PlanRejection::new(
                "target_edition_missing",
                "edition-upgrade plan must declare target_edition",
            ));
        };
        let Some(canon_ed) = fdai_contracts::console_menu_catalog::normalize_edition_id(raw_ed) else {
            return Err(PlanRejection::new(
                "target_edition_invalid",
                format!("Unsupported target_edition '{raw_ed}'"),
            ));
        };
        if plan.target_stencil_env.is_empty() {
            return Err(PlanRejection::new(
                "target_stencil_env_missing",
                "edition-upgrade plan must carry allowlisted target_stencil_env entries",
            ));
        }
        validate_stencil_env_map(&plan.target_stencil_env, Some(canon_ed))?;
        if !plan.target_stencil_env.contains_key("FDAI_STENCIL_EDITION") {
            return Err(PlanRejection::new(
                "target_stencil_env_missing",
                "edition-upgrade plan must specify FDAI_STENCIL_EDITION",
            ));
        }
    } else {
        if boundary.require_target_images && plan.target_images.is_empty() {
            return Err(PlanRejection::new(
                "target_images_missing",
                "Plan carries no digest-pinned target_images",
            ));
        }
        if !plan.target_stencil_env.is_empty() {
            validate_stencil_env_map(&plan.target_stencil_env, plan.target_edition.as_deref())?;
        }
    }
    for (comp, dg) in &plan.target_images {
        if !is_valid_component_slug(comp) {
            return Err(PlanRejection::new(
                "image_component_invalid",
                format!("Invalid component slug '{comp}'"),
            ));
        }
        if !is_valid_sha256_digest(dg) {
            return Err(PlanRejection::new(
                "image_digest_invalid",
                format!("Component '{comp}' digest '{dg}' is not a valid sha256 digest"),
            ));
        }
    }
    if let Some(target_schema) = plan.target_schema_revision {
        if target_schema < boundary.current_schema_revision {
            return Err(PlanRejection::new(
                "schema_downgrade_blocked",
                format!(
                    "Target schema revision {target_schema} is below current {}",
                    boundary.current_schema_revision
                ),
            ));
        }
    }

    let canonical = canonical_unsigned_plan_bytes(plan);
    let computed_digest = sha256_hex(&canonical);
    if computed_digest != plan.exact_plan_digest {
        return Err(PlanRejection::new(
            "plan_payload_mismatch",
            format!(
                "Computed plan digest {computed_digest} != {}",
                plan.exact_plan_digest
            ),
        ));
    }
    if !verify_ed25519_b64(trusted_pub_b64, &canonical, &plan.signature) {
        return Err(PlanRejection::new(
            "plan_signature_invalid",
            "Hub Ed25519 signature verification failed",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod keyset_tests {
    use super::*;
    use fdai_http_runtime::ring::rand::SystemRandom;
    use fdai_http_runtime::ring::signature::{Ed25519KeyPair, KeyPair as _};

    fn keypair() -> Result<Ed25519KeyPair, String> {
        let doc = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).map_err(|_| "gen")?;
        Ed25519KeyPair::from_pkcs8(doc.as_ref()).map_err(|_| String::from("kp"))
    }

    fn signed_plan(kp: &Ed25519KeyPair, kid: &str, expires_at: &str) -> SignedUpgradePlan {
        let mut plan = SignedUpgradePlan {
            plan_id: "plan-1".into(),
            installation_id: "inst-1".into(),
            sequence: 2,
            plan_type: "upgrade".into(),
            target_release_id: "0.6.0".into(),
            target_release_digest: "e".repeat(64),
            target_images: BTreeMap::from([("console-v1".into(), format!("sha256:{}", "1".repeat(64)))]),
            target_source_registry: None,
            target_schema_revision: Some(3),
            target_edition: None,
            target_stencil_env: BTreeMap::new(),
            entitlement_carrier_handoff: None,
            source_state_digest: "f".repeat(64),
            configuration_digest: "a".repeat(64),
            hub_key_id: kid.into(),
            entity_ids: vec!["inst-1-core".into()],
            expires_at: expires_at.into(),
            exact_plan_digest: String::new(),
            signature: String::new(),
        };
        let canon = canonical_unsigned_plan_bytes(&plan);
        plan.exact_plan_digest = sha256_hex(&canon);
        plan.signature = B64.encode(kp.sign(&canon).as_ref());
        plan
    }

    fn boundary(pinned: &Ed25519KeyPair, extra: BTreeMap<String, String>) -> LocalEffectBoundary {
        LocalEffectBoundary {
            installation_id: "inst-1".into(),
            pinned_hub_key_id: "hub-k1".into(),
            pinned_hub_public_key_b64: B64.encode(pinned.public_key().as_ref()),
            allowed_entities: BTreeSet::from(["inst-1-core".into()]),
            allowed_namespace: "fdai".into(),
            current_schema_revision: 1,
            last_applied_sequence: 1,
            require_target_images: true,
            additional_trusted_hub_keys: extra,
            clock_skew_secs: DEFAULT_CLOCK_SKEW_SECS,
        }
    }

    #[test]
    fn rotated_next_key_from_trusted_keyset_is_accepted_and_unknown_kid_rejected() -> Result<(), String> {
        let current = keypair()?;
        let next = keypair()?;
        let keyset_raw = format!("hub-k2={}", B64.encode(next.public_key().as_ref()));
        let keyset = parse_trusted_hub_keyset(&keyset_raw)?;
        let b = boundary(&current, keyset);
        assert!(verify_signed_plan(&signed_plan(&current, "hub-k1", "2099-01-01T00:00:00Z"), &b, 1_700_000_000).is_ok());
        assert!(verify_signed_plan(&signed_plan(&next, "hub-k2", "2099-01-01T00:00:00Z"), &b, 1_700_000_000).is_ok());
        // Key id bound to its own key: next key signing under the pinned id must fail.
        let cross = verify_signed_plan(&signed_plan(&next, "hub-k1", "2099-01-01T00:00:00Z"), &b, 1_700_000_000);
        assert_eq!(cross.err().map(|r| r.reason_code), Some("plan_signature_invalid"));
        let unknown = verify_signed_plan(&signed_plan(&next, "hub-k9", "2099-01-01T00:00:00Z"), &b, 1_700_000_000);
        assert_eq!(unknown.err().map(|r| r.reason_code), Some("hub_key_id_mismatch"));
        assert!(parse_trusted_hub_keyset("bad").is_err());
        assert!(parse_trusted_hub_keyset("k=AAAA").is_err());
        Ok(())
    }

    #[test]
    fn expiry_tolerates_bounded_clock_skew() -> Result<(), String> {
        let kp = keypair()?;
        let plan = signed_plan(&kp, "hub-k1", "2026-01-01T00:00:00Z");
        let exp = parse_rfc3339_to_unix("2026-01-01T00:00:00Z").ok_or("parse")?;
        let mut b = boundary(&kp, BTreeMap::new());
        assert!(verify_signed_plan(&plan, &b, exp + 60).is_ok(), "within default 120s skew");
        assert_eq!(verify_signed_plan(&plan, &b, exp + 121).err().map(|r| r.reason_code), Some("plan_expired"));
        b.clock_skew_secs = 0;
        assert_eq!(verify_signed_plan(&plan, &b, exp).err().map(|r| r.reason_code), Some("plan_expired"));
        b.clock_skew_secs = 10_000;
        assert_eq!(
            verify_signed_plan(&plan, &b, exp + MAX_CLOCK_SKEW_SECS + 1).err().map(|r| r.reason_code),
            Some("plan_expired"),
            "skew is capped"
        );
        Ok(())
    }
}
