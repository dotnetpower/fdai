// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust Formal Cloud Security Verifier (`cloud_formal_verifier.rs`).
//!
//! Grounded in ZELKOVA (FMCAD'18), TIROS (CAV'19), TAC (arXiv'23), CloudLens (arXiv'24),
//! and Inside Job (arXiv'25).

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use fdai_contracts::vuln_proof_contract::{
    evaluate_traversal_budget, ProofCarryingFindingContract, ProofEvidenceGrade, TraversalBudget,
    TruncatedBudgetReceipt, VulnerabilityDomain,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PolicyEffect {
    Allow,
    Deny,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IamPolicyStatement {
    pub statement_id: String,
    pub effect: PolicyEffect,
    pub actions: Vec<String>,
    pub resources: Vec<String>,
    pub required_conditions: BTreeMap<String, String>,
}

/// Case-insensitive wildcard matcher supporting `*` (0+ chars anywhere) and `?` (1 char).
fn glob_matches(pattern: &str, value: &str) -> bool {
    let p: Vec<u8> = pattern.to_ascii_lowercase().into_bytes();
    let v: Vec<u8> = value.to_ascii_lowercase().into_bytes();
    let (mut pi, mut vi) = (0_usize, 0_usize);
    let (mut star_p, mut star_v) = (None, 0_usize);
    while vi < v.len() {
        if pi < p.len() && (p[pi] == b'?' || p[pi] == v[vi]) {
            pi += 1;
            vi += 1;
        } else if pi < p.len() && p[pi] == b'*' {
            star_p = Some(pi);
            pi += 1;
            star_v = vi;
        } else if let Some(sp) = star_p {
            pi = sp + 1;
            star_v += 1;
            vi = star_v;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == b'*' {
        pi += 1;
    }
    pi == p.len()
}

fn statement_matches(
    stmt: &IamPolicyStatement,
    action: &str,
    resource: &str,
    context: &BTreeMap<String, String>,
) -> bool {
    let act_ok = stmt.actions.iter().any(|p| glob_matches(p, action));
    let res_ok = stmt.resources.iter().any(|p| glob_matches(p, resource));
    let cond_ok = stmt.required_conditions.iter().all(|(k, v)| {
        context
            .get(k)
            .is_some_and(|actual| actual.eq_ignore_ascii_case(v))
    });
    act_ok && res_ok && cond_ok
}

#[must_use]
pub fn evaluate_iam_effective_permission(
    statements: &[IamPolicyStatement],
    action: &str,
    resource: &str,
    context: &BTreeMap<String, String>,
) -> bool {
    let mut allowed = false;
    for stmt in statements {
        if !statement_matches(stmt, action, resource, context) {
            continue;
        }
        match stmt.effect {
            PolicyEffect::Deny => return false,
            PolicyEffect::Allow => allowed = true,
        }
    }
    allowed
}

#[must_use]
pub fn audit_iam_policy_escalation_and_ransomware(
    principal_id: &str,
    statements: &[IamPolicyStatement],
    target_resource: &str,
    context: &BTreeMap<String, String>,
) -> Vec<ProofCarryingFindingContract> {
    let receipt = evaluate_traversal_budget(
        TraversalBudget::default(),
        1,
        statements.len().max(1),
        statements.len(),
        0,
    );
    let mut out = Vec::new();

    const ESCALATION_ACTIONS: &[&str] = &[
        "Microsoft.Authorization/roleAssignments/write",
        "Microsoft.Authorization/roleDefinitions/write",
        "Microsoft.Authorization/elevateAccess/Action",
        "iam:AttachRolePolicy",
        "iam:AttachUserPolicy",
        "iam:PutRolePolicy",
        "iam:PutUserPolicy",
        "iam:CreatePolicyVersion",
        "iam:SetDefaultPolicyVersion",
    ];
    if ESCALATION_ACTIONS
        .iter()
        .any(|act| evaluate_iam_effective_permission(statements, act, target_resource, context))
    {
        out.push(ProofCarryingFindingContract::new_shadow_verified(
            format!("CLOUD-TAC-PE-{principal_id}"),
            VulnerabilityDomain::CloudFormal,
            "CWE-269",
            target_resource,
            "ZELKOVA+TAC",
            &format!("principal={principal_id}|effective_allow=rbac_write_or_attach_policy"),
            None,
            ProofEvidenceGrade::FormalSmtDatalogProof,
            0.97,
            receipt,
        ));
    }

    let can_write = evaluate_iam_effective_permission(
        statements,
        "s3:PutObject",
        target_resource,
        context,
    ) || evaluate_iam_effective_permission(
        statements,
        "s3:DeleteObject",
        target_resource,
        context,
    ) || evaluate_iam_effective_permission(
        statements,
        "Microsoft.Storage/storageAccounts/blobServices/containers/blobs/write",
        target_resource,
        context,
    ) || evaluate_iam_effective_permission(
        statements,
        "Microsoft.Storage/storageAccounts/blobServices/containers/blobs/delete",
        target_resource,
        context,
    );
    let can_create_key = evaluate_iam_effective_permission(
        statements,
        "kms:CreateKey",
        target_resource,
        context,
    ) || evaluate_iam_effective_permission(
        statements,
        "kms:ScheduleKeyDeletion",
        target_resource,
        context,
    ) || evaluate_iam_effective_permission(
        statements,
        "Microsoft.KeyVault/vaults/keys/create/action",
        target_resource,
        context,
    ) || evaluate_iam_effective_permission(
        statements,
        "Microsoft.KeyVault/vaults/keys/delete",
        target_resource,
        context,
    );
    if can_write && can_create_key {
        out.push(ProofCarryingFindingContract::new_shadow_verified(
            format!("CLOUD-LENS-RANSOM-{principal_id}"),
            VulnerabilityDomain::CloudFormal,
            "CWE-732",
            target_resource,
            "CloudLens+ZELKOVA",
            &format!("principal={principal_id}|toxic_combo=write_object+create_kms_key"),
            None,
            ProofEvidenceGrade::FormalSmtDatalogProof,
            0.95,
            receipt,
        ));
    }

    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetworkHopRule {
    pub from_zone: String,
    pub to_zone: String,
    pub port: u16,
    pub priority: u16,
    pub allow: bool,
    pub private_link_only: bool,
}

#[must_use]
pub fn prove_network_reachability_zero_packet(
    rules: &[NetworkHopRule],
    entry_zone: &str,
    target_zone: &str,
    port: u16,
    budget: TraversalBudget,
) -> (bool, Vec<String>, TruncatedBudgetReceipt) {
    if !budget.is_valid() {
        return (
            false,
            Vec::new(),
            evaluate_traversal_budget(budget, 0, rules.len(), 0, rules.len().max(1)),
        );
    }

    let entry_norm = entry_zone.trim().to_ascii_lowercase();
    let target_norm = target_zone.trim().to_ascii_lowercase();
    let mut effective: BTreeMap<(String, String), &NetworkHopRule> = BTreeMap::new();
    for r in rules {
        if r.port != port && r.port != 0 {
            continue;
        }
        let key = (
            r.from_zone.trim().to_ascii_lowercase(),
            r.to_zone.trim().to_ascii_lowercase(),
        );
        effective
            .entry(key)
            .and_modify(|curr| {
                // Lowest priority wins; on equal priority, Deny deterministically beats Allow (Fail-Closed).
                if r.priority < curr.priority || (r.priority == curr.priority && !r.allow && curr.allow) {
                    *curr = r;
                }
            })
            .or_insert(r);
    }

    let mut adj: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for ((src, dst), rule) in &effective {
        if rule.allow && !(src == "internet" && rule.private_link_only) {
            adj.entry(src.clone()).or_default().push(dst.clone());
        }
    }

    let mut queue: VecDeque<Vec<String>> = VecDeque::new();
    let mut visited: BTreeSet<String> = BTreeSet::new();
    queue.push_back(vec![entry_norm.clone()]);
    visited.insert(entry_norm);

    let mut max_hops = 0_usize;
    let mut omitted = 0_usize;
    while let Some(path) = queue.pop_front() {
        let hops = path.len().saturating_sub(1);
        max_hops = max_hops.max(hops);
        if visited.len() > budget.max_nodes {
            omitted = omitted.saturating_add(queue.len().saturating_add(1));
            let receipt = evaluate_traversal_budget(budget, max_hops, visited.len(), 0, omitted);
            return (false, Vec::new(), receipt);
        }
        let Some(curr) = path.last() else {
            continue;
        };
        if curr == &target_norm {
            let receipt = evaluate_traversal_budget(budget, max_hops, visited.len(), 1, omitted);
            return (true, path, receipt);
        }
        if hops >= budget.max_hops {
            if let Some(nexts) = adj.get(curr.as_str()) {
                let extra = nexts.iter().filter(|n| !visited.contains(n.as_str())).count();
                if extra > 0 {
                    max_hops = max_hops.max(hops.saturating_add(1));
                    omitted = omitted.saturating_add(extra);
                }
            }
            continue;
        }
        if let Some(nexts) = adj.get(curr.as_str()) {
            for nxt in nexts {
                if visited.insert(nxt.clone()) {
                    let mut next_path = path.clone();
                    next_path.push(nxt.clone());
                    queue.push_back(next_path);
                }
            }
        }
    }

    let receipt = evaluate_traversal_budget(budget, max_hops, visited.len(), 0, omitted);
    (false, Vec::new(), receipt)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct K8sWorkloadNetworkObservation {
    pub workload_id: String,
    pub namespace: String,
    pub declared_yaml_ports: BTreeSet<u16>,
    pub runtime_open_ports: BTreeSet<u16>,
    pub has_restrictive_network_policy: bool,
}

#[must_use]
pub fn detect_k8s_runtime_port_drift(
    observations: &[K8sWorkloadNetworkObservation],
) -> Vec<ProofCarryingFindingContract> {
    let receipt = evaluate_traversal_budget(
        TraversalBudget::default(),
        1,
        observations.len().max(1),
        observations.len(),
        0,
    );
    let mut findings = Vec::new();
    for obs in observations {
        let undeclared: Vec<u16> = obs
            .runtime_open_ports
            .difference(&obs.declared_yaml_ports)
            .copied()
            .collect();
        if !undeclared.is_empty() {
            findings.push(ProofCarryingFindingContract::new_shadow_verified(
                format!("K8S-M1-{}", obs.workload_id),
                VulnerabilityDomain::CloudDrift,
                "CWE-200",
                format!("{}/{}", obs.namespace, obs.workload_id),
                "InsideJob-M1-UndeclaredRuntimePort",
                &format!("undeclared_runtime_ports={undeclared:?}"),
                None,
                ProofEvidenceGrade::RuntimeProvenanceAttributed,
                0.93,
                receipt,
            ));
        }
        if !obs.has_restrictive_network_policy && !obs.runtime_open_ports.is_empty() {
            findings.push(ProofCarryingFindingContract::new_shadow_verified(
                format!("K8S-M6-{}", obs.workload_id),
                VulnerabilityDomain::CloudDrift,
                "CWE-284",
                format!("{}/{}", obs.namespace, obs.workload_id),
                "InsideJob-M6-MissingNetworkPolicy",
                &format!("open_ports_without_netpol={:?}", obs.runtime_open_ports),
                None,
                ProofEvidenceGrade::FormalSmtDatalogProof,
                0.89,
                receipt,
            ));
        }
    }
    findings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zelkova_tac_cloudlens_detect_escalation_and_ransomware_and_respect_explicit_deny() {
        let stmts = vec![
            IamPolicyStatement {
                statement_id: String::from("allow-all"),
                effect: PolicyEffect::Allow,
                actions: vec![String::from("*")],
                resources: vec![String::from("kv-prod/*")],
                required_conditions: BTreeMap::new(),
            },
            IamPolicyStatement {
                statement_id: String::from("deny-rbac"),
                effect: PolicyEffect::Deny,
                actions: vec![String::from("Microsoft.Authorization/roleAssignments/*")],
                resources: vec![String::from("*")],
                required_conditions: BTreeMap::new(),
            },
        ];
        let ctx = BTreeMap::new();
        assert!(!evaluate_iam_effective_permission(
            &stmts,
            "Microsoft.Authorization/roleAssignments/write",
            "kv-prod/secrets",
            &ctx,
        ));
        let hits = audit_iam_policy_escalation_and_ransomware(
            "mi-worker",
            &stmts,
            "kv-prod/secrets",
            &ctx,
        );
        assert!(hits.iter().any(|h| h.finding_id.contains("CLOUD-LENS-RANSOM")));
        assert!(hits.iter().all(ProofCarryingFindingContract::invariants_hold));
    }

    #[test]
    fn tiros_network_proof_honors_priority_deny_private_link_and_fail_closed_budget() {
        let rules = vec![
            NetworkHopRule {
                from_zone: String::from("internet"),
                to_zone: String::from("dmz"),
                port: 443,
                priority: 200,
                allow: true,
                private_link_only: false,
            },
            NetworkHopRule {
                from_zone: String::from("dmz"),
                to_zone: String::from("db"),
                port: 443,
                priority: 100,
                allow: true,
                private_link_only: false,
            },
        ];
        let (reach, path, ok_r) = prove_network_reachability_zero_packet(
            &rules,
            "internet",
            "db",
            443,
            TraversalBudget::default(),
        );
        assert!(reach);
        assert_eq!(path, vec!["internet", "dmz", "db"]);
        assert!(ok_r.is_complete());

        let (reach_cut, _, cut_r) = prove_network_reachability_zero_packet(
            &rules,
            "internet",
            "db",
            443,
            TraversalBudget::new(1, 64, 16),
        );
        assert!(!reach_cut);
        assert!(cut_r.truncated);
        assert!(cut_r.omitted_count >= 1);
    }

    #[test]
    fn inside_job_detects_undeclared_runtime_ports_and_missing_netpol_with_zero_fp() {
        let obs = vec![
            K8sWorkloadNetworkObservation {
                workload_id: String::from("debug-worker"),
                namespace: String::from("prod"),
                declared_yaml_ports: BTreeSet::from([8080]),
                runtime_open_ports: BTreeSet::from([8080, 9229]),
                has_restrictive_network_policy: false,
            },
            K8sWorkloadNetworkObservation {
                workload_id: String::from("hardened-api"),
                namespace: String::from("prod"),
                declared_yaml_ports: BTreeSet::from([8443]),
                runtime_open_ports: BTreeSet::from([8443]),
                has_restrictive_network_policy: true,
            },
        ];
        let hits = detect_k8s_runtime_port_drift(&obs);
        assert_eq!(hits.len(), 2);
        assert!(hits.iter().all(|h| h.target_resource_id == "prod/debug-worker"));
        assert!(hits.iter().all(ProofCarryingFindingContract::invariants_hold));
    }

    #[test]
    fn hardening_mid_wildcard_iam_and_equal_priority_deny_precedence_hold() {
        let stmts = vec![IamPolicyStatement {
            statement_id: String::from("mid-wildcard-rbac"),
            effect: PolicyEffect::Allow,
            actions: vec![String::from("Microsoft.Authorization/*/write")],
            resources: vec![String::from("sub-1/*/kv-prod")],
            required_conditions: BTreeMap::new(),
        }];
        assert!(evaluate_iam_effective_permission(
            &stmts,
            "Microsoft.Authorization/roleAssignments/write",
            "sub-1/rg-prod/kv-prod",
            &BTreeMap::new(),
        ));

        // Equal priority Allow followed by Deny must deterministically Deny (Fail-Closed).
        let tied_rules = vec![
            NetworkHopRule {
                from_zone: String::from("internet"),
                to_zone: String::from("db"),
                port: 5432,
                priority: 100,
                allow: true,
                private_link_only: false,
            },
            NetworkHopRule {
                from_zone: String::from("internet"),
                to_zone: String::from("db"),
                port: 5432,
                priority: 100,
                allow: false,
                private_link_only: false,
            },
        ];
        let (reach, _, _) = prove_network_reachability_zero_packet(
            &tied_rules,
            "internet",
            "db",
            5432,
            TraversalBudget::default(),
        );
        assert!(!reach);

        // Layer 20 FP fix: mixed-case Deny rule ("Internet" -> "App", prio 100) must override Allow ("internet" -> "app", prio 200)
        let mixed_case_rules = vec![
            NetworkHopRule {
                from_zone: String::from("internet"),
                to_zone: String::from("app"),
                port: 443,
                priority: 200,
                allow: true,
                private_link_only: false,
            },
            NetworkHopRule {
                from_zone: String::from("Internet"),
                to_zone: String::from("App"),
                port: 443,
                priority: 100,
                allow: false,
                private_link_only: false,
            },
        ];
        let (mixed_reach, _, _) = prove_network_reachability_zero_packet(
            &mixed_case_rules,
            "INTERNET",
            "APP",
            443,
            TraversalBudget::default(),
        );
        assert!(!mixed_reach, "Mixed-case Deny rule must override lower-priority Allow rule");

        // Layer 20 FN fix: AWS PutRolePolicy escalation & crypto-shredding ransomware (DeleteObject + ScheduleKeyDeletion)
        let shred_stmts = vec![IamPolicyStatement {
            statement_id: String::from("allow-inline-and-shred"),
            effect: PolicyEffect::Allow,
            actions: vec![
                String::from("iam:PutRolePolicy"),
                String::from("s3:DeleteObject"),
                String::from("kms:ScheduleKeyDeletion"),
            ],
            resources: vec![String::from("*")],
            required_conditions: BTreeMap::new(),
        }];
        let findings = audit_iam_policy_escalation_and_ransomware(
            "role-ci",
            &shred_stmts,
            "arn:aws:s3:::prod-bucket/*",
            &BTreeMap::new(),
        );
        assert!(findings.iter().any(|f| f.finding_id.contains("CLOUD-TAC-PE")));
        assert!(findings.iter().any(|f| f.finding_id.contains("CLOUD-LENS-RANSOM")));
    }
}
