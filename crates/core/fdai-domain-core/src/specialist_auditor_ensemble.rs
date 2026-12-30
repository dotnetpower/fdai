// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Stage 2: 108-Agent CVE-Grounded Specialist Auditor Catalog & Multi-Model T2 Ensemble Router.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ModelPanelRole {
    SotaPrimaryReasoner,
    SotaIndependentCounterpoint,
    DistilledHighVolumePass,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpecialistAuditorSpec {
    pub agent_id: String,
    pub family: String,
    pub target_cwe: String,
    pub languages: Vec<String>,
    pub default_role: ModelPanelRole,
    pub requires_cross_file_context: bool,
    pub min_risk_score_threshold: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PrepareRankedTarget {
    pub file_path: String,
    pub symbol_name: String,
    pub language: String,
    pub risk_score: u32,
    pub hot_fok_score: f64,
    pub suspected_cwes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnsembleBudgetPolicy {
    pub max_total_agent_calls: usize,
    pub max_sota_calls: usize,
    pub min_fok_for_t2_escalation: u32,
    pub offline_deterministic_only: bool,
    pub rate_limit_429_active: bool,
}

impl Default for EnsembleBudgetPolicy {
    fn default() -> Self {
        Self {
            max_total_agent_calls: 24,
            max_sota_calls: 8,
            min_fok_for_t2_escalation: 35,
            offline_deterministic_only: false,
            rate_limit_429_active: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScheduledAuditorDispatch {
    pub agent_id: String,
    pub family: String,
    pub target_cwe: String,
    pub target_file: String,
    pub target_symbol: String,
    pub panel_role: ModelPanelRole,
    pub priority_score: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EnsembleDispatchPlan {
    pub catalog_total_agents: usize,
    pub dispatches: Vec<ScheduledAuditorDispatch>,
    pub sota_calls_scheduled: usize,
    pub distilled_calls_scheduled: usize,
    pub fallback_to_t0_t1_only: bool,
    pub fallback_reason: Option<String>,
    pub execution_authority: bool,
    pub self_reward: f64,
    pub phenomenal_consciousness_proven: bool,
}

#[must_use]
pub fn build_specialist_auditor_catalog() -> Vec<SpecialistAuditorSpec> {
    type SpecialistFamilyDef = (
        &'static str,
        &'static [(&'static str, &'static str, bool)],
        &'static [&'static str],
    );
    const FAMILIES: &[SpecialistFamilyDef] = &[
        ("memory_safety", &[
            ("stack-buffer-overflow", "CWE-121", false), ("heap-buffer-overflow", "CWE-122", false),
            ("oob-read-slice", "CWE-125", false), ("oob-write-index", "CWE-787", false),
            ("integer-overflow-alloc", "CWE-190", true), ("integer-underflow-len", "CWE-191", true),
            ("signedness-conversion", "CWE-195", false), ("format-string-sink", "CWE-134", false),
            ("null-deref-unchecked", "CWE-476", false), ("uninitialized-mem-read", "CWE-908", false),
            ("type-confusion-cast", "CWE-843", true), ("off-by-one-nul", "CWE-193", false),
        ], &["c", "cpp", "rust"]),
        ("kernel_lifetime_concurrency", &[
            ("kernel-uaf-refcount", "CWE-416", true), ("crossfile-alias-double-free", "CWE-415", true),
            ("shallow-memcpy-ownership", "CWE-415", true), ("smp-race-window-uaf", "CWE-362", true),
            ("toctou-syscall-check", "CWE-367", true), ("ioctl-input-validation", "CWE-20", true),
            ("lock-inversion-deadlock", "CWE-833", true), ("missing-spinlock-guard", "CWE-662", true),
            ("irql-context-violation", "CWE-667", true), ("dma-double-fetch", "CWE-362", true),
            ("mdl-split-packet-deref", "CWE-476", true), ("slab-reclaim-dangling", "CWE-416", true),
        ], &["c", "cpp", "rust"]),
        ("injection_dataflow", &[
            ("sqli-raw-query", "CWE-89", false), ("os-command-injection", "CWE-78", false),
            ("code-eval-injection", "CWE-94", false), ("ldap-filter-injection", "CWE-90", false),
            ("xpath-injection", "CWE-643", false), ("nosql-operator-injection", "CWE-943", false),
            ("crlf-header-splitting", "CWE-113", false), ("log-forging-injection", "CWE-117", false),
            ("graphql-query-injection", "CWE-89", false), ("arg-flag-injection", "CWE-88", false),
            ("el-expression-injection", "CWE-917", false),
        ], &["python", "java", "csharp", "ts", "js", "go", "rust"]),
        ("auth_access_control", &[
            ("auth-bypass-missing-guard", "CWE-306", true), ("idor-object-level-authz", "CWE-639", true),
            ("broken-function-authz", "CWE-285", true), ("jwt-alg-none-confusion", "CWE-347", false),
            ("oauth-redirect-hijack", "CWE-601", false), ("session-fixation-reuse", "CWE-384", true),
            ("privilege-escalation-rbac", "CWE-269", true), ("tenant-isolation-breach", "CWE-284", true),
            ("mfa-step-bypass", "CWE-287", true), ("mass-assignment-binding", "CWE-915", false),
            ("csrf-state-mutation", "CWE-352", false),
        ], &["python", "java", "csharp", "ts", "js", "go", "rust"]),
        ("crypto_protocol", &[
            ("weak-hash-password", "CWE-916", false), ("hardcoded-crypto-key", "CWE-321", false),
            ("static-iv-nonce-reuse", "CWE-329", false), ("tls-cert-verify-skip", "CWE-295", false),
            ("insecure-prng-token", "CWE-338", false), ("padding-oracle-cbc", "CWE-327", false),
            ("timing-side-channel-cmp", "CWE-208", false), ("signature-verify-bypass", "CWE-347", true),
            ("ikev2-fragment-reassembly", "CWE-415", true), ("quic-control-oob", "CWE-125", true),
            ("pqc-downgrade-negotiation", "CWE-757", false),
        ], &["c", "cpp", "rust", "go", "java", "csharp", "python"]),
        ("deserialization_template", &[
            ("unsafe-pickle-load", "CWE-502", false), ("java-gadget-deser", "CWE-502", true),
            ("dotnet-binaryformatter", "CWE-502", false), ("yaml-unsafe-constructor", "CWE-502", false),
            ("ssti-jinja-freemarker", "CWE-1336", false), ("xxe-external-entity", "CWE-611", false),
            ("prototype-pollution-merge", "CWE-1321", true), ("zip-slip-archive-extract", "CWE-22", false),
            ("symlink-path-traversal", "CWE-59", false), ("polyglot-file-upload", "CWE-434", false),
        ], &["python", "java", "csharp", "ts", "js", "go", "rust"]),
        ("web_ssrf_smuggling", &[
            ("ssrf-imds-metadata", "CWE-918", true), ("dns-rebinding-ssrf", "CWE-918", true),
            ("http-request-smuggling", "CWE-444", true), ("dom-xss-unsanitized", "CWE-79", false),
            ("stored-xss-template", "CWE-79", false), ("cors-wildcard-creds", "CWE-942", false),
            ("clickjacking-frame", "CWE-1021", false), ("websocket-origin-bypass", "CWE-346", false),
            ("redos-catastrophic-regex", "CWE-1333", false), ("unbounded-graphql-depth", "CWE-400", false),
        ], &["ts", "js", "python", "java", "csharp", "go", "rust"]),
        ("supply_chain_container", &[
            ("unsigned-oci-image", "CWE-494", false), ("deleted-layer-ghost-secret", "CWE-798", false),
            ("typosquat-dependency", "CWE-829", false), ("lockfile-integrity-skip", "CWE-345", false),
            ("elf-entrypoint-reachable-cve", "CWE-1395", true), ("cicd-script-injection", "CWE-78", true),
            ("oidc-trust-wildcard", "CWE-285", false), ("sbom-provenance-drift", "CWE-1357", false),
            ("privileged-container-escape", "CWE-250", false), ("hostpath-mount-abuse", "CWE-732", false),
        ], &["yaml", "dockerfile", "rust", "go", "python", "ts"]),
        ("cloud_iac_iam", &[
            ("wildcard-rbac-owner", "CWE-269", true), ("public-storage-blob-anon", "CWE-284", false),
            ("keyvault-missing-firewall", "CWE-284", true), ("managed-identity-lateral", "CWE-269", true),
            ("nsg-any-inbound-ssh", "CWE-284", false), ("aks-public-apiserver", "CWE-284", false),
            ("missing-network-policy", "CWE-693", true), ("plaintext-tfstate-secret", "CWE-312", false),
            ("cross-tenant-trust-policy", "CWE-285", true), ("disk-snapshot-exfil-export", "CWE-200", true),
        ], &["terraform", "bicep", "yaml", "json"]),
        ("ai_llm_agentic_mcp", &[
            ("indirect-prompt-injection", "CWE-74", true), ("mcp-tool-poisoning", "CWE-829", true),
            ("agent-excessive-agency", "CWE-269", true), ("rag-cross-tenant-leak", "CWE-200", true),
            ("unsafe-tool-shell-exec", "CWE-78", true), ("model-deser-pickle-ckpt", "CWE-502", false),
            ("system-prompt-exfil", "CWE-200", false), ("sandbox-escape-code-tool", "CWE-284", true),
            ("self-reward-hacking-loop", "CWE-840", true), ("unbounded-token-dos", "CWE-400", false),
            ("svg-echoleak-exfiltration", "CWE-79", false),
        ], &["python", "ts", "js", "rust", "go"]),
    ];

    let mut out = Vec::with_capacity(112);
    for &(family, entries, langs) in FAMILIES {
        for &(slug, cwe, cross_file) in entries {
            let role = if cross_file {
                ModelPanelRole::SotaPrimaryReasoner
            } else {
                ModelPanelRole::DistilledHighVolumePass
            };
            out.push(SpecialistAuditorSpec {
                agent_id: format!("{family}::{slug}-auditor"),
                family: family.to_owned(),
                target_cwe: cwe.to_owned(),
                languages: langs.iter().map(|s| (*s).to_owned()).collect(),
                default_role: role,
                requires_cross_file_context: cross_file,
                min_risk_score_threshold: if cross_file { 10 } else { 5 },
            });
        }
    }
    out
}

#[must_use]
pub fn route_specialists_within_budget(
    targets: &[PrepareRankedTarget],
    policy: &EnsembleBudgetPolicy,
) -> EnsembleDispatchPlan {
    let catalog = build_specialist_auditor_catalog();
    if policy.offline_deterministic_only || policy.rate_limit_429_active || policy.max_total_agent_calls == 0 {
        let reason = if policy.offline_deterministic_only {
            "offline_deterministic_mode_preserved"
        } else {
            "rate_limit_429_or_zero_budget_t0_t1_fallback"
        };
        return EnsembleDispatchPlan {
            catalog_total_agents: catalog.len(),
            dispatches: Vec::new(),
            sota_calls_scheduled: 0,
            distilled_calls_scheduled: 0,
            fallback_to_t0_t1_only: true,
            fallback_reason: Some(String::from(reason)),
            execution_authority: false,
            self_reward: 0.0,
            phenomenal_consciousness_proven: false,
        };
    }

    let mut ranked_targets: Vec<&PrepareRankedTarget> = targets.iter().collect();
    ranked_targets.sort_by(|a, b| {
        b.risk_score
            .cmp(&a.risk_score)
            .then_with(|| b.hot_fok_score.total_cmp(&a.hot_fok_score))
            .then_with(|| a.file_path.cmp(&b.file_path))
    });

    let mut dispatches = Vec::new();
    let mut seen: BTreeSet<(String, String, String)> = BTreeSet::new();
    let mut sota_used = 0_usize;
    let mut distilled_used = 0_usize;

    for target in ranked_targets {
        let fok_pct = (target.hot_fok_score.clamp(0.0, 1.0) * 100.0).round() as u32;
        if fok_pct < policy.min_fok_for_t2_escalation {
            continue;
        }
        let lang_low = target.language.to_ascii_lowercase();
        for spec in &catalog {
            if dispatches.len() >= policy.max_total_agent_calls {
                break;
            }
            if target.risk_score < spec.min_risk_score_threshold
                || !spec.languages.iter().any(|l| l == &lang_low)
            {
                continue;
            }
            let cwe_match = target.suspected_cwes.is_empty()
                || target.suspected_cwes.iter().any(|c| c.eq_ignore_ascii_case(&spec.target_cwe));
            if !cwe_match || !seen.insert((spec.agent_id.clone(), target.file_path.clone(), target.symbol_name.clone())) {
                continue;
            }
            let assigned_role = if spec.default_role == ModelPanelRole::SotaPrimaryReasoner && sota_used < policy.max_sota_calls {
                sota_used += 1;
                ModelPanelRole::SotaPrimaryReasoner
            } else {
                distilled_used += 1;
                ModelPanelRole::DistilledHighVolumePass
            };
            dispatches.push(ScheduledAuditorDispatch {
                agent_id: spec.agent_id.clone(),
                family: spec.family.clone(),
                target_cwe: spec.target_cwe.clone(),
                target_file: target.file_path.clone(),
                target_symbol: target.symbol_name.clone(),
                panel_role: assigned_role,
                priority_score: target.risk_score.saturating_add(fok_pct),
            });
            if spec.requires_cross_file_context
                && assigned_role == ModelPanelRole::SotaPrimaryReasoner
                && sota_used < policy.max_sota_calls
                && dispatches.len() < policy.max_total_agent_calls
            {
                sota_used += 1;
                dispatches.push(ScheduledAuditorDispatch {
                    agent_id: format!("{}::counterpoint", spec.agent_id),
                    family: spec.family.clone(),
                    target_cwe: spec.target_cwe.clone(),
                    target_file: target.file_path.clone(),
                    target_symbol: target.symbol_name.clone(),
                    panel_role: ModelPanelRole::SotaIndependentCounterpoint,
                    priority_score: target.risk_score.saturating_add(fok_pct),
                });
            }
        }
    }

    EnsembleDispatchPlan {
        catalog_total_agents: catalog.len(),
        dispatches,
        sota_calls_scheduled: sota_used,
        distilled_calls_scheduled: distilled_used,
        fallback_to_t0_t1_only: false,
        fallback_reason: None,
        execution_authority: false,
        self_reward: 0.0,
        phenomenal_consciousness_proven: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn specialist_auditor_ensemble_catalog_exceeds_100_and_respects_budgets() {
        let catalog = build_specialist_auditor_catalog();
        assert!(catalog.len() >= 100);
        let unique: BTreeSet<&str> = catalog.iter().map(|s| s.agent_id.as_str()).collect();
        assert_eq!(unique.len(), catalog.len());

        let targets = vec![PrepareRankedTarget {
            file_path: String::from("sys/ike_a.c"),
            symbol_name: String::from("IkeReinjectFragment"),
            language: String::from("c"),
            risk_score: 85,
            hot_fok_score: 0.92,
            suspected_cwes: vec![String::from("CWE-415"), String::from("CWE-416")],
        }];
        let plan = route_specialists_within_budget(&targets, &EnsembleBudgetPolicy::default());
        assert!(!plan.fallback_to_t0_t1_only && !plan.execution_authority && plan.self_reward == 0.0);
        assert!(plan.dispatches.iter().any(|d| d.panel_role == ModelPanelRole::SotaIndependentCounterpoint));

        let off = route_specialists_within_budget(&targets, &EnsembleBudgetPolicy {
            offline_deterministic_only: true,
            ..EnsembleBudgetPolicy::default()
        });
        assert!(off.fallback_to_t0_t1_only && off.dispatches.is_empty());
    }
}
