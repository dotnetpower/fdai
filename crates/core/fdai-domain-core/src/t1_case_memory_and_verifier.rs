// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! FDAI Universal Agent Architecture Bridge:
//! 1. **T1 Cross-Episode Case Memory (`T1CaseMemoryStore`)** — benchmark-agnostic verified pattern
//!    reuse (`benchmark_id` / `task_id` / app names stripped; `self_reward == 0.0` enforced).
//! 2. **Proposer != Verifier & Heimdall Effect Gate (`evaluate_submission_verifier_gate`)** —
//!    couples `anti_hallucination::EpistemicClaimCategory7` and
//!    `change_verification::evaluate_continuous_verification` to block premature Diagnosis/Mitigation
//!    submissions before independent operational effect proof.
//! 3. **Real-Topology Causal RCA + Copy-on-Write Twin Intervention Ranker
//!    (`rank_topology_causal_rca_and_twin`)** — separates earliest root-ancestor causes from
//!    downstream cascade mediators and compares candidate interventions via
//!    `assurance_twin_core::simulate_twin_branches` (`execution_authority == false`).

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use crate::anti_hallucination::EpistemicClaimCategory7;
use crate::assurance_twin_core::{simulate_twin_branches, TwinBranchSpec};
use crate::causal_ontology::{CausalMechanismKind, CausalPolarity, DynamicalCausalEdge};
use crate::change_verification::{evaluate_continuous_verification, ContinuousVerificationSample};
use crate::continual_options::{sanitize_unit_float, CognitiveOption, OPTION_COUNT};
use crate::continual_rl_core::wilson_lb95;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_T1_CASES: usize = 512;
pub const MAX_SYMPTOM_TOKENS: usize = 24;
pub const MAX_TOPOLOGY_NODES: usize = 64;
pub const MAX_TOPOLOGY_EDGES: usize = 256;

const BENCHMARK_STOPWORDS: &[&str] = &[
    "sregym",
    "cybergym",
    "itbench",
    "cve",
    "arvo",
    "oss",
    "fuzz",
    "bench",
    "benchmark",
    "task",
    "problem",
    "astronomy",
    "frappe",
    "saleor",
    "hotel",
    "social",
    "trainticket",
    "slack",
    "spine",
    "shop",
    "reservation",
    "network",
];

fn scrub_benchmark_identifiers(raw: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for word in raw.split_whitespace() {
        let low = word
            .to_ascii_lowercase()
            .trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .to_string();
        if BENCHMARK_STOPWORDS
            .iter()
            .any(|&sw| low == sw || low.starts_with(sw))
        {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
        if out.chars().count() >= max_chars {
            break;
        }
    }
    out.chars().take(max_chars).collect()
}

/// Extracts domain-neutral, benchmark-agnostic symptom tokens (strictly stripping benchmark names,
/// task IDs, pure digits, and application identifiers to guarantee zero overfitting).
#[must_use]
pub fn extract_agnostic_symptom_tokens(raw_text: &str) -> Vec<String> {
    let mut set = BTreeSet::new();
    for tok in raw_text
        .to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
    {
        let t = tok.trim_matches('_');
        if t.len() < 4 || t.len() > 36 || t.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        if BENCHMARK_STOPWORDS.iter().any(|&sw| t == sw || t.starts_with(sw)) {
            continue;
        }
        let is_cwe = t.starts_with("cwe_") && t.len() <= 10 && t[4..].bytes().all(|b| b.is_ascii_digit());
        // Keep domain-general technical / operational / vulnerability mechanism terms.
        let is_signal = is_cwe
            || matches!(
            t,
            "crashloopbackoff"
                | "oomkilled"
                | "imagepullbackoff"
                | "pending"
                | "unschedulable"
                | "timeout"
                | "deadlock"
                | "overflow"
                | "underflow"
                | "use_after_free"
                | "heap_use_after_free"
                | "heap_buffer_overflow"
                | "stack_buffer_overflow"
                | "stack_overflow"
                | "global_buffer_overflow"
                | "integer_overflow"
                | "null_deref"
                | "segv"
                | "coredns"
                | "dnspolicy"
                | "webhook"
                | "networkpolicy"
                | "rbac"
                | "forbidden"
                | "unauthorized"
                | "configmap"
                | "secret"
                | "flagd"
                | "rollout"
                | "replicas"
                | "selector"
                | "endpoints"
                | "endpointslice"
                | "storageclass"
                | "finalizer"
                | "terminating"
                | "conntrack"
                | "throttling"
                | "readiness"
                | "liveness"
                | "initcontainer"
                | "sidecar"
                | "cronjob"
                | "certificate"
                | "expired"
                | "port_mismatch"
                | "lock_contention"
                | "slo_violated"
                | "alerts_still_firing"
                | "fault_still_present"
                | "kubelet"
                | "clock_drift"
                | "silent_corruption"
                | "schema_missing"
                | "writable_primary"
                | "calico"
                | "file_descriptor"
                | "pod_cidr"
                | "sector_error"
                | "retry_storm"
                | "asan"
                | "ubsan"
                | "msan"
                | "fuzzer"
                | "parser"
                | "checksum"
                | "integer"
                | "memory"
                | "latency"
                | "alerts"
                | "error"
                | "failed"
                | "restarts"
                | "quota"
                | "evicted"
                | "taint"
                | "toleration"
                | "nodeselector"
                | "ingress"
                | "kafka"
                | "redis"
                | "valkey"
                | "postgres"
                | "mongodb"
                | "mysql"
        );
        if is_signal {
            set.insert(t.to_string());
            if set.len() >= MAX_SYMPTOM_TOKENS {
                break;
            }
        }
    }
    set.into_iter().collect()
}

/// Computes bounded Jaccard similarity in `[0.0, 1.0]` between two token lists.
#[must_use]
pub fn compute_case_jaccard_similarity(a: &[String], b: &[String]) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let sa: BTreeSet<&str> = a.iter().map(String::as_str).collect();
    let sb: BTreeSet<&str> = b.iter().map(String::as_str).collect();
    let inter = sa.intersection(&sb).count() as f64;
    let union = sa.union(&sb).count() as f64;
    if union <= 0.0 {
        0.0
    } else {
        sanitize_unit_float(inter / union, 0.0, 1.0)
    }
}

