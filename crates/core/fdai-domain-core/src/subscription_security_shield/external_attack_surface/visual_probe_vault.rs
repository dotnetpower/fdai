// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Stage 2 Zero-Credential Headless Chromium sandbox execution planner and RBAC-gated encrypted
//! screenshot retention vault with TTL and strict T0/T1 fact vs T2 visual pre-check separation.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use fdai_contracts::digest::sha256_hex_raw;
use fdai_contracts::external_attack_surface::AuthorizationScopePolicy;
use serde::{Deserialize, Serialize};

use crate::subscription_security_shield::external_attack_surface::scope_gate::validate_sandbox_probe_url;
use crate::subscription_security_shield::external_attack_surface::triage_and_reconcile::{
    cluster_visual_captures_by_hamming, VisualCaptureRef, VisualClusterGroup,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisualProbeJobSpec {
    pub job_id: String,
    pub target_url: String,
    pub resolved_ip: String,
    pub viewport_width: u16,
    pub viewport_height: u16,
    pub navigation_timeout_secs: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisualProbeExecutionPlan {
    pub job_id: String,
    pub validated_url: String,
    pub resolved_ip: String,
    pub chromium_args: Vec<String>,
    pub blocked_egress_cidrs: Vec<String>,
    pub zero_credential_enforced: bool,
    pub network_isolation_profile: String,
}

/// Builds a fail-closed Zero-Credential Headless Chromium execution plan after verifying both
/// the Authorization Scope Gate and SSRF/IMDS/RFC1918/NAT64/file:// URL guards.
pub fn build_zero_credential_chromium_plan(
    policy: &AuthorizationScopePolicy,
    spec: &VisualProbeJobSpec,
) -> Result<VisualProbeExecutionPlan, String> {
    let decision = validate_sandbox_probe_url(&spec.target_url, &spec.resolved_ip, policy);
    if !decision.is_allowed() {
        return Err(format!(
            "sandbox visual probe denied by SSRF/Scope Gate: {decision:?}"
        ));
    }
    let w = spec.viewport_width.clamp(800, 1920);
    let h = spec.viewport_height.clamp(600, 1200);
    let timeout_ms = u32::from(spec.navigation_timeout_secs.clamp(5, 30)) * 1_000;

    let chromium_args = vec![
        String::from("--headless=new"),
        String::from("--disable-gpu"),
        String::from("--incognito"),
        String::from("--no-first-run"),
        String::from("--disable-extensions"),
        String::from("--disable-background-networking"),
        String::from("--disable-sync"),
        String::from("--disable-default-apps"),
        String::from("--disable-dev-shm-usage"),
        String::from("--mute-audio"),
        String::from("--block-new-web-contents"),
        String::from("--js-flags=--max-old-space-size=256"),
        format!("--window-size={w},{h}"),
        format!("--virtual-time-budget={timeout_ms}"),
    ];

    Ok(VisualProbeExecutionPlan {
        job_id: spec.job_id.clone(),
        validated_url: spec.target_url.trim().to_string(),
        resolved_ip: spec.resolved_ip.trim().to_string(),
        chromium_args,
        blocked_egress_cidrs: vec![
            String::from("169.254.0.0/16"),
            String::from("127.0.0.0/8"),
            String::from("10.0.0.0/8"),
            String::from("172.16.0.0/12"),
            String::from("192.168.0.0/16"),
            String::from("100.64.0.0/10"),
            String::from("::1/128"),
            String::from("fe80::/10"),
            String::from("fc00::/7"),
            String::from("64:ff9b::/96"),
        ],
        zero_credential_enforced: true,
        network_isolation_profile: String::from("kata-zero-credential-public-egress-only"),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VisualVaultCallerRole {
    SecurityAdmin,
    IncidentResponder,
    Approver,
    Viewer,
    Anonymous,
}

impl VisualVaultCallerRole {
    #[must_use]
    pub fn can_read_visual_evidence(self) -> bool {
        matches!(self, Self::SecurityAdmin | Self::IncidentResponder | Self::Approver)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisualEvidenceMetadata {
    pub capture_id: String,
    pub host: String,
    pub url: String,
    pub dhash64: u64,
    /// Authoritative T0/T1 deterministic facts (HTTP status, headers, TLS, port).
    pub deterministic_t0_facts: Vec<String>,
    /// Explicitly separated T2 advisory visual pre-check signal (never promoted to CVE/T0 fact).
    pub visual_t2_precheck_signal: Option<String>,
    pub key_id: String,
    pub created_at_epoch_secs: u64,
    pub expires_at_epoch_secs: u64,
    pub plaintext_sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct EncryptedVisualRecord {
    meta: VisualEvidenceMetadata,
    nonce_hex: String,
    ciphertext: Vec<u8>,
    mac_hex: String,
}

fn xor_stream_transform(key_material: &[u8], nonce_hex: &str, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut counter: u64 = 0;
    for chunk in data.chunks(32) {
        let mut block_in = Vec::with_capacity(key_material.len() + nonce_hex.len() + 32);
        block_in.extend_from_slice(key_material);
        block_in.extend_from_slice(b"|easm-vault-stream|");
        block_in.extend_from_slice(nonce_hex.as_bytes());
        block_in.extend_from_slice(&counter.to_le_bytes());
        let pad_hex = sha256_hex_raw(&block_in);
        let pad_bytes = hex_to_bytes_32(&pad_hex);
        for (i, b) in chunk.iter().enumerate() {
            out.push(b ^ pad_bytes[i]);
        }
        counter = counter.saturating_add(1);
    }
    out
}

fn hex_to_bytes_32(hex: &str) -> [u8; 32] {
    let mut arr = [0u8; 32];
    let bytes = hex.as_bytes();
    for (i, slot) in arr.iter_mut().enumerate() {
        let hi = hex_nibble(bytes.get(i * 2).copied().unwrap_or(b'0'));
        let lo = hex_nibble(bytes.get(i * 2 + 1).copied().unwrap_or(b'0'));
        *slot = (hi << 4) | lo;
    }
    arr
}

fn hex_nibble(b: u8) -> u8 {
    match b {
        b'0'..=b'9' => b - b'0',
        b'a'..=b'f' => b - b'a' + 10,
        b'A'..=b'F' => b - b'A' + 10,
        _ => 0,
    }
}

fn ct_eq_bytes(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn compute_record_mac(
    key_material: &[u8],
    nonce_hex: &str,
    meta: &VisualEvidenceMetadata,
    ciphertext: &[u8],
) -> String {
    let aad = format!(
        "{}|{}|{}|{}|{}",
        meta.key_id, meta.capture_id, meta.host, meta.url, meta.expires_at_epoch_secs
    );
    let mut mac_in =
        Vec::with_capacity(key_material.len() + nonce_hex.len() + aad.len() + ciphertext.len() + 32);
    mac_in.extend_from_slice(key_material);
    mac_in.extend_from_slice(b"|easm-vault-mac-v2|");
    mac_in.extend_from_slice(nonce_hex.as_bytes());
    mac_in.extend_from_slice(b"|");
    mac_in.extend_from_slice(aad.as_bytes());
    mac_in.extend_from_slice(b"|");
    mac_in.extend_from_slice(ciphertext);
    sha256_hex_raw(&mac_in)
}

/// RBAC-gated, TTL-enforced, encrypted in-memory screenshot retention vault with `dHash64`
/// clustering and strict separation of T0/T1 facts from T2 visual pre-check signals.
pub struct EncryptedVisualEvidenceVault {
    key_id: String,
    key_material: Vec<u8>,
    default_ttl_secs: u64,
    max_entries: usize,
    write_seq: u64,
    records: BTreeMap<String, EncryptedVisualRecord>,
}

impl EncryptedVisualEvidenceVault {
    #[must_use]
    pub fn new(
        key_id: impl Into<String>,
        key_material: Vec<u8>,
        default_ttl_secs: u64,
        max_entries: usize,
    ) -> Self {
        Self {
            key_id: key_id.into(),
            key_material,
            default_ttl_secs: default_ttl_secs.clamp(60, 30 * 86_400),
            max_entries: max_entries.clamp(1, 2_048),
            write_seq: 0,
            records: BTreeMap::new(),
        }
    }

    pub fn evict_expired(&mut self, now_epoch_secs: u64) -> usize {
        let before = self.records.len();
        self.records
            .retain(|_, rec| rec.meta.expires_at_epoch_secs > now_epoch_secs);
        before.saturating_sub(self.records.len())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn store_capture(
        &mut self,
        capture_id: &str,
        host: &str,
        url: &str,
        dhash64: u64,
        deterministic_t0_facts: Vec<String>,
        visual_t2_precheck_signal: Option<String>,
        plaintext_png: &[u8],
        now_epoch_secs: u64,
        ttl_override_secs: Option<u64>,
    ) -> Result<VisualEvidenceMetadata, String> {
        if self.key_material.len() < 16 {
            return Err(String::from(
                "visual evidence vault key_material must be at least 16 bytes",
            ));
        }
        if plaintext_png.is_empty() {
            return Err(String::from("visual evidence payload must not be empty"));
        }
        self.evict_expired(now_epoch_secs);
        while self.records.len() >= self.max_entries {
            if let Some(oldest_key) = self
                .records
                .iter()
                .min_by_key(|(_, rec)| rec.meta.created_at_epoch_secs)
                .map(|(k, _)| k.clone())
            {
                self.records.remove(&oldest_key);
            } else {
                break;
            }
        }

        let ttl = ttl_override_secs
            .unwrap_or(self.default_ttl_secs)
            .clamp(60, 30 * 86_400);
        self.write_seq = self.write_seq.saturating_add(1);
        let plaintext_sha256 = sha256_hex_raw(plaintext_png);
        let nonce_seed = format!(
            "{capture_id}|{now_epoch_secs}|{}|{plaintext_sha256}",
            self.write_seq
        );
        let nonce_hex = sha256_hex_raw(nonce_seed.as_bytes())[..32].to_string();
        let ciphertext = xor_stream_transform(&self.key_material, &nonce_hex, plaintext_png);

        let meta = VisualEvidenceMetadata {
            capture_id: capture_id.to_string(),
            host: host.trim().to_ascii_lowercase(),
            url: url.trim().to_string(),
            dhash64,
            deterministic_t0_facts,
            visual_t2_precheck_signal,
            key_id: self.key_id.clone(),
            created_at_epoch_secs: now_epoch_secs,
            expires_at_epoch_secs: now_epoch_secs.saturating_add(ttl),
            plaintext_sha256,
        };
        let mac_hex = compute_record_mac(&self.key_material, &nonce_hex, &meta, &ciphertext);
        self.records.insert(
            capture_id.to_string(),
            EncryptedVisualRecord {
                meta: meta.clone(),
                nonce_hex,
                ciphertext,
                mac_hex,
            },
        );
        Ok(meta)
    }

    pub fn retrieve_capture(
        &mut self,
        caller_role: VisualVaultCallerRole,
        capture_id: &str,
        now_epoch_secs: u64,
    ) -> Result<(VisualEvidenceMetadata, Vec<u8>), String> {
        if !caller_role.can_read_visual_evidence() {
            return Err(String::from(
                "RBAC deny: caller role is not authorized to decrypt visual capture evidence",
            ));
        }
        self.evict_expired(now_epoch_secs);
        let rec = self
            .records
            .get(capture_id)
            .ok_or_else(|| format!("visual evidence '{capture_id}' not found or expired"))?;
        let expected_mac = compute_record_mac(
            &self.key_material,
            &rec.nonce_hex,
            &rec.meta,
            &rec.ciphertext,
        );
        if !ct_eq_bytes(expected_mac.as_bytes(), rec.mac_hex.as_bytes()) {
            return Err(String::from(
                "integrity check failed: encrypted visual evidence MAC mismatch",
            ));
        }
        let plaintext = xor_stream_transform(&self.key_material, &rec.nonce_hex, &rec.ciphertext);
        if sha256_hex_raw(&plaintext) != rec.meta.plaintext_sha256 {
            return Err(String::from(
                "integrity check failed: decrypted visual payload digest mismatch",
            ));
        }
        Ok((rec.meta.clone(), plaintext))
    }

    #[must_use]
    pub fn cluster_active_captures(
        &mut self,
        now_epoch_secs: u64,
        max_hamming_distance: u32,
    ) -> Vec<VisualClusterGroup> {
        self.evict_expired(now_epoch_secs);
        let refs: Vec<VisualCaptureRef> = self
            .records
            .values()
            .map(|r| VisualCaptureRef {
                observation_id: r.meta.capture_id.clone(),
                host: r.meta.host.clone(),
                dhash_64: r.meta.dhash64,
            })
            .collect();
        cluster_visual_captures_by_hamming(&refs, max_hamming_distance)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_contracts::external_attack_surface::AuthorizationScopePolicy;

    fn sample_policy() -> AuthorizationScopePolicy {
        AuthorizationScopePolicy {
            verified_domains: vec![String::from("contoso.example")],
            dns_txt_verified_domains: vec![String::from("contoso.example")],
            azure_arg_public_ips: vec![String::from("203.0.113.10")],
            azure_arg_fqdns: vec![String::from("login.contoso.example")],
            explicit_approved_cidrs_or_ips: vec![String::from("203.0.113.0/24")],
            max_requests_per_domain_per_min: 30,
        }
    }

    #[test]
    fn chromium_sandbox_plan_blocks_imds_nat64_file_and_allows_public_in_scope() {
        let policy = sample_policy();
        let bad_imds = VisualProbeJobSpec {
            job_id: String::from("j-imds"),
            target_url: String::from("http://169.254.169.254/metadata/instance"),
            resolved_ip: String::from("169.254.169.254"),
            viewport_width: 1280,
            viewport_height: 800,
            navigation_timeout_secs: 15,
        };
        assert!(build_zero_credential_chromium_plan(&policy, &bad_imds).is_err());

        let bad_nat64 = VisualProbeJobSpec {
            job_id: String::from("j-nat64"),
            target_url: String::from("https://login.contoso.example/"),
            resolved_ip: String::from("64:ff9b::169.254.169.254"),
            viewport_width: 1280,
            viewport_height: 800,
            navigation_timeout_secs: 15,
        };
        assert!(build_zero_credential_chromium_plan(&policy, &bad_nat64).is_err());

        let bad_file = VisualProbeJobSpec {
            job_id: String::from("j-file"),
            target_url: String::from("file:///etc/passwd"),
            resolved_ip: String::from("203.0.113.10"),
            viewport_width: 1280,
            viewport_height: 800,
            navigation_timeout_secs: 15,
        };
        assert!(build_zero_credential_chromium_plan(&policy, &bad_file).is_err());

        let ok_job = VisualProbeJobSpec {
            job_id: String::from("j-ok"),
            target_url: String::from("https://login.contoso.example/signin"),
            resolved_ip: String::from("203.0.113.10"),
            viewport_width: 1280,
            viewport_height: 800,
            navigation_timeout_secs: 15,
        };
        let plan = build_zero_credential_chromium_plan(&policy, &ok_job).expect("allowed public URL");
        assert!(plan.zero_credential_enforced);
        assert!(plan.chromium_args.iter().any(|a| a == "--incognito"));
        assert!(plan.blocked_egress_cidrs.iter().any(|c| c == "169.254.0.0/16"));
    }

    #[test]
    fn encrypted_visual_vault_enforces_rbac_ttl_and_clusters_dhash() {
        let mut vault = EncryptedVisualEvidenceVault::new(
            "kms-key-v1",
            b"fdai-test-vault-key-32-bytes-ok!".to_vec(),
            300,
            16,
        );
        let sample_png = b"\x89PNG\r\n\x1a\nFAKE_LOGIN_CAPTURE_PAYLOAD";
        vault
            .store_capture(
                "cap-1",
                "login.contoso.example",
                "https://login.contoso.example/",
                0xAAAA_5555_1111_2222,
                vec![String::from("http_status=200"), String::from("tls=TLSv1.3")],
                Some(String::from("legacy_password_form_visual_signal")),
                sample_png,
                1_000,
                Some(120),
            )
            .expect("store cap-1");
        vault
            .store_capture(
                "cap-2",
                "login2.contoso.example",
                "https://login2.contoso.example/",
                0xAAAA_5555_1111_2223,
                vec![String::from("http_status=200")],
                None,
                sample_png,
                1_005,
                Some(120),
            )
            .expect("store cap-2");

        assert!(vault
            .retrieve_capture(VisualVaultCallerRole::Viewer, "cap-1", 1_010)
            .is_err());

        let (meta, decrypted) = vault
            .retrieve_capture(VisualVaultCallerRole::SecurityAdmin, "cap-1", 1_010)
            .expect("authorized decrypt");
        assert_eq!(decrypted, sample_png);
        assert_eq!(meta.deterministic_t0_facts.len(), 2);
        assert!(meta.visual_t2_precheck_signal.is_some());

        let clusters = vault.cluster_active_captures(1_010, 4);
        assert_eq!(clusters.len(), 1);
        assert_eq!(clusters[0].member_observation_ids.len(), 2);

        assert!(vault
            .retrieve_capture(VisualVaultCallerRole::SecurityAdmin, "cap-1", 1_200)
            .is_err());
    }
}
