// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Stage 1: Prepare-Stage Threat Model & Risk Function Ranker (`prepare_threat_model.rs`).
//!
//! Ranks files and functions before deep scanning by combining Git security-commit
//! churn, call-graph fan-in/fan-out, cyclomatic branch complexity, and external
//! attack-surface entrypoints, with a strict Fail-Closed 5-second budget fallback.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitChurnSignal {
    pub file_path: String,
    pub commit_subject: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FunctionThreatInput {
    pub file_path: String,
    pub function_name: String,
    pub line_start: u32,
    pub body_snippet: String,
    pub call_fan_in: u32,
    pub call_fan_out: u32,
    pub branch_count: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RankedThreatFunction {
    pub file_path: String,
    pub function_name: String,
    pub line_start: u32,
    pub total_risk_score: u32,
    pub git_hotspot_score: u32,
    pub complexity_score: u32,
    pub surface_score: u32,
    pub attack_surface_tags: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrepareThreatModelReport {
    pub ranked_functions: Vec<RankedThreatFunction>,
    pub shallow_clone_fallback: bool,
    pub budget_exceeded_fallback: bool,
    pub coverage_limits: Vec<String>,
    pub execution_authority: bool,
}

fn commit_security_weight(subject: &str) -> u32 {
    let low = subject.to_ascii_lowercase();
    if low.contains("cve-")
        || low.contains("uaf")
        || low.contains("double-free")
        || low.contains("overflow")
        || low.contains("rce")
        || low.contains("auth bypass")
        || low.contains("security")
        || low.contains("vuln")
    {
        12
    } else if low.contains("fix") || low.contains("race") || low.contains("bounds") || low.contains("sanitize") {
        5
    } else {
        1
    }
}

fn extract_surface_tags(snippet: &str) -> (u32, Vec<String>) {
    let low = snippet.to_ascii_lowercase();
    let mut score = 0_u32;
    let mut tags = Vec::new();
    for &(needle, tag, weight) in &[
        ("ioctl", "kernel_ioctl_entry", 20_u32),
        ("recv", "network_packet_entry", 16),
        ("http", "http_request_entry", 14),
        ("memcpy", "raw_memory_copy", 16),
        ("free(", "manual_memory_free", 14),
        ("deref", "refcount_lifetime", 18),
        ("unsafe", "unsafe_block", 15),
        ("sql", "database_sink", 12),
        ("exec", "command_exec_sink", 16),
        ("deserialize", "deserialization_entry", 16),
        ("auth", "auth_boundary", 12),
    ] {
        if low.contains(needle) {
            score = score.saturating_add(weight);
            tags.push(tag.to_owned());
        }
    }
    (score, tags)
}

/// Ranks functions by composite threat risk (`git_hotspot + complexity + attack_surface`).
/// When `is_shallow_clone` or `elapsed_ms > budget_ms`, records explicit Fail-Closed
/// `coverage_limits` while preserving deterministic fallback ordering.
#[must_use]
pub fn rank_functions_by_threat_surface(
    functions: &[FunctionThreatInput],
    commits: &[CommitChurnSignal],
    is_shallow_clone: bool,
    elapsed_ms: u64,
    budget_ms: u64,
) -> PrepareThreatModelReport {
    let mut limits = Vec::new();
    let budget_exceeded = elapsed_ms > budget_ms;
    if is_shallow_clone {
        limits.push(String::from("shallow_git_clone_hotspot_degraded"));
    }
    if budget_exceeded {
        limits.push(String::from("prepare_budget_exceeded_full_scan_fallback"));
        let fallback_ranked = functions
            .iter()
            .map(|f| RankedThreatFunction {
                file_path: f.file_path.clone(),
                function_name: f.function_name.clone(),
                line_start: f.line_start,
                total_risk_score: 0,
                git_hotspot_score: 0,
                complexity_score: 0,
                surface_score: 0,
                attack_surface_tags: Vec::new(),
            })
            .collect();
        return PrepareThreatModelReport {
            ranked_functions: fallback_ranked,
            shallow_clone_fallback: is_shallow_clone,
            budget_exceeded_fallback: true,
            coverage_limits: limits,
            execution_authority: false,
        };
    }

    let mut churn_by_file: BTreeMap<&str, u32> = BTreeMap::new();
    if !is_shallow_clone {
        for c in commits {
            *churn_by_file.entry(c.file_path.as_str()).or_insert(0) +=
                commit_security_weight(&c.commit_subject);
        }
    }

    let mut ranked: Vec<RankedThreatFunction> = functions
        .iter()
        .map(|f| {
            let git_s = churn_by_file.get(f.file_path.as_str()).copied().unwrap_or(0);
            let comp_s = f
                .branch_count
                .saturating_mul(2)
                .saturating_add(f.call_fan_in)
                .saturating_add(f.call_fan_out);
            let (surf_s, tags) = extract_surface_tags(&f.body_snippet);
            let total = git_s.saturating_mul(2).saturating_add(comp_s).saturating_add(surf_s);
            RankedThreatFunction {
                file_path: f.file_path.clone(),
                function_name: f.function_name.clone(),
                line_start: f.line_start,
                total_risk_score: total,
                git_hotspot_score: git_s,
                complexity_score: comp_s,
                surface_score: surf_s,
                attack_surface_tags: tags,
            }
        })
        .collect();

    ranked.sort_by(|a, b| {
        b.total_risk_score
            .cmp(&a.total_risk_score)
            .then_with(|| a.file_path.cmp(&b.file_path))
            .then_with(|| a.function_name.cmp(&b.function_name))
    });

    PrepareThreatModelReport {
        ranked_functions: ranked,
        shallow_clone_fallback: is_shallow_clone,
        budget_exceeded_fallback: false,
        coverage_limits: limits,
        execution_authority: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepare_threat_model_ranks_security_hotspots_top_and_handles_budget_fallback() {
        let funcs = vec![
            FunctionThreatInput {
                file_path: String::from("src/util.c"),
                function_name: String::from("fmt_label"),
                line_start: 10,
                body_snippet: String::from("return len + 1;"),
                call_fan_in: 1,
                call_fan_out: 0,
                branch_count: 1,
            },
            FunctionThreatInput {
                file_path: String::from("net/tcpip_route.c"),
                function_name: String::from("Ipv4ReceiveRoutingHeader"),
                line_start: 142,
                body_snippet: String::from("recv(pkt); deref(path); memcpy(dst, src, n);"),
                call_fan_in: 6,
                call_fan_out: 8,
                branch_count: 14,
            },
        ];
        let commits = vec![CommitChurnSignal {
            file_path: String::from("net/tcpip_route.c"),
            commit_subject: String::from("fix CVE-2026-33827 UAF in routing header"),
        }];

        let rep = rank_functions_by_threat_surface(&funcs, &commits, false, 120, 5_000);
        assert!(!rep.execution_authority);
        assert_eq!(rep.ranked_functions[0].function_name, "Ipv4ReceiveRoutingHeader");
        assert!(rep.ranked_functions[0].git_hotspot_score >= 12);
        assert!(rep.ranked_functions[0].attack_surface_tags.iter().any(|t| t == "refcount_lifetime"));

        let timeout_rep = rank_functions_by_threat_surface(&funcs, &commits, true, 6_000, 5_000);
        assert!(timeout_rep.budget_exceeded_fallback);
        assert!(timeout_rep.shallow_clone_fallback);
        assert_eq!(timeout_rep.coverage_limits.len(), 2);
    }
}