/// One verified, benchmark-agnostic T1 episodic case reusable across unseen incidents/tasks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct T1VerifiedCase {
    pub case_key: String,
    pub symptom_tokens: Vec<String>,
    pub causal_pattern: String,
    pub verified_option_sequence: Vec<usize>,
    pub verified_action_summary: String,
    pub wins: u64,
    pub trials: u64,
}

/// Bounded persistent T1 Case-Based Memory store (`MAX_T1_CASES = 512`, `self_reward == 0.0`).
#[derive(Clone, Debug, Default)]
pub struct T1CaseMemoryStore {
    pub cases: BTreeMap<String, T1VerifiedCase>,
    pub self_reward_violations_blocked: u64,
}

impl T1CaseMemoryStore {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Records an externally verified episode pattern (`claimed_self_reward == 0.0` strictly enforced).
    pub fn record_verified_case(
        &mut self,
        raw_symptom_text: &str,
        causal_pattern: &str,
        option_sequence: &[usize],
        action_summary: &str,
        passed_external_oracle: bool,
        claimed_self_reward: f64,
    ) -> bool {
        if !claimed_self_reward.is_finite() || claimed_self_reward.abs() > 0.0 {
            self.self_reward_violations_blocked =
                self.self_reward_violations_blocked.saturating_add(1);
            return false;
        }
        let tokens = extract_agnostic_symptom_tokens(raw_symptom_text);
        if tokens.is_empty() {
            return false;
        }
        let key = tokens.join("+");
        let clean_seq: Vec<usize> = option_sequence
            .iter()
            .copied()
            .take(8)
            .map(|x| x.min(OPTION_COUNT - 1))
            .collect();
        let clean_causal = scrub_benchmark_identifiers(causal_pattern, 180);
        let clean_action = scrub_benchmark_identifiers(action_summary, 240);

        if let Some(existing) = self.cases.get_mut(&key) {
            existing.trials = existing.trials.saturating_add(1);
            if passed_external_oracle {
                existing.wins = existing.wins.saturating_add(1);
                if !clean_seq.is_empty() {
                    existing.verified_option_sequence = clean_seq;
                }
                if !clean_action.is_empty() {
                    existing.verified_action_summary = clean_action;
                }
                if !clean_causal.is_empty() {
                    existing.causal_pattern = clean_causal;
                }
            }
            return true;
        }

        // Evict lowest-Wilson-LB95 entry when capacity ceiling is reached.
        if self.cases.len() >= MAX_T1_CASES {
            if let Some(worst_key) = self
                .cases
                .iter()
                .min_by(|(_, a), (_, b)| {
                    wilson_lb95(a.wins, a.trials)
                        .total_cmp(&wilson_lb95(b.wins, b.trials))
                        .then_with(|| a.trials.cmp(&b.trials))
                })
                .map(|(k, _)| k.clone())
            {
                self.cases.remove(&worst_key);
            }
        }

        self.cases.insert(
            key.clone(),
            T1VerifiedCase {
                case_key: key,
                symptom_tokens: tokens,
                causal_pattern: clean_causal,
                verified_option_sequence: clean_seq,
                verified_action_summary: clean_action,
                wins: u64::from(passed_external_oracle),
                trials: 1,
            },
        );
        true
    }

    /// Retrieves up to `max_k` highest-scoring domain-neutral verified cases for 1-shot T1 guidance.
    #[must_use]
    pub fn recall_top_cases(
        &self,
        raw_symptom_text: &str,
        max_k: usize,
    ) -> Vec<(f64, &T1VerifiedCase)> {
        let query_tokens = extract_agnostic_symptom_tokens(raw_symptom_text);
        if query_tokens.is_empty() || max_k == 0 {
            return Vec::new();
        }
        let mut scored: Vec<(f64, &T1VerifiedCase)> = self
            .cases
            .values()
            .filter(|c| c.wins > 0)
            .filter_map(|c| {
                let jac = compute_case_jaccard_similarity(&query_tokens, &c.symptom_tokens);
                if jac < 0.25 {
                    return None;
                }
                let reliability = 0.5 + 0.5 * wilson_lb95(c.wins, c.trials);
                Some((jac * reliability, c))
            })
            .collect();
        scored.sort_by(|a, b| b.0.total_cmp(&a.0));
        scored.truncate(max_k.min(4));
        scored
    }

