// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Staged Static Taint Analysis for CI/CD Workflows & Actions (`cicd_taint_flow.rs`,
//! grounded in ARGUS USENIX Security 2023 + Supply Chain Reaction IEEE 2025/26).
//!
//! Tracks untrusted event expressions (`github.event.issue.title`, `pull_request.head.ref`,
//! `comment.body`) across multi-step workflow `env` / `outputs` propagation into shell sinks
//! (`run:`) and unpinned third-party actions, plus call-graph symbol reachability CVE triage.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde::{Deserialize, Serialize};

/// Untrusted CI/CD trigger expression sources modeled after ARGUS (USENIX Sec'23).
pub const UNTRUSTED_WORKFLOW_SOURCES: &[&str] = &[
    "github.event.issue.title",
    "github.event.issue.body",
    "github.event.pull_request.title",
    "github.event.pull_request.body",
    "github.event.pull_request.head.ref",
    "github.event.pull_request.head.label",
    "github.event.comment.body",
    "github.event.review.body",
    "github.event.discussion.body",
    "github.head_ref",
];

/// One workflow step extracted statically from GitHub Actions / Azure Pipelines YAML.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowStepSpec {
    pub step_id: String,
    pub env_bindings: BTreeMap<String, String>,
    pub run_script: Option<String>,
    pub uses_action: Option<String>,
    pub outputs_written: BTreeMap<String, String>,
    pub uses_safe_env_indirection: bool,
}

/// Verified ARGUS-style multi-step CI/CD code-injection finding (CWE-78 / CWE-94).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CicdTaintFinding {
    pub finding_id: String,
    pub step_id: String,
    pub cwe_id: &'static str,
    pub source_expr: String,
    pub taint_chain: Vec<String>,
    pub sink_kind: &'static str,
    pub execution_authority: bool,
    pub shadow_only: bool,
}

fn contains_untrusted_expr(text: &str) -> Option<&'static str> {
    let lower = text.to_ascii_lowercase();
    UNTRUSTED_WORKFLOW_SOURCES
        .iter()
        .copied()
        .find(|src| lower.contains(src))
}

