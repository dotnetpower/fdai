//! Enterprise Code Security (ASPM) Pure-Rust Core Engine (`code_security_enterprise`).
//!
//! Covers all 5 Enterprise pillars deterministically with zero `unsafe`, zero panics,
//! zero `unwrap`/`expect`/`todo`, and strict FDAI constitutional invariants:
//! 1. Commit-to-commit Scan Diff & Honest Coverage Receipt (missing/failed scanner never yields Complete)
//! 2. Ontology Code-to-Cloud Runtime Reachability & `unless` mitigation guards
//! 3. 5-Axis Enterprise Priority (Severity × Confidence × KEV/EPSS × Exposure × SLA)
//! 4. Supply Chain SBOM/VEX/License blast-radius & zero-plaintext Secret Masking
//! 5. Triage/TTL Adjudication, Fix Groups, Fail-Closed Export Gate, PR Gate & 7-Safeguard Patch PR checks.
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OntologyWorkloadRef {
    pub resource_id: String,
    pub name: String,
    pub resource_type: String,
    pub repo_hint: String,
    pub image_digest: String,
    pub internet_exposed: bool,
    pub waf_protected: bool,
    pub private_network_only: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReachabilityAssessment {
    pub deployed: bool,
    pub internet_exposed: bool,
    pub waf_mitigated: bool,
    pub matched_workloads: Vec<String>,
    pub exposure_label: String,
    pub unless_guards: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PriorityDecision {
    pub priority: String,
    pub sla_due_days: u32,
    pub risk_score_100: u32,
    pub rationale: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AdjudicationRequest {
    pub issue_id: String,
    pub decision: String,
    pub rationale: String,
    pub actor_oid: String,
    pub approver_oid: Option<String>,
    pub expires_at_epoch_s: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AdjudicationOutcome {
    pub accepted: bool,
    pub error_reason: Option<String>,
    pub issue_id: String,
    pub next_state: String,
    pub expired: bool,
    pub requires_rescan_verification: bool,
    pub audit_note: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct EnterpriseIssueSummary {
    pub issue_id: String,
    pub fingerprint: String,
    pub weakness_class: String,
    pub fix_site: String,
    pub severity: String,
    pub priority: String,
    pub known_exploited: bool,
    pub license_forbidden: bool,
    pub active_secret: bool,
    pub runtime_exposed: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FixGroupRecord {
    pub group_id: String,
    pub weakness_class: String,
    pub fix_site: String,
    pub issue_ids: Vec<String>,
    pub highest_priority: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FixGroupExportBundle {
    pub fix_groups: Vec<FixGroupRecord>,
    pub export_allowed: bool,
    pub export_deny_reason: Option<String>,
    pub approved_provider_count: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PrGatePolicy {
    pub mode: String,
    pub block_on_p0: bool,
    pub block_on_kev: bool,
    pub block_on_active_secret: bool,
    pub block_on_forbidden_license: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PrGateVerdict {
    pub action: String,
    pub blocked: bool,
    pub violations: Vec<String>,
    pub diff_guard_violations: Vec<String>,
    pub approver_distinct_ok: bool,
    pub safeguards_satisfied: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SecretFindingSummary {
    pub rule_id: String,
    pub masked_preview: String,
    pub secret_kind: String,
    pub requires_live_validity_check: bool,
    pub requires_keyvault_rotation_hil: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScannerLaneStatus {
    pub scanner_id: String,
    pub installed: bool,
    pub succeeded: bool,
    pub findings_count: usize,
    pub reason_code: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScanDiffAndCoverage {
    pub new_count: usize,
    pub fixed_count: usize,
    pub persisting_count: usize,
    pub coverage_complete: bool,
    pub missing_scanners: Vec<String>,
    pub failed_scanners: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SbomComponentRecord {
    pub purl: String,
    pub name: String,
    pub version: String,
    pub ecosystem: String,
    pub license_spdx: String,
    pub direct: bool,
    pub repo: String,
    pub vex_status: String,
    pub vulnerability_ids: Vec<String>,
    pub deployed_workloads: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SbomLicenseVerdict {
    pub purl: String,
    pub license_spdx: String,
    pub forbidden: bool,
    pub reason: String,
}

fn tokenize_identifier(raw: &str) -> Vec<String> {
    raw.to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|tok| {
            tok.len() >= 4
                && !matches!(
                    *tok,
                    "repo" | "prod" | "demo" | "test" | "system" | "default" | "nodepool"
                        | "azure" | "cluster" | "service" | "worker" | "runtime" | "internal"
                )
        })
        .map(ToOwned::to_owned)
        .collect()
}

fn priority_rank(prio: &str) -> u8 {
    match prio.trim().to_ascii_uppercase().as_str() {
        "P0" => 0,
        "P1" => 1,
        "P2" => 2,
        "P3" => 3,
        _ => 4,
    }
}

const SHA256_K: [u32; 64] = [
    0x428a_2f98, 0x7137_4491, 0xb5c0_fbcf, 0xe9b5_dba5, 0x3956_c25b, 0x59f1_11f1, 0x923f_82a4, 0xab1c_5ed5,
    0xd807_aa98, 0x1283_5b01, 0x2431_85be, 0x550c_7dc3, 0x72be_5d74, 0x80de_b1fe, 0x9bdc_06a7, 0xc19b_f174,
    0xe49b_69c1, 0xefbe_4786, 0x0fc1_9dc6, 0x240c_a1cc, 0x2de9_2c6f, 0x4a74_84aa, 0x5cb0_a9dc, 0x76f9_88da,
    0x983e_5152, 0xa831_c66d, 0xb003_27c8, 0xbf59_7fc7, 0xc6e0_0bf3, 0xd5a7_9147, 0x06ca_6351, 0x1429_2967,
    0x27b7_0a85, 0x2e1b_2138, 0x4d2c_6dfc, 0x5338_0d13, 0x650a_7354, 0x766a_0abb, 0x81c2_c92e, 0x9272_2c85,
    0xa2bf_e8a1, 0xa81a_664b, 0xc24b_8b70, 0xc76c_51a3, 0xd192_e819, 0xd699_0624, 0xf40e_3585, 0x106a_a070,
    0x19a4_c116, 0x1e37_6c08, 0x2748_774c, 0x34b0_bcb5, 0x391c_0cb3, 0x4ed8_aa4a, 0x5b9c_ca4f, 0x682e_6ff3,
    0x748f_82ee, 0x78a5_636f, 0x84c8_7814, 0x8cc7_0208, 0x90be_fffa, 0xa450_6ceb, 0xbef9_a3f7, 0xc671_78f2,
];

/// Pure-Rust FIPS 180-4 SHA-256 digest encoded as 64 lowercase hex characters (zero `unsafe`, zero panics).
#[must_use]
pub fn sha256_hex(data: &[u8]) -> String {
    let mut h: [u32; 8] = [
        0x6a09_e667, 0xbb67_ae85, 0x3c6e_f372, 0xa54f_f53a,
        0x510e_527f, 0x9b05_688c, 0x1f83_d9ab, 0x5be0_cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut buf = Vec::with_capacity(data.len() + 72);
    buf.extend_from_slice(data);
    buf.push(0x80);
    while (buf.len() % 64) != 56 {
        buf.push(0);
    }
    buf.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in buf.chunks_exact(64) {
        let mut w = [0_u32; 64];
        for (idx, word) in chunk.chunks_exact(4).take(16).enumerate() {
            w[idx] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(SHA256_K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = String::with_capacity(64);
    for word in h {
        use std::fmt::Write as _;
        let _ = write!(out, "{word:08x}");
    }
    out
}

/// Cryptographic SHA-256 digest (`sha256:<64hex>`) over length-delimited canonical inputs.
#[must_use]
pub fn deterministic_hex_digest(parts: &[&str]) -> String {
    let mut payload = Vec::new();
    for part in parts {
        payload.extend_from_slice(&(part.len() as u64).to_be_bytes());
        payload.extend_from_slice(part.as_bytes());
        payload.push(0x1f);
    }
    format!("sha256:{}", sha256_hex(&payload))
}

/// Evaluates whether a code finding in `repo` (optionally tied to `package_name`) is deployed
/// in live Azure/Kubernetes `ontology_resource` workloads and computes exposure + `unless` guards.
#[must_use]
pub fn evaluate_code_to_cloud_reachability(
    repo: &str,
    package_name: Option<&str>,
    workloads: &[OntologyWorkloadRef],
) -> ReachabilityAssessment {
    let repo_low = repo.trim().to_ascii_lowercase();
    let repo_tokens = tokenize_identifier(&repo_low);
    let pkg_tokens = package_name
        .map(tokenize_identifier)
        .unwrap_or_default();

    let mut matched_workloads: Vec<String> = Vec::new();
    let mut internet_exposed = false;
    let mut waf_mitigated = false;
    let mut any_private_only = false;
    let mut any_non_private = false;

    for w in workloads {
        let w_name = w.name.to_ascii_lowercase();
        let w_hint = w.repo_hint.to_ascii_lowercase();
        let w_id = w.resource_id.to_ascii_lowercase();
        let w_type = w.resource_type.to_ascii_lowercase();

        let direct_repo_hit = !repo_low.is_empty()
            && (w_hint == repo_low
                || w_name.contains(&repo_low)
                || w_id.contains(&repo_low)
                || w_hint.contains(&repo_low));

        let token_hit = !repo_tokens.is_empty()
            && repo_tokens
                .iter()
                .any(|t| w_name.contains(t) || w_hint.contains(t));

        let is_runtime_compute = w_type.contains("aks")
            || w_type.contains("kubernetes")
            || w_type.contains("container")
            || w_type.contains("webapp")
            || w_type.contains("appservice")
            || w_type.contains("vm")
            || w_type.contains("registry")
            || w_type.contains("acr");

        let pkg_hit = !pkg_tokens.is_empty()
            && is_runtime_compute
            && pkg_tokens.iter().any(|t| w_name.contains(t));

        if direct_repo_hit || (is_runtime_compute && (token_hit || pkg_hit)) {
            let label = if w.name.trim().is_empty() {
                w.resource_id.clone()
            } else {
                format!("{} ({})", w.name.trim(), w.resource_type.trim())
            };
            if !matched_workloads.contains(&label) {
                matched_workloads.push(label);
            }
            if w.internet_exposed {
                internet_exposed = true;
            }
            if w.waf_protected {
                waf_mitigated = true;
            }
            if w.private_network_only {
                any_private_only = true;
            } else {
                any_non_private = true;
            }
        }
    }

    let deployed = !matched_workloads.is_empty();
    let mut unless_guards: Vec<String> = Vec::new();
    if deployed && waf_mitigated {
        unless_guards.push(String::from("unless:waf_active_protection"));
    }
    if deployed && any_private_only && !any_non_private && !internet_exposed {
        unless_guards.push(String::from("unless:private_vnet_isolated"));
    }
    if !deployed {
        unless_guards.push(String::from("unless:not_deployed_in_observed_ontology"));
    }

    let exposure_label = if !deployed {
        String::from("not_deployed")
    } else if internet_exposed && waf_mitigated {
        String::from("deployed_internet_waf_mitigated")
    } else if internet_exposed {
        String::from("deployed_internet_exposed")
    } else {
        String::from("deployed_internal_only")
    };

    ReachabilityAssessment {
        deployed,
        internet_exposed,
        waf_mitigated,
        matched_workloads,
        exposure_label,
        unless_guards,
    }
}

/// Evaluates 5-axis enterprise priority without fabricating missing measurements.
/// LLM-only `hypothesis` findings are capped below `verified`/`proven` authority.
#[must_use]
pub fn compute_enterprise_priority(
    severity: &str,
    confidence_tier: &str,
    known_exploited: bool,
    epss_score: Option<f64>,
    reachability: &ReachabilityAssessment,
) -> PriorityDecision {
    let sev = severity.trim().to_ascii_lowercase();
    let conf = confidence_tier.trim().to_ascii_lowercase();

    let mut score: i32 = match sev.as_str() {
        "critical" => 72,
        "high" => 54,
        "medium" => 34,
        "low" | "info" => 14,
        _ => 40, // undetermined stays honestly elevated for triage
    };

    let mut reasons: Vec<String> = Vec::new();
    reasons.push(format!("severity={sev}"));

    match conf.as_str() {
        "proven" => {
            score += 14;
            reasons.push(String::from("confidence=proven(+14)"));
        }
        "verified" => {
            score += 10;
            reasons.push(String::from("confidence=verified(+10)"));
        }
        "corroborated" => {
            score += 6;
            reasons.push(String::from("confidence=corroborated(+6)"));
        }
        "hypothesis" => {
            score -= 10;
            reasons.push(String::from("confidence=hypothesis(-10:requires_deterministic_verification)"));
        }
        _ => {
            reasons.push(String::from("confidence=reported(0)"));
        }
    }

    if known_exploited {
        score += 18;
        reasons.push(String::from("kev=true(+18)"));
    }

    if let Some(epss) = epss_score {
        if epss.is_finite() {
            let clamped = epss.clamp(0.0, 1.0);
            if clamped >= 0.70 {
                score += 12;
                reasons.push(format!("epss={clamped:.2}(+12)"));
            } else if clamped >= 0.30 {
                score += 6;
                reasons.push(format!("epss={clamped:.2}(+6)"));
            } else {
                reasons.push(format!("epss={clamped:.2}(+0)"));
            }
        }
    } else {
        reasons.push(String::from("epss=not_measured"));
    }

    if reachability.deployed {
        if reachability.internet_exposed {
            if reachability.waf_mitigated {
                score += 8;
                reasons.push(String::from("exposure=internet_waf_mitigated(+8)"));
            } else {
                score += 16;
                reasons.push(String::from("exposure=internet_exposed(+16)"));
            }
        } else {
            score += 4;
            reasons.push(String::from("exposure=deployed_internal(+4)"));
        }
    } else {
        score -= 8;
        reasons.push(String::from("exposure=not_deployed(-8)"));
    }

    // LLM-only hypothesis cannot auto-escalate to P0 without deterministic corroboration/proof.
    let bounded = score.clamp(0, 100) as u32;
    let priority = if conf == "hypothesis" {
        if bounded >= 60 {
            String::from("P1")
        } else if bounded >= 35 {
            String::from("P2")
        } else {
            String::from("P3")
        }
    } else if bounded >= 80 || (known_exploited && reachability.internet_exposed && !reachability.waf_mitigated) {
        String::from("P0")
    } else if bounded >= 58 {
        String::from("P1")
    } else if bounded >= 32 {
        String::from("P2")
    } else {
        String::from("P3")
    };

    let sla_due_days = match priority.as_str() {
        "P0" => 3,
        "P1" => 14,
        "P2" => 30,
        _ => 90,
    };

    PriorityDecision {
        priority,
        sla_due_days,
        risk_score_100: bounded,
        rationale: reasons.join("; "),
    }
}

/// Validates and normalizes triage adjudication transitions:
/// - `accepted_risk` MUST provide rationale (>= 5 chars) AND a strictly future `expires_at_epoch_s`
///   (max 180 days) AND a distinct `approver_oid != actor_oid`.
/// - `false_positive` MUST provide rationale (>= 5 chars).
/// - `fix_claimed` sets `requires_rescan_verification = true` (claims never mark `verified_fixed`).
/// - Expired `accepted_risk` transitions deterministically report `expired = true` and `next_state = "open"`.
#[must_use]
pub fn validate_adjudication_transition(
    req: &AdjudicationRequest,
    now_epoch_s: i64,
) -> AdjudicationOutcome {
    let issue_id = req.issue_id.trim().to_string();
    let decision = req.decision.trim().to_ascii_lowercase();
    let rationale = req.rationale.trim();
    let actor = req.actor_oid.trim();

    if issue_id.is_empty() {
        return AdjudicationOutcome {
            accepted: false,
            error_reason: Some(String::from("missing_issue_id")),
            issue_id,
            next_state: String::from("open"),
            expired: false,
            requires_rescan_verification: false,
            audit_note: String::from("rejected: empty issue_id"),
        };
    }

    if actor.is_empty() {
        return AdjudicationOutcome {
            accepted: false,
            error_reason: Some(String::from("missing_actor_oid")),
            issue_id,
            next_state: String::from("open"),
            expired: false,
            requires_rescan_verification: false,
            audit_note: String::from("rejected: empty actor_oid"),
        };
    }

    if let Some(ref approver) = req.approver_oid {
        let app = approver.trim();
        if !app.is_empty() && app.eq_ignore_ascii_case(actor) {
            return AdjudicationOutcome {
                accepted: false,
                error_reason: Some(String::from("approver_must_differ_from_actor")),
                issue_id,
                next_state: String::from("open"),
                expired: false,
                requires_rescan_verification: false,
                audit_note: String::from("rejected: approver_oid equals actor_oid (Approver != Executor violation)"),
            };
        }
    }

    let valid_decisions = [
        "open",
        "triaged",
        "in_progress",
        "fix_claimed",
        "false_positive",
        "accepted_risk",
        "reopen",
    ];
    if !valid_decisions.contains(&decision.as_str()) {
        return AdjudicationOutcome {
            accepted: false,
            error_reason: Some(format!("unsupported_decision:{decision}")),
            issue_id,
            next_state: String::from("open"),
            expired: false,
            requires_rescan_verification: false,
            audit_note: String::from("rejected: unsupported adjudication decision"),
        };
    }

    if matches!(decision.as_str(), "false_positive" | "accepted_risk") && rationale.chars().count() < 5 {
        return AdjudicationOutcome {
            accepted: false,
            error_reason: Some(String::from("rationale_too_short")),
            issue_id,
            next_state: String::from("open"),
            expired: false,
            requires_rescan_verification: false,
            audit_note: String::from("rejected: rationale must be at least 5 characters"),
        };
    }

    if decision == "accepted_risk" {
        let Some(exp) = req.expires_at_epoch_s else {
            return AdjudicationOutcome {
                accepted: false,
                error_reason: Some(String::from("accepted_risk_requires_expires_at")),
                issue_id,
                next_state: String::from("open"),
                expired: false,
                requires_rescan_verification: false,
                audit_note: String::from("rejected: accepted_risk requires mandatory TTL expires_at"),
            };
        };
        if exp <= now_epoch_s {
            return AdjudicationOutcome {
                accepted: false,
                error_reason: Some(String::from("expires_at_must_be_in_future")),
                issue_id,
                next_state: String::from("open"),
                expired: true,
                requires_rescan_verification: false,
                audit_note: String::from("rejected: expires_at is already expired; auto-reopened"),
            };
        }
        let max_ttl_s: i64 = 180 * 86_400;
        if exp.saturating_sub(now_epoch_s) > max_ttl_s {
            return AdjudicationOutcome {
                accepted: false,
                error_reason: Some(String::from("expires_at_exceeds_180d_max_ttl")),
                issue_id,
                next_state: String::from("open"),
                expired: false,
                requires_rescan_verification: false,
                audit_note: String::from("rejected: accepted_risk TTL cannot exceed 180 days"),
            };
        }
    }

    let next_state = if decision == "reopen" {
        String::from("open")
    } else {
        decision.clone()
    };
    let requires_rescan = decision == "fix_claimed";
    let audit_note = if requires_rescan {
        format!("actor={actor} marked fix_claimed; independent rescan required before verified_fixed")
    } else {
        format!("actor={actor} transitioned issue to {next_state}")
    };

    AdjudicationOutcome {
        accepted: true,
        error_reason: None,
        issue_id,
        next_state,
        expired: false,
        requires_rescan_verification: requires_rescan,
        audit_note,
    }
}

/// Clusters issues into deterministic Fix Groups (`FG-001`, `FG-002`, ...) by
/// `(weakness_class, fix_site)` and evaluates the fail-closed coding-agent Export Gate.
#[must_use]
pub fn build_fix_groups_and_evaluate_export(
    issues: &[EnterpriseIssueSummary],
    approved_providers: &[String],
    requested_provider: Option<&str>,
) -> FixGroupExportBundle {
    let mut grouped: BTreeMap<(String, String), Vec<&EnterpriseIssueSummary>> = BTreeMap::new();
    for item in issues {
        let wc = if item.weakness_class.trim().is_empty() {
            String::from("general-weakness")
        } else {
            item.weakness_class.trim().to_ascii_lowercase()
        };
        let site = if item.fix_site.trim().is_empty() {
            String::from("repository-root")
        } else {
            item.fix_site.trim().to_string()
        };
        grouped.entry((wc, site)).or_default().push(item);
    }

    let mut fix_groups: Vec<FixGroupRecord> = Vec::with_capacity(grouped.len());
    for (idx, ((wc, site), members)) in grouped.into_iter().enumerate() {
        let mut issue_ids: Vec<String> = members.iter().map(|m| m.issue_id.clone()).collect();
        issue_ids.sort();
        issue_ids.dedup();
        let highest_priority = members
            .iter()
            .map(|m| m.priority.as_str())
            .min_by_key(|p| priority_rank(p))
            .unwrap_or("P3")
            .to_string();
        fix_groups.push(FixGroupRecord {
            group_id: format!("FG-{:03}", idx + 1),
            weakness_class: wc,
            fix_site: site,
            issue_ids,
            highest_priority,
        });
    }

    fix_groups.sort_by(|a, b| {
        priority_rank(&a.highest_priority)
            .cmp(&priority_rank(&b.highest_priority))
            .then_with(|| b.issue_ids.len().cmp(&a.issue_ids.len()))
            .then_with(|| a.group_id.cmp(&b.group_id))
    });
    for (idx, g) in fix_groups.iter_mut().enumerate() {
        g.group_id = format!("FG-{:03}", idx + 1);
    }

    let normalized_approved: BTreeSet<String> = approved_providers
        .iter()
        .map(|p| p.trim().to_ascii_lowercase())
        .filter(|p| !p.is_empty())
        .collect();

    let (export_allowed, export_deny_reason) = if normalized_approved.is_empty() {
        (
            false,
            Some(String::from(
                "fail_closed_no_approved_providers: config/code-security-agent-providers.yaml has empty providers list",
            )),
        )
    } else {
        match requested_provider.map(|s| s.trim().to_ascii_lowercase()) {
            None => (
                false,
                Some(String::from("fail_closed_provider_not_specified")),
            ),
            Some(ref p) if p.is_empty() => (
                false,
                Some(String::from("fail_closed_provider_not_specified")),
            ),
            Some(ref p) if !normalized_approved.contains(p) => (
                false,
                Some(format!("fail_closed_unapproved_provider:{p}")),
            ),
            Some(_) => (true, None),
        }
    };

    FixGroupExportBundle {
        fix_groups,
        export_allowed,
        export_deny_reason,
        approved_provider_count: normalized_approved.len(),
    }
}

fn is_diff_guard_protected_path(path: &str) -> bool {
    if path.contains('\0') {
        return true;
    }
    let norm = path.trim().replace('\\', "/").to_ascii_lowercase();
    if norm.starts_with('/') || norm.contains("%2e%2e") || norm.contains("..") {
        return true;
    }
    let p = norm.trim_start_matches("./");
    p.starts_with(".github/workflows/")
        || p.starts_with(".git/")
        || p.starts_with("policies/")
        || p.starts_with("migrations/")
        || p.starts_with("infra/prod")
        || p == "build.rs"
        || p.ends_with("/build.rs")
        || p.contains("code-security-agent-providers.yaml")
        || p == ".env"
        || p.ends_with("/.env")
        || p.contains(".env.")
        || p.ends_with(".pem")
        || p.ends_with(".key")
        || p.contains("id_rsa")
        || p.contains("credentials")
}

/// Evaluates PR Gate (`shadow` advisory vs `enforce` blocking), `diff_guard` protected paths,
/// and Approver ≠ Executor separation for automated Patch PR proposals.
#[must_use]
pub fn evaluate_pr_gate_and_patch_safeguards(
    policy: &PrGatePolicy,
    new_issues: &[EnterpriseIssueSummary],
    changed_paths: &[String],
    requester_oid: &str,
    approver_oid: Option<&str>,
) -> PrGateVerdict {
    let mut violations: Vec<String> = Vec::new();
    for item in new_issues {
        if policy.block_on_p0 && item.priority.eq_ignore_ascii_case("P0") {
            violations.push(format!("new_p0_issue:{}", item.issue_id));
        }
        if policy.block_on_kev && item.known_exploited {
            violations.push(format!("new_kev_issue:{}", item.issue_id));
        }
        if policy.block_on_active_secret && item.active_secret {
            violations.push(format!("active_secret_detected:{}", item.issue_id));
        }
        if policy.block_on_forbidden_license && item.license_forbidden {
            violations.push(format!("forbidden_license_detected:{}", item.issue_id));
        }
    }

    let mut diff_guard_violations: Vec<String> = Vec::new();
    for path in changed_paths {
        if is_diff_guard_protected_path(path) {
            diff_guard_violations.push(format!("diff_guard_protected_path:{path}"));
        }
    }

    let req = requester_oid.trim();
    let approver_distinct_ok = match approver_oid.map(str::trim).filter(|s| !s.is_empty()) {
        Some(app) => !req.is_empty() && !app.eq_ignore_ascii_case(req),
        None => false,
    };

    let enforce = policy.mode.trim().eq_ignore_ascii_case("enforce");
    let has_gate_violation = !violations.is_empty() || !diff_guard_violations.is_empty();
    let blocked = (enforce && has_gate_violation) || !diff_guard_violations.is_empty();
    let safeguards_satisfied = diff_guard_violations.is_empty() && approver_distinct_ok && violations.is_empty();

    let action = if !diff_guard_violations.is_empty() {
        String::from("deny_diff_guard")
    } else if blocked {
        String::from("block_pr_enforce")
    } else if has_gate_violation {
        String::from("advisory_shadow_comment")
    } else {
        String::from("pass")
    };

    PrGateVerdict {
        action,
        blocked,
        violations,
        diff_guard_violations,
        approver_distinct_ok,
        safeguards_satisfied,
    }
}

/// Strictly masks raw secret matches with zero plaintext body leakage (<= 4 prefix chars only,
/// never reveals short tokens) and determines read-only validity check & Key Vault rotation HIL.
#[must_use]
pub fn mask_and_classify_secret(rule_id: &str, raw_match: &str) -> SecretFindingSummary {
    let trimmed = raw_match.trim();
    let char_count = trimmed.chars().count();
    let masked_preview = if char_count <= 8 {
        String::from("********")
    } else {
        let prefix: String = trimmed.chars().take(4).collect();
        format!("{prefix}***[REDACTED:{char_count}c]")
    };

    let rid = rule_id.to_ascii_lowercase();
    let low_prefix = trimmed.chars().take(12).collect::<String>().to_ascii_lowercase();

    let (secret_kind, live_check, kv_hil) = if rid.contains("azure")
        || rid.contains("storage")
        || rid.contains("sas")
        || low_prefix.starts_with("sv=")
    {
        (String::from("azure_credential"), true, true)
    } else if rid.contains("github")
        || low_prefix.starts_with("ghp_")
        || low_prefix.starts_with("gho_")
        || low_prefix.starts_with("github_pat_")
    {
        (String::from("github_token"), true, true)
    } else if rid.contains("aws") || low_prefix.starts_with("akia") {
        (String::from("aws_access_key"), true, true)
    } else if rid.contains("private-key") || rid.contains("pem") || low_prefix.contains("begin") {
        (String::from("private_key"), false, true)
    } else if rid.contains("jwt") || rid.contains("bearer") || rid.contains("api-key") || rid.contains("token") {
        (String::from("api_token"), true, true)
    } else {
        (String::from("generic_secret"), false, false)
    };

    SecretFindingSummary {
        rule_id: rule_id.to_string(),
        masked_preview,
        secret_kind,
        requires_live_validity_check: live_check,
        requires_keyvault_rotation_hil: kv_hil,
    }
}

/// Evaluates license policy deterministically for an SBOM component.
#[must_use]
pub fn evaluate_sbom_license_policy(
    purl: &str,
    license_spdx: &str,
    forbidden_licenses: &[String],
) -> SbomLicenseVerdict {
    let lic = license_spdx.trim();
    let lic_up = lic.to_ascii_uppercase();
    if lic_up.is_empty() || lic_up == "NOASSERTION" || lic_up == "UNKNOWN" {
        return SbomLicenseVerdict {
            purl: purl.to_string(),
            license_spdx: if lic.is_empty() {
                String::from("UNKNOWN")
            } else {
                lic.to_string()
            },
            forbidden: false,
            reason: String::from("unverified_license_requires_review"),
        };
    }

    for deny in forbidden_licenses {
        let d = deny.trim().to_ascii_uppercase();
        if !d.is_empty() && lic_up.contains(&d) {
            return SbomLicenseVerdict {
                purl: purl.to_string(),
                license_spdx: lic.to_string(),
                forbidden: true,
                reason: format!("forbidden_license_match:{d}"),
            };
        }
    }

    SbomLicenseVerdict {
        purl: purl.to_string(),
        license_spdx: lic.to_string(),
        forbidden: false,
        reason: String::from("allowed"),
    }
}

/// Computes exact commit-to-commit fingerprint diff (`new`, `fixed`, `persisting`) and an honest
/// `coverage_complete` flag. Missing or failed scanners NEVER produce `coverage_complete = true`.
#[must_use]
pub fn compute_scan_diff_and_coverage(
    prev_fingerprints: &[String],
    curr_fingerprints: &[String],
    scanner_statuses: &[ScannerLaneStatus],
) -> ScanDiffAndCoverage {
    let prev_set: BTreeSet<&str> = prev_fingerprints
        .iter()
        .map(String::as_str)
        .filter(|s| !s.trim().is_empty())
        .collect();
    let curr_set: BTreeSet<&str> = curr_fingerprints
        .iter()
        .map(String::as_str)
        .filter(|s| !s.trim().is_empty())
        .collect();

    let new_count = curr_set.difference(&prev_set).count();
    let fixed_count = prev_set.difference(&curr_set).count();
    let persisting_count = curr_set.intersection(&prev_set).count();

    let mut missing_scanners: Vec<String> = Vec::new();
    let mut failed_scanners: Vec<String> = Vec::new();

    for lane in scanner_statuses {
        if !lane.installed {
            missing_scanners.push(lane.scanner_id.clone());
        } else if !lane.succeeded {
            failed_scanners.push(lane.scanner_id.clone());
        }
    }

    let coverage_complete = !scanner_statuses.is_empty()
        && missing_scanners.is_empty()
        && failed_scanners.is_empty();

    ScanDiffAndCoverage {
        new_count,
        fixed_count,
        persisting_count,
        coverage_complete,
        missing_scanners,
        failed_scanners,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_to_cloud_reachability_differentiates_internet_waf_and_undeployed() {
        let workloads = vec![
            OntologyWorkloadRef {
                resource_id: "/subscriptions/sub1/resourceGroups/rg-app/providers/Microsoft.ContainerService/managedClusters/aks-store-demo".into(),
                name: "aks-store-demo".into(),
                resource_type: "compute.aks".into(),
                repo_hint: "aks-store-demo".into(),
                image_digest: "sha256:abc".into(),
                internet_exposed: true,
                waf_protected: true,
                private_network_only: false,
            },
            OntologyWorkloadRef {
                resource_id: "/subscriptions/sub1/resourceGroups/rg-int/providers/Microsoft.App/containerApps/billing-worker".into(),
                name: "billing-worker".into(),
                resource_type: "compute.containerapp".into(),
                repo_hint: "billing-worker".into(),
                image_digest: String::new(),
                internet_exposed: false,
                waf_protected: false,
                private_network_only: true,
            },
        ];

        let r_web = evaluate_code_to_cloud_reachability("aks-store-demo", None, &workloads);
        assert!(r_web.deployed);
        assert!(r_web.internet_exposed);
        assert!(r_web.waf_mitigated);
        assert_eq!(r_web.exposure_label, "deployed_internet_waf_mitigated");
        assert!(r_web.unless_guards.iter().any(|g| g == "unless:waf_active_protection"));

        let r_priv = evaluate_code_to_cloud_reachability("billing-worker", None, &workloads);
        assert!(r_priv.deployed);
        assert!(!r_priv.internet_exposed);
        assert_eq!(r_priv.exposure_label, "deployed_internal_only");
        assert!(r_priv.unless_guards.iter().any(|g| g == "unless:private_vnet_isolated"));

        let r_none = evaluate_code_to_cloud_reachability("unlisted-tool", None, &workloads);
        assert!(!r_none.deployed);
        assert_eq!(r_none.exposure_label, "not_deployed");
    }

    #[test]
    fn enterprise_priority_escalates_exposed_kev_and_caps_llm_hypothesis() {
        let exposed = ReachabilityAssessment {
            deployed: true,
            internet_exposed: true,
            waf_mitigated: false,
            matched_workloads: vec!["aks-prod".into()],
            exposure_label: "deployed_internet_exposed".into(),
            unless_guards: vec![],
        };
        let p0 = compute_enterprise_priority("high", "corroborated", true, Some(0.85), &exposed);
        assert_eq!(p0.priority, "P0");
        assert_eq!(p0.sla_due_days, 3);

        let hypo = compute_enterprise_priority("critical", "hypothesis", false, None, &exposed);
        assert_ne!(hypo.priority, "P0", "LLM-only hypothesis must never auto-escalate to P0");
        assert!(hypo.rationale.contains("epss=not_measured"));
    }

    #[test]
    fn adjudication_requires_future_ttl_and_distinct_approver() {
        let missing_ttl = validate_adjudication_transition(
            &AdjudicationRequest {
                issue_id: "CS-1".into(),
                decision: "accepted_risk".into(),
                rationale: "Mitigated by WAF rule 401".into(),
                actor_oid: "alice".into(),
                approver_oid: Some("bob".into()),
                expires_at_epoch_s: None,
            },
            1_700_000_000,
        );
        assert!(!missing_ttl.accepted);
        assert_eq!(missing_ttl.error_reason.as_deref(), Some("accepted_risk_requires_expires_at"));

        let same_approver = validate_adjudication_transition(
            &AdjudicationRequest {
                issue_id: "CS-1".into(),
                decision: "accepted_risk".into(),
                rationale: "Mitigated by WAF rule 401".into(),
                actor_oid: "alice".into(),
                approver_oid: Some("alice".into()),
                expires_at_epoch_s: Some(1_700_086_400),
            },
            1_700_000_000,
        );
        assert!(!same_approver.accepted);
        assert_eq!(same_approver.error_reason.as_deref(), Some("approver_must_differ_from_actor"));

        let valid_claim = validate_adjudication_transition(
            &AdjudicationRequest {
                issue_id: "CS-2".into(),
                decision: "fix_claimed".into(),
                rationale: "Upgraded dependency to 2.4.1".into(),
                actor_oid: "alice".into(),
                approver_oid: None,
                expires_at_epoch_s: None,
            },
            1_700_000_000,
        );
        assert!(valid_claim.accepted);
        assert!(valid_claim.requires_rescan_verification);
    }

    #[test]
    fn fix_groups_and_fail_closed_export_gate() {
        let issues = vec![
            EnterpriseIssueSummary {
                issue_id: "I-1".into(),
                fingerprint: "fp1".into(),
                weakness_class: "sql-injection".into(),
                fix_site: "src/db.rs".into(),
                severity: "critical".into(),
                priority: "P0".into(),
                known_exploited: true,
                license_forbidden: false,
                active_secret: false,
                runtime_exposed: true,
            },
            EnterpriseIssueSummary {
                issue_id: "I-2".into(),
                fingerprint: "fp2".into(),
                weakness_class: "sql-injection".into(),
                fix_site: "src/db.rs".into(),
                severity: "high".into(),
                priority: "P1".into(),
                known_exploited: false,
                license_forbidden: false,
                active_secret: false,
                runtime_exposed: true,
            },
        ];

        let denied = build_fix_groups_and_evaluate_export(&issues, &[], Some("github-copilot"));
        assert!(!denied.export_allowed);
        assert_eq!(denied.fix_groups.len(), 1);
        assert_eq!(denied.fix_groups[0].group_id, "FG-001");
        assert_eq!(denied.fix_groups[0].issue_ids.len(), 2);

        let allowed = build_fix_groups_and_evaluate_export(
            &issues,
            &[String::from("github-copilot")],
            Some("github-copilot"),
        );
        assert!(allowed.export_allowed);
        assert!(allowed.export_deny_reason.is_none());
    }

    #[test]
    fn pr_gate_diff_guard_and_secret_zero_plaintext() {
        let policy = PrGatePolicy {
            mode: "enforce".into(),
            block_on_p0: true,
            block_on_kev: true,
            block_on_active_secret: true,
            block_on_forbidden_license: true,
        };
        let verdict = evaluate_pr_gate_and_patch_safeguards(
            &policy,
            &[],
            &[String::from(".github/workflows/ci.yml")],
            "alice",
            Some("alice"),
        );
        assert!(verdict.blocked);
        assert_eq!(verdict.action, "deny_diff_guard");
        assert!(!verdict.approver_distinct_ok);

        let secret = mask_and_classify_secret("github-pat", "ghp_1234567890SECRETBODYXYZ");
        assert!(!secret.masked_preview.contains("SECRETBODYXYZ"));
        assert!(secret.masked_preview.starts_with("ghp_***"));
        assert!(secret.requires_live_validity_check);
        assert!(secret.requires_keyvault_rotation_hil);
    }

    #[test]
    fn scan_diff_and_honest_incomplete_coverage() {
        let prev = vec!["fp-a".into(), "fp-b".into()];
        let curr = vec!["fp-b".into(), "fp-c".into()];
        let lanes = vec![
            ScannerLaneStatus {
                scanner_id: "trivy".into(),
                installed: true,
                succeeded: true,
                findings_count: 2,
                reason_code: None,
            },
            ScannerLaneStatus {
                scanner_id: "gitleaks".into(),
                installed: false,
                succeeded: false,
                findings_count: 0,
                reason_code: Some("not_installed".into()),
            },
        ];
        let diff = compute_scan_diff_and_coverage(&prev, &curr, &lanes);
        assert_eq!(diff.new_count, 1);
        assert_eq!(diff.fixed_count, 1);
        assert_eq!(diff.persisting_count, 1);
        assert!(!diff.coverage_complete);
        assert_eq!(diff.missing_scanners, vec!["gitleaks"]);
    }
}