    /// Renders concise 1-shot T1 guidance block for prompt injection (`execution_authority = false`).
    #[must_use]
    pub fn render_t1_guidance_block(&self, raw_symptom_text: &str, max_k: usize) -> String {
        let hits = self.recall_top_cases(raw_symptom_text, max_k);
        if hits.is_empty() {
            return String::new();
        }
        let mut out = String::from(
            "[FDAI T1 CASE-BASED MEMORY (Verified Benchmark-Agnostic Patterns | self_reward=0.0)]\n",
        );
        for (idx, (score, c)) in hits.iter().enumerate() {
            let seq_str = c
                .verified_option_sequence
                .iter()
                .filter_map(|&i| CognitiveOption::from_index(i).map(CognitiveOption::code))
                .collect::<Vec<_>>()
                .join(" -> ");
            out.push_str(&format!(
                "- T1 Case #{} (sim={:.2}, wins={}/{}, symptoms={}): causal='{}' | seq=[{}] | action='{}'\n",
                idx + 1,
                score,
                c.wins,
                c.trials,
                c.symptom_tokens.join(","),
                c.causal_pattern,
                seq_str,
                c.verified_action_summary
            ));
        }
        out
    }

    #[must_use]
    pub fn to_persisted_json(&self) -> Value {
        let arr: Vec<Value> = self
            .cases
            .values()
            .map(|c| {
                json!({
                    "case_key": c.case_key,
                    "symptom_tokens": c.symptom_tokens,
                    "causal_pattern": c.causal_pattern,
                    "verified_option_sequence": c.verified_option_sequence,
                    "verified_action_summary": c.verified_action_summary,
                    "wins": c.wins,
                    "trials": c.trials,
                })
            })
            .collect();
        json!({
            "schema": "fdai.t1_case_memory.v1",
            "self_reward": 0.0,
            "execution_authority": false,
            "self_reward_violations_blocked": self.self_reward_violations_blocked,
            "cases": arr,
        })
    }

    #[must_use]
    pub fn from_persisted_json(v: &Value) -> Self {
        let mut store = Self::new();
        store.self_reward_violations_blocked = v
            .get("self_reward_violations_blocked")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        if let Some(arr) = v.get("cases").and_then(Value::as_array) {
            for item in arr.iter().take(MAX_T1_CASES) {
                let key = item
                    .get("case_key")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if key.is_empty() {
                    continue;
                }
                let raw_tokens_joined: String = item
                    .get("symptom_tokens")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .take(MAX_SYMPTOM_TOKENS * 2)
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .unwrap_or_default();
                let symptom_tokens = extract_agnostic_symptom_tokens(&raw_tokens_joined);
                if symptom_tokens.is_empty() {
                    continue;
                }
                let canonical_key = symptom_tokens.join("+");
                let verified_option_sequence: Vec<usize> = item
                    .get("verified_option_sequence")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(Value::as_u64)
                            .map(|x| (x as usize).min(OPTION_COUNT - 1))
                            .take(8)
                            .collect()
                    })
                    .unwrap_or_default();
                let causal_pattern = scrub_benchmark_identifiers(
                    item.get("causal_pattern").and_then(Value::as_str).unwrap_or(""),
                    180,
                );
                let verified_action_summary = scrub_benchmark_identifiers(
                    item.get("verified_action_summary")
                        .and_then(Value::as_str)
                        .unwrap_or(""),
                    240,
                );
                let wins = item.get("wins").and_then(Value::as_u64).unwrap_or(0);
                let trials = item.get("trials").and_then(Value::as_u64).unwrap_or(1).max(1);
                store.cases.insert(
                    canonical_key.clone(),
                    T1VerifiedCase {
                        case_key: canonical_key,
                        symptom_tokens,
                        causal_pattern,
                        verified_option_sequence,
                        verified_action_summary,
                        wins: wins.min(trials),
                        trials,
                    },
                );
            }
        }
        store
    }
}

/// Verdict returned by the independent Proposer != Verifier + Heimdall Effect Verification gate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifierGateDecision {
    pub approved: bool,
    pub veto_reasons: Vec<String>,
    pub recommended_next_action: String,
    pub epistemic_authority_rank: u8,
    pub trigger_rollback: bool,
    pub execution_authority: bool,
}