/// Runs staged static taint propagation across ordered workflow steps, tracking taint from
/// untrusted event expressions through `steps.<id>.outputs.<k>` into direct `${{ ... }}` shell sinks.
#[must_use]
pub fn analyze_workflow_staged_taint(steps: &[WorkflowStepSpec]) -> Vec<CicdTaintFinding> {
    let mut tainted_outputs: BTreeMap<String, (String, Vec<String>)> = BTreeMap::new();
    let mut findings = Vec::new();

    for step in steps {
        // 1. Propagate taint into step outputs (step N -> step N+k)
        for (out_key, out_expr) in &step.outputs_written {
            if let Some(src) = contains_untrusted_expr(out_expr) {
                let ref_key = format!("steps.{}.outputs.{}", step.step_id, out_key);
                tainted_outputs.insert(
                    ref_key.clone(),
                    (src.to_owned(), vec![src.to_owned(), ref_key]),
                );
            } else {
                for (prev_ref, (src, chain)) in tainted_outputs.clone() {
                    if out_expr.contains(&prev_ref) {
                        let ref_key = format!("steps.{}.outputs.{}", step.step_id, out_key);
                        let mut next_chain = chain;
                        next_chain.push(ref_key.clone());
                        tainted_outputs.insert(ref_key, (src, next_chain));
                        break;
                    }
                }
            }
        }

        // 2. Check direct inline `${{ ... }}` interpolation in `run:` shell scripts (unsafe sink).
        // Hardened: NEVER skip scanning `run_script` even if `uses_safe_env_indirection` is set,
        // because an inline `${{ ... }}` expression in `run:` is always shell-evaluated.
        if let Some(script) = &step.run_script {
            if script.contains("${{") {
                if let Some(src) = contains_untrusted_expr(script) {
                    findings.push(CicdTaintFinding {
                        finding_id: format!("ARGUS-DIRECT-{}", step.step_id),
                        step_id: step.step_id.clone(),
                        cwe_id: "CWE-78",
                        source_expr: src.to_owned(),
                        taint_chain: vec![src.to_owned(), format!("run:{}", step.step_id)],
                        sink_kind: "shell_expression_injection",
                        execution_authority: false,
                        shadow_only: true,
                    });
                }
                for (env_k, env_v) in &step.env_bindings {
                    if let Some(src) = contains_untrusted_expr(env_v) {
                        let env_expr = format!("env.{env_k}");
                        if script.contains(&env_expr) {
                            findings.push(CicdTaintFinding {
                                finding_id: format!("ARGUS-ENVEXPR-{}", step.step_id),
                                step_id: step.step_id.clone(),
                                cwe_id: "CWE-78",
                                source_expr: src.to_owned(),
                                taint_chain: vec![
                                    src.to_owned(),
                                    env_expr,
                                    format!("run:{}", step.step_id),
                                ],
                                sink_kind: "env_expression_shell_injection",
                                execution_authority: false,
                                shadow_only: true,
                            });
                        }
                    }
                }
                for (prev_ref, (src, chain)) in &tainted_outputs {
                    if script.contains(prev_ref) {
                        let mut full = chain.clone();
                        full.push(format!("run:{}", step.step_id));
                        findings.push(CicdTaintFinding {
                            finding_id: format!("ARGUS-STAGED-{}", step.step_id),
                            step_id: step.step_id.clone(),
                            cwe_id: "CWE-78",
                            source_expr: src.clone(),
                            taint_chain: full,
                            sink_kind: "staged_output_shell_injection",
                            execution_authority: false,
                            shadow_only: true,
                        });
                    }
                }
            }
        }

        // 3. Check unpinned third-party action (`uses: owner/repo@main` instead of 40-hex SHA)
        if let Some(uses) = &step.uses_action {
            if let Some((_, git_ref)) = uses.split_once('@') {
                let is_40_hex = git_ref.len() == 40
                    && git_ref.bytes().all(|b| b.is_ascii_hexdigit());
                if !is_40_hex && !uses.starts_with("./") {
                    findings.push(CicdTaintFinding {
                        finding_id: format!("ARGUS-UNPINNED-{}", step.step_id),
                        step_id: step.step_id.clone(),
                        cwe_id: "CWE-829",
                        source_expr: uses.clone(),
                        taint_chain: vec![uses.clone()],
                        sink_kind: "unpinned_third_party_action",
                        execution_authority: false,
                        shadow_only: true,
                    });
                }
            }
        }
    }
    findings
}

/// Supply Chain Reaction (IEEE 2025/26): Function/symbol-level call-graph reachability triage
/// separating reachable vulnerable dependency symbols from unreachable dormant CVEs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SymbolReachabilityTriage {
    pub cve_id: String,
    pub vulnerable_symbol: String,
    pub reachable_from_entrypoint: bool,
    pub call_chain: Vec<String>,
}