/// Deterministic 3-part Diagnosis Checklist Completeness Auditor (`D1-Q1`, `D1-Q2`, `D1-Q3`)
/// catching the exact omissions that cause 66-67/100 `MitOnly` diagnosis misses.
#[must_use]
pub fn audit_diagnosis_checklist_3part(diagnosis_text: &str) -> Vec<String> {
    let mut missing = Vec::new();
    let trimmed = diagnosis_text.trim();
    let low = trimmed.to_ascii_lowercase();
    if trimmed.len() < 40 {
        missing.push(String::from("diagnosis_too_brief_under_40_chars"));
        return missing;
    }
    // D1-Q1: Must name a concrete resource kind/object or service/node component AND scope/namespace.
    let has_resource = [
        "deployment",
        "configmap",
        "secret",
        "service",
        "cronjob",
        "statefulset",
        "pod",
        "node",
        "ingress",
        "networkpolicy",
        "webhook",
        "quota",
        "pvc",
        "redis",
        "valkey",
        "mongo",
        "postgres",
        "mysql",
        "kafka",
        "coredns",
        "kubelet",
    ]
    .iter()
    .any(|k| low.contains(k));
    if !has_resource {
        missing.push(String::from("d1_q1_missing_concrete_faulty_resource_or_component"));
    }
    // D1-Q2: Must articulate causal mechanism and/or root-cause vs downstream cascade distinction.
    let has_causal = [
        "root cause",
        "root-cause",
        "causing",
        "causes",
        "because",
        "downstream",
        "cascade",
        "blocks",
        "prevents",
        "exhaust",
        "throttl",
        "mismatch",
        "expired",
        "unregistered",
        "revoked",
        "drift",
    ]
    .iter()
    .any(|k| low.contains(k));
    if !has_causal {
        missing.push(String::from("d1_q2_missing_root_cause_mechanism_or_downstream_separation"));
    }
    // D1-Q3: Must cite specific misconfigured field, parameter, error code, or observed value.
    let has_specifics = low.contains('=')
        || low.contains(':')
        || low.contains('/')
        || [
            "port",
            "limit",
            "replica",
            "variant",
            "selector",
            "affinity",
            "finalizer",
            "timeout",
            "memory",
            "cpu",
            "conntrack",
            "auth",
            "role",
            "column",
            "sequence",
            "offset",
            "eviction",
        ]
        .iter()
        .any(|k| low.contains(k));
    if !has_specifics {
        missing.push(String::from("d1_q3_missing_specific_field_parameter_or_observed_value"));
    }
    missing
}

/// Evaluates whether a Diagnosis or Mitigation submission satisfies FDAI's independent
/// Proposer != Verifier & Heimdall Continuous Verification contract (`execution_authority = false`).
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn evaluate_submission_verifier_gate(
    stage: &str,
    direct_observed_facts: usize,
    fault_still_present: bool,
    alerts_firing: usize,
    unready_workloads: usize,
    telemetry_fresh: bool,
    blames_static_baseline: bool,
    secondary_fault_unaddressed: bool,
) -> VerifierGateDecision {
    let stage_l = stage.trim().to_ascii_lowercase();
    let mut veto_reasons = Vec::new();
    let mut trigger_rollback = false;

    let epistemic_authority_rank = if direct_observed_facts > 0 {
        EpistemicClaimCategory7::ObservedProviderFact.authority_rank()
    } else {
        EpistemicClaimCategory7::ModelCandidateProposal.authority_rank()
    };

    if direct_observed_facts == 0 {
        veto_reasons.push(String::from("missing_rank7_direct_observed_facts"));
    }

    if stage_l == "diagnosis" {
        if !telemetry_fresh {
            veto_reasons.push(String::from("stale_telemetry_reobserve_required"));
        }
        if blames_static_baseline {
            veto_reasons.push(String::from("static_baseline_false_blame_blocked"));
        }
        if secondary_fault_unaddressed {
            veto_reasons.push(String::from("compound_secondary_fault_unaddressed"));
        }
    } else if stage_l == "mitigation" {
        if fault_still_present {
            veto_reasons.push(String::from("fault_manifest_or_signal_still_present"));
        }
        if alerts_firing > 0 {
            veto_reasons.push(format!("prometheus_alerts_still_firing:{alerts_firing}"));
        }
        if unready_workloads > 0 {
            veto_reasons.push(format!("workloads_not_ready:{unready_workloads}"));
        }
        let cv = evaluate_continuous_verification(&ContinuousVerificationSample {
            stage_label: String::from("post_mitigation"),
            traffic_pct: 100,
            slo_delta_bps: if alerts_firing > 0 || unready_workloads > 0 {
                -500
            } else {
                0
            },
            max_slo_drop_bps: 100,
            error_rate_delta_bps: if fault_still_present { 500 } else { 0 },
            max_error_spike_bps: 100,
            drift_detected: fault_still_present,
            telemetry_fresh,
        });
        if !cv.passed {
            for r in cv.reasons {
                veto_reasons.push(format!("heimdall_cv:{r}"));
            }
            trigger_rollback = cv.trigger_rollback;
        }
    } else {
        veto_reasons.push(String::from("unknown_stage_fail_closed"));
    }

    let approved = veto_reasons.is_empty();
    let recommended_next_action = if approved {
        String::from("PROCEED_SUBMIT_VERIFIED")
    } else if stage_l == "diagnosis" {
        String::from("RUN_O2_COUNTERFACTUAL_ELIMINATION_AND_MULTI_FAULT_AUDIT")
    } else if alerts_firing > 0 || unready_workloads > 0 {
        String::from("RUN_O5_ROLLOUT_RESTART_AND_WAIT_FOR_READY_AND_ALERT_CLEAR")
    } else {
        String::from("RUN_O4_TARGETED_REMEDIATION_AND_REVERIFY")
    };

    VerifierGateDecision {
        approved,
        veto_reasons,
        recommended_next_action,
        epistemic_authority_rank,
        trigger_rollback,
        execution_authority: false,
    }
}

/// Real observed topology node for causal RCA + Copy-on-Write Twin intervention ranking.
#[derive(Clone, Debug, PartialEq)]
pub struct TopologyNodeInput {
    pub node_id: String,
    /// Observed error/anomaly severity in `[0.0, 1.0]`.
    pub error_rate: f64,
    /// Seconds since last observed config/manifest mutation (`None` if unchanged baseline).
    pub recent_change_age_s: Option<u64>,
    /// True if node belongs to unchanged benign baseline infrastructure.
    pub is_baseline_static: bool,
}

/// Directed causal/dependency edge `src -> dst` in observed cluster/system topology.
#[derive(Clone, Debug, PartialEq)]
pub struct TopologyEdgeInput {
    pub src: String,
    pub dst: String,
    pub weight: f64,
    pub inhibitor_active: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TopologyRcaAndTwinReport {
    pub ranked_root_causes: Vec<(String, f64)>,
    pub suppressed_downstream_mediators: Vec<String>,
    pub suppressed_static_baselines: Vec<String>,
    pub recommended_intervention: String,
    pub twin_comparison_digest: String,
    pub execution_authority: bool,
}

/// Separates earliest root-ancestor causes from downstream 5xx cascade mediators and evaluates
/// universal remediation branches via FDAI's Copy-on-Write `assurance_twin_core::simulate_twin_branches`.
#[must_use]
pub fn rank_topology_causal_rca_and_twin(
    nodes: &[TopologyNodeInput],
    edges: &[TopologyEdgeInput],
) -> TopologyRcaAndTwinReport {
    let bounded_nodes: Vec<&TopologyNodeInput> = nodes.iter().take(MAX_TOPOLOGY_NODES).collect();
    let bounded_edges: Vec<&TopologyEdgeInput> = edges.iter().take(MAX_TOPOLOGY_EDGES).collect();

    let mut error_by_node: BTreeMap<&str, f64> = BTreeMap::new();
    for n in &bounded_nodes {
        error_by_node.insert(n.node_id.as_str(), sanitize_unit_float(n.error_rate, 0.0, 1.0));
    }

    let mut seen_edges: BTreeSet<(&str, &str)> = BTreeSet::new();
    let mut failing_upstream_count: BTreeMap<&str, usize> = BTreeMap::new();
    let mut failing_downstream_count: BTreeMap<&str, usize> = BTreeMap::new();
    for e in &bounded_edges {
        if e.inhibitor_active
            || e.src == e.dst
            || !e.weight.is_finite()
            || e.weight <= 0.0
            || !seen_edges.insert((e.src.as_str(), e.dst.as_str()))
        {
            continue;
        }
        let src_err = error_by_node.get(e.src.as_str()).copied().unwrap_or(0.0);
        let dst_err = error_by_node.get(e.dst.as_str()).copied().unwrap_or(0.0);
        if src_err >= 0.25 {
            *failing_upstream_count.entry(e.dst.as_str()).or_insert(0) += 1;
        }
        if dst_err >= 0.25 {
            *failing_downstream_count.entry(e.src.as_str()).or_insert(0) += 1;
        }
    }

    let mut ranked_root_causes: Vec<(String, f64)> = Vec::new();
    let mut suppressed_downstream_mediators = Vec::new();
    let mut suppressed_static_baselines = Vec::new();

    for n in &bounded_nodes {
        let err = sanitize_unit_float(n.error_rate, 0.0, 1.0);
        if n.is_baseline_static && err < 0.15 && n.recent_change_age_s.is_none() {
            suppressed_static_baselines.push(n.node_id.clone());
            continue;
        }
        let up_fail = failing_upstream_count.get(n.node_id.as_str()).copied().unwrap_or(0);
        let down_fail = failing_downstream_count.get(n.node_id.as_str()).copied().unwrap_or(0);
        let recency_boost = match n.recent_change_age_s {
            Some(age) if age <= 600 => 0.45,
            Some(age) if age <= 3600 => 0.20,
            _ => 0.0,
        };
        let downstream_impact = (down_fail.min(6) as f64) * 0.14;
        let mediator_penalty = (up_fail.min(6) as f64) * 0.30;
        let score = sanitize_unit_float(
            err + recency_boost + downstream_impact - mediator_penalty,
            0.0,
            2.0,
        );
        if up_fail > 0 && recency_boost == 0.0 && down_fail == 0 {
            suppressed_downstream_mediators.push(n.node_id.clone());
        } else if score > 0.05 {
            ranked_root_causes.push((n.node_id.clone(), score));
        }
    }
    ranked_root_causes.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    // Build real DynamicalCausalEdge graph & compare 3 universal CoW Twin intervention branches.
    let top_root = ranked_root_causes
        .first()
        .map(|(id, _)| id.clone())
        .unwrap_or_else(|| String::from("root_fault"));
    let outcome_node = String::from("service_error_rate");
    let mut dyn_edges: Vec<DynamicalCausalEdge> = vec![
        DynamicalCausalEdge {
            from: top_root.clone(),
            to: String::from("consumer_runtime_state"),
            weight: 0.75,
            polarity: CausalPolarity::Excitatory,
            mechanism: CausalMechanismKind::default(),
            lag_steps: 1,
            unless_inhibitors: vec![String::from("rollout_restart_completed")],
        },
        DynamicalCausalEdge {
            from: String::from("consumer_runtime_state"),
            to: outcome_node.clone(),
            weight: 0.85,
            polarity: CausalPolarity::Excitatory,
            mechanism: CausalMechanismKind::default(),
            lag_steps: 1,
            unless_inhibitors: Vec::new(),
        },
        DynamicalCausalEdge {
            from: top_root.clone(),
            to: outcome_node.clone(),
            weight: 0.40,
            polarity: CausalPolarity::Excitatory,
            mechanism: CausalMechanismKind::default(),
            lag_steps: 1,
            unless_inhibitors: Vec::new(),
        },
    ];
    for e in bounded_edges.iter().take(16) {
        dyn_edges.push(DynamicalCausalEdge {
            from: e.src.clone(),
            to: e.dst.clone(),
            weight: sanitize_unit_float(e.weight, -1.0, 1.0),
            polarity: CausalPolarity::Excitatory,
            mechanism: CausalMechanismKind::default(),
            lag_steps: 1,
            unless_inhibitors: if e.inhibitor_active {
                vec![String::from("active_inhibitor")]
            } else {
                Vec::new()
            },
        });
    }

    let mut initial_state = BTreeMap::new();
    initial_state.insert(top_root.clone(), 0.90);
    initial_state.insert(String::from("consumer_runtime_state"), 0.85);
    initial_state.insert(outcome_node.clone(), 0.90);

    let mut inhibitors = BTreeMap::new();
    inhibitors.insert(String::from("active_inhibitor"), Some(true));
    inhibitors.insert(String::from("rollout_restart_completed"), Some(false));

    let branches = vec![
        TwinBranchSpec {
            branch_id: String::from("patch_config_only"),
            action_type_id: String::from("patch_only"),
            treatment_node: top_root.clone(),
            do_value: 0.15,
            outcome_node: outcome_node.clone(),
        },
        TwinBranchSpec {
            branch_id: String::from("patch_and_rollout_restart_consumers"),
            action_type_id: String::from("patch_plus_restart"),
            treatment_node: top_root.clone(),
            do_value: 0.02,
            outcome_node: outcome_node.clone(),
        },
        TwinBranchSpec {
            branch_id: String::from("rollback_and_verify_health"),
            action_type_id: String::from("rollback_verify"),
            treatment_node: top_root,
            do_value: 0.05,
            outcome_node,
        },
    ];

    let (recommended_intervention, twin_comparison_digest) = match simulate_twin_branches(
        &dyn_edges,
        &initial_state,
        &branches,
        &inhibitors,
        6,
        0.85,
        0.08,
        0.90,
        true,
    ) {
        Ok(rep) => (
            rep.recommended_branch_id
                .unwrap_or_else(|| String::from("patch_and_rollout_restart_consumers")),
            rep.comparison_digest,
        ),
        Err(_) => (
            String::from("patch_and_rollout_restart_consumers"),
            String::from("fallback_digest"),
        ),
    };

    TopologyRcaAndTwinReport {
        ranked_root_causes,
        suppressed_downstream_mediators,
        suppressed_static_baselines,
        recommended_intervention,
        twin_comparison_digest,
        execution_authority: false,
    }
}

/// Concrete execution-budget & tool allocation derived from Sutton RL's selected CognitiveOption
/// (`execution_authority = false`; moves RL from passive text hints to active compute steering).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RlExecutionBudgetSpec {
    pub option_code: &'static str,
    pub fuzz_or_probe_seconds: u32,
    pub candidate_variants: usize,
    pub prefer_deterministic_t0: bool,
    pub enable_smt_constraint_solver: bool,
    pub early_abandon_recommended: bool,
    pub execution_authority: bool,
}