/// Computes BFS symbol-level reachability from application entrypoints through a static call graph.
#[must_use]
pub fn triage_cves_by_symbol_reachability(
    entrypoints: &[String],
    call_graph: &BTreeMap<String, Vec<String>>,
    cve_symbols: &[(String, String)],
    max_hops: usize,
) -> Vec<SymbolReachabilityTriage> {
    let mut visited: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let mut queue: VecDeque<(&str, Vec<String>)> = VecDeque::new();
    for ep in entrypoints {
        let path = vec![ep.clone()];
        visited.insert(ep.as_str(), path.clone());
        queue.push_back((ep.as_str(), path));
    }
    let mut expanded: BTreeSet<&str> = BTreeSet::new();
    while let Some((curr, path)) = queue.pop_front() {
        if path.len().saturating_sub(1) >= max_hops || !expanded.insert(curr) {
            continue;
        }
        if let Some(callees) = call_graph.get(curr) {
            for callee in callees {
                if !visited.contains_key(callee.as_str()) {
                    let mut next = path.clone();
                    next.push(callee.clone());
                    visited.insert(callee.as_str(), next.clone());
                    queue.push_back((callee.as_str(), next));
                }
            }
        }
    }

    cve_symbols
        .iter()
        .map(|(cve_id, sym)| match visited.get(sym.as_str()) {
            Some(chain) => SymbolReachabilityTriage {
                cve_id: cve_id.clone(),
                vulnerable_symbol: sym.clone(),
                reachable_from_entrypoint: true,
                call_chain: chain.clone(),
            },
            None => SymbolReachabilityTriage {
                cve_id: cve_id.clone(),
                vulnerable_symbol: sym.clone(),
                reachable_from_entrypoint: false,
                call_chain: Vec::new(),
            },
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn argus_staged_taint_detects_cross_step_injection_and_respects_safe_env_indirection() {
        let steps = vec![
            WorkflowStepSpec {
                step_id: String::from("parse"),
                env_bindings: BTreeMap::new(),
                run_script: None,
                uses_action: Some(String::from("actions/checkout@v4")),
                outputs_written: BTreeMap::from([(
                    String::from("title"),
                    String::from("${{ github.event.issue.title }}"),
                )]),
                uses_safe_env_indirection: false,
            },
            WorkflowStepSpec {
                step_id: String::from("deploy"),
                env_bindings: BTreeMap::new(),
                run_script: Some(String::from("echo \"${{ steps.parse.outputs.title }}\"")),
                uses_action: None,
                outputs_written: BTreeMap::new(),
                uses_safe_env_indirection: false,
            },
            WorkflowStepSpec {
                step_id: String::from("safe_step"),
                env_bindings: BTreeMap::from([(
                    String::from("SAFE_TITLE"),
                    String::from("${{ github.event.issue.title }}"),
                )]),
                run_script: Some(String::from("printf '%s' \"$SAFE_TITLE\"")),
                uses_action: Some(String::from(
                    "actions/checkout@b4ffde65f46336ab88eb53be808477a3936bae11",
                )),
                outputs_written: BTreeMap::new(),
                uses_safe_env_indirection: true,
            },
        ];
        let hits = analyze_workflow_staged_taint(&steps);
        assert!(hits.iter().any(|h| h.finding_id == "ARGUS-STAGED-deploy"));
        assert!(hits.iter().any(|h| h.finding_id == "ARGUS-UNPINNED-parse"));
        assert!(!hits.iter().any(|h| h.step_id == "safe_step"));
        assert!(hits.iter().all(|h| !h.execution_authority && h.shadow_only));
    }

    #[test]
    fn hardening_mixed_safe_env_flag_cannot_bypass_inline_expression_or_env_expr_injection() {
        let bypass_step = vec![WorkflowStepSpec {
            step_id: String::from("mixed_bypass"),
            env_bindings: BTreeMap::from([(
                String::from("RAW_REF"),
                String::from("${{ github.event.pull_request.head.ref }}"),
            )]),
            run_script: Some(String::from("echo \"${{ env.RAW_REF }}\"")),
            uses_action: None,
            outputs_written: BTreeMap::new(),
            uses_safe_env_indirection: true,
        }];
        let hits = analyze_workflow_staged_taint(&bypass_step);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].finding_id, "ARGUS-ENVEXPR-mixed_bypass");
    }

    #[test]
    fn supply_chain_symbol_reachability_separates_reachable_from_dormant_cve() {
        let call_graph = BTreeMap::from([
            (String::from("main"), vec![String::from("http::handle")]),
            (String::from("http::handle"), vec![String::from("xml::parse_unsafe")]),
            (String::from("unused::helper"), vec![String::from("zip::legacy_extract")]),
        ]);
        let triaged = triage_cves_by_symbol_reachability(
            &[String::from("main")],
            &call_graph,
            &[
                (String::from("CVE-2025-1001"), String::from("xml::parse_unsafe")),
                (String::from("CVE-2025-2002"), String::from("zip::legacy_extract")),
            ],
            8,
        );
        assert_eq!(triaged.len(), 2);
        assert!(triaged[0].reachable_from_entrypoint);
        assert_eq!(triaged[0].call_chain.len(), 3);
        assert!(!triaged[1].reachable_from_entrypoint);
        assert!(triaged[1].call_chain.is_empty());
    }
}