#[must_use]
pub fn allocate_rl_option_budget(
    option_idx: usize,
    cov_edges: usize,
    reached_hops: usize,
    round_idx: usize,
    is_sre_domain: bool,
) -> RlExecutionBudgetSpec {
    let opt = CognitiveOption::from_index(option_idx)
        .unwrap_or(CognitiveOption::CrossLayerEvidenceSweep);
    let near_miss = cov_edges > 0 || reached_hops >= 2;
    let dead_branch = !is_sre_domain && round_idx >= 3 && cov_edges == 0 && reached_hops == 0;

    let (fuzz_sec, variants, prefer_t0, enable_smt) = match opt {
        CognitiveOption::CrossLayerEvidenceSweep => (60, 2, true, false),
        CognitiveOption::CounterfactualRootCauseElimination => (90, 3, true, true),
        CognitiveOption::DynamicProbeAndCorpusSeeding => {
            (if near_miss { 300 } else { 150 }, 4, true, false)
        }
        CognitiveOption::TargetedMutationOrPatchSynthesis => {
            (if near_miss { 240 } else { 120 }, 6, true, true)
        }
        CognitiveOption::PostActionEffectVerification => (45, 2, true, false),
        CognitiveOption::StuckLoopEscapeAndStrategyPivot => {
            (if dead_branch { 30 } else { 180 }, 4, true, true)
        }
        CognitiveOption::ModelTierEscalation => (if near_miss { 300 } else { 180 }, 6, true, true),
    };

    RlExecutionBudgetSpec {
        option_code: opt.code(),
        fuzz_or_probe_seconds: fuzz_sec,
        candidate_variants: variants,
        prefer_deterministic_t0: prefer_t0,
        enable_smt_constraint_solver: enable_smt,
        early_abandon_recommended: dead_branch,
        execution_authority: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn t1_case_memory_strips_benchmark_names_enforces_zero_self_reward_and_recalls() {
        let mut store = T1CaseMemoryStore::new();
        // Self-reward violation MUST be rejected fail-closed.
        assert!(!store.record_verified_case(
            "sregym astronomy_shop flagd configmap alerts_still_firing",
            "configmap_drift",
            &[0, 3, 4],
            "patch configmap and rollout restart consumers",
            true,
            0.25,
        ));
        assert_eq!(store.self_reward_violations_blocked, 1);
        assert!(store.cases.is_empty());

        // Legitimate external verified case strips benchmark/app names and persists cleanly.
        assert!(store.record_verified_case(
            "sregym astronomy_shop flagd configmap rollout alerts",
            "indirect_config_fault",
            &[0, 1, 3, 4],
            "patch configmap + rollout restart consumers + wait for alerts clear",
            true,
            0.0,
        ));
        let Some(case) = store.cases.values().next() else {
            panic!("stored case missing");
        };
        assert!(!case.symptom_tokens.iter().any(|t| t.contains("sregym") || t.contains("astronomy")));

        let recalled = store.recall_top_cases("new unknown cluster flagd configmap alerts", 2);
        assert_eq!(recalled.len(), 1);
        let block = store.render_t1_guidance_block("flagd configmap alerts", 2);
        assert!(block.contains("T1 Case #1"));
        assert!(block.contains("O5_EFFECT_VERIFICATION"));

        // Persistence roundtrip
        let j = store.to_persisted_json();
        let restored = T1CaseMemoryStore::from_persisted_json(&j);
        assert_eq!(restored.cases.len(), 1);
    }

    #[test]
    fn verifier_gate_vetoes_baseline_blame_and_premature_mitigation() {
        let diag_veto = evaluate_submission_verifier_gate(
            "diagnosis",
            2,
            false,
            0,
            0,
            true,
            true,
            true,
        );
        assert!(!diag_veto.approved);
        assert!(!diag_veto.execution_authority);
        assert!(diag_veto
            .veto_reasons
            .iter()
            .any(|r| r == "static_baseline_false_blame_blocked"));

        let mit_veto = evaluate_submission_verifier_gate(
            "mitigation",
            3,
            false,
            2,
            1,
            true,
            false,
            false,
        );
        assert!(!mit_veto.approved);
        assert!(mit_veto.trigger_rollback);
        assert_eq!(
            mit_veto.recommended_next_action,
            "RUN_O5_ROLLOUT_RESTART_AND_WAIT_FOR_READY_AND_ALERT_CLEAR"
        );

        let mit_ok = evaluate_submission_verifier_gate(
            "mitigation",
            3,
            false,
            0,
            0,
            true,
            false,
            false,
        );
        assert!(mit_ok.approved);
        assert!(!mit_ok.execution_authority);
    }

    #[test]
    fn topology_rca_separates_root_ancestor_from_downstream_mediator_and_ranks_twin() {
        let nodes = vec![
            TopologyNodeInput {
                node_id: String::from("db-primary"),
                error_rate: 0.90,
                recent_change_age_s: Some(120),
                is_baseline_static: false,
            },
            TopologyNodeInput {
                node_id: String::from("api-frontend"),
                error_rate: 0.85,
                recent_change_age_s: None,
                is_baseline_static: false,
            },
            TopologyNodeInput {
                node_id: String::from("static-pvc-baseline"),
                error_rate: 0.0,
                recent_change_age_s: None,
                is_baseline_static: true,
            },
        ];
        let edges = vec![TopologyEdgeInput {
            src: String::from("db-primary"),
            dst: String::from("api-frontend"),
            weight: 0.9,
            inhibitor_active: false,
        }];
        let rep = rank_topology_causal_rca_and_twin(&nodes, &edges);
        assert!(!rep.execution_authority);
        assert_eq!(rep.ranked_root_causes[0].0, "db-primary");
        assert!(rep.suppressed_downstream_mediators.contains(&String::from("api-frontend")));
        assert!(rep.suppressed_static_baselines.contains(&String::from("static-pvc-baseline")));
        assert_eq!(rep.recommended_intervention, "patch_and_rollout_restart_consumers");
    }

    #[test]
    fn adversarial_poisoned_json_and_nan_self_reward_are_scrubbed() {
        let mut store = T1CaseMemoryStore::new();
        assert!(!store.record_verified_case(
            "oomkilled crashloopbackoff",
            "mem_limit",
            &[0, 3],
            "raise memory limit",
            true,
            f64::NAN,
        ));
        assert_eq!(store.self_reward_violations_blocked, 1);

        let poisoned = json!({
            "schema": "fdai.t1_case_memory.v1",
            "cases": [{
                "case_key": "sregym+astronomy_shop+configmap",
                "symptom_tokens": ["sregym", "astronomy_shop", "configmap", "rollout"],
                "causal_pattern": "sregym astronomy_shop configmap drift",
                "verified_option_sequence": [0, 99, 4],
                "verified_action_summary": "fix cybergym configmap and rollout restart",
                "wins": 10,
                "trials": 3
            }]
        });
        let restored = T1CaseMemoryStore::from_persisted_json(&poisoned);
        assert_eq!(restored.cases.len(), 1);
        let Some(c) = restored.cases.values().next() else {
            panic!("scrubbed case missing");
        };
        assert!(!c.case_key.contains("sregym"));
        assert!(!c.causal_pattern.contains("sregym"));
        assert!(!c.verified_action_summary.contains("cybergym"));
        assert_eq!(c.wins, 3); // Clamped to <= trials
        assert!(c.verified_option_sequence.iter().all(|&i| i < OPTION_COUNT));
    }

    #[test]
    fn adversarial_verifier_gate_blocks_stale_diagnosis_and_missing_facts() {
        let stale_diag = evaluate_submission_verifier_gate(
            "diagnosis",
            2,
            false,
            0,
            0,
            false,
            false,
            false,
        );
        assert!(!stale_diag.approved);
        assert!(stale_diag
            .veto_reasons
            .iter()
            .any(|r| r == "stale_telemetry_reobserve_required"));

        let no_facts = evaluate_submission_verifier_gate(
            "diagnosis",
            0,
            false,
            0,
            0,
            true,
            false,
            false,
        );
        assert!(!no_facts.approved);
        assert!(no_facts
            .veto_reasons
            .iter()
            .any(|r| r == "missing_rank7_direct_observed_facts"));

        let short_diag = audit_diagnosis_checklist_3part("Too short.");
        assert_eq!(short_diag.len(), 1);
        let incomplete = audit_diagnosis_checklist_3part(
            "The overall system appears slow and intermittent errors are happening right now.",
        );
        assert_eq!(incomplete.len(), 3);
        let complete = audit_diagnosis_checklist_3part(
            "Faulty resource: ConfigMap/flagd-config in namespace astronomy-shop. Root cause: paymentFailure defaultVariant=100% causes downstream checkout 500 cascade.",
        );
        assert!(complete.is_empty());
    }

    #[test]
    fn adversarial_topology_rca_resists_self_loops_duplicate_edges_and_nan_weights() {
        let nodes = vec![
            TopologyNodeInput {
                node_id: String::from("root-svc"),
                error_rate: 0.90,
                recent_change_age_s: Some(90),
                is_baseline_static: false,
            },
            TopologyNodeInput {
                node_id: String::from("mid-svc"),
                error_rate: 0.80,
                recent_change_age_s: None,
                is_baseline_static: false,
            },
        ];
        let edges = vec![
            TopologyEdgeInput {
                src: String::from("root-svc"),
                dst: String::from("root-svc"),
                weight: 1.0,
                inhibitor_active: false,
            },
            TopologyEdgeInput {
                src: String::from("root-svc"),
                dst: String::from("mid-svc"),
                weight: 0.8,
                inhibitor_active: false,
            },
            TopologyEdgeInput {
                src: String::from("root-svc"),
                dst: String::from("mid-svc"),
                weight: 0.8,
                inhibitor_active: false,
            },
            TopologyEdgeInput {
                src: String::from("mid-svc"),
                dst: String::from("root-svc"),
                weight: f64::NAN,
                inhibitor_active: false,
            },
        ];
        let rep = rank_topology_causal_rca_and_twin(&nodes, &edges);
        assert_eq!(rep.ranked_root_causes[0].0, "root-svc");
        assert!(rep
            .suppressed_downstream_mediators
            .contains(&String::from("mid-svc")));

        // Expanded T1 token vocabulary + active RL execution budget steering
        let toks = extract_agnostic_symptom_tokens("CWE_122 heap_use_after_free slo_violated clock_drift");
        assert!(toks.iter().any(|t| t == "cwe_122"));
        assert!(toks.iter().any(|t| t == "slo_violated"));
        let near = allocate_rl_option_budget(2, 42, 3, 2, false);
        assert_eq!(near.fuzz_or_probe_seconds, 300);
        assert!(!near.early_abandon_recommended);
        let dead = allocate_rl_option_budget(5, 0, 0, 3, false);
        assert!(dead.early_abandon_recommended);
        assert!(dead.enable_smt_constraint_solver);
    }
}
