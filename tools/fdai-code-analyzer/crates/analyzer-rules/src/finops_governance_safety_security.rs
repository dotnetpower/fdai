// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! FinOps Cost-Governance & Autonomous 7-Safeguard Verification Module (`finops_governance_safety_security`).
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, NodeKind};

/// A single FinOps Cost-Governance or Autonomous Safety finding emitted by `finops_governance_safety_security`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FinopsSafetyHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub safeguard_pillar: String,
    pub title: String,
    pub severity: String,
}

impl FinopsSafetyHit {
    fn new(
        rule_id: &str,
        cwe_id: &str,
        safeguard_pillar: &str,
        title: &str,
        severity: &str,
    ) -> Self {
        Self {
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            safeguard_pillar: safeguard_pillar.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
        }
    }
}

/// Evaluates an EDB node against 10 FinOps Cost-Governance and Autonomous Safeguard rules.
#[must_use]
pub fn evaluate_finops_safety_node(
    node: &EdbNode,
    _lower: &str,
    compact_low: &str,
) -> Vec<FinopsSafetyHit> {
    let mut hits = Vec::new();
    if !matches!(
        node.kind,
        NodeKind::CallSite
            | NodeKind::AllocSite
            | NodeKind::FieldAccess
            | NodeKind::Var
            | NodeKind::Expr
            | NodeKind::Return
            | NodeKind::IacResource
            | NodeKind::WorkflowStep
    ) {
        return hits;
    }

    // 1. FinOps — Unbounded GPU / Node Autoscale (Denial-of-Wallet, CWE-770)
    if compact_low.contains("gpu_quota_limit=none")
        || compact_low.contains("max_replicas=0")
        || compact_low.contains("max_nodes=9999")
    {
        hits.push(FinopsSafetyHit::new(
            "fdai-ql/finops-unbounded-gpu-autoscale",
            "CWE-770",
            "FinOps-Quota",
            "Cloud/GPU autoscaler omits bounded ceiling (Denial-of-Wallet cost explosion risk)",
            "warning",
        ));
    }

    // 2. FinOps — Missing Hard Spend / Budget Cap (CWE-770)
    if compact_low.contains("budget_cap=none")
        || compact_low.contains("enforce_spend_limit=false")
        || compact_low.contains("allow_unlimited_spend=true")
    {
        hits.push(FinopsSafetyHit::new(
            "fdai-ql/finops-missing-budget-cap",
            "CWE-770",
            "FinOps-Budget",
            "Cloud/LLM metering pipeline disables hard spend budget cap",
            "warning",
        ));
    }

    // 3. FinOps — Public Unthrottled Expensive GPU/LLM Invocation (CWE-400)
    if compact_low.contains("public_gpu_endpoint=true") || compact_low.contains("cost_throttle=false") {
        hits.push(FinopsSafetyHit::new(
            "fdai-ql/finops-unthrottled-cost-amp",
            "CWE-400",
            "FinOps-Throttle",
            "Publicly reachable GPU/AI compute endpoint disables cost throttling",
            "warning",
        ));
    }

    // 4. Safeguard 1 — Dry-Run Gate Bypassed Before State Mutation (CWE-841)
    if compact_low.contains("skip_dry_run=true")
        || compact_low.contains("skip_dry_run:true")
        || compact_low.contains("dry_run_required=false")
    {
        hits.push(FinopsSafetyHit::new(
            "fdai-ql/safety-missing-dry-run-gate",
            "CWE-841",
            "Safeguard-DryRun",
            "Autonomous mutation executor bypasses mandatory dry-run preflight safeguard",
            "error",
        ));
    }

    // 5. Safeguard 2 — Tested Rollback Plan Bypassed (CWE-755)
    if compact_low.contains("skip_rollback_check=true")
        || compact_low.contains("rollback_tested=false")
        || compact_low.contains("rollback_tested:false")
    {
        hits.push(FinopsSafetyHit::new(
            "fdai-ql/safety-missing-rollback-plan",
            "CWE-755",
            "Safeguard-Rollback",
            "State-changing workflow bypasses tested rollback safeguard before execution",
            "error",
        ));
    }

    // 6. Safeguard 3 — Unbounded Blast Radius (CWE-250)
    if compact_low.contains("blast_radius_limit=none")
        || compact_low.contains("max_affected_resources=0")
        || compact_low.contains("blast_radius_limit=0")
    {
        hits.push(FinopsSafetyHit::new(
            "fdai-ql/safety-blast-radius-unbounded",
            "CWE-250",
            "Safeguard-BlastRadius",
            "Autonomous remediation omits explicit blast-radius resource cap",
            "error",
        ));
    }

    // 7. Safeguard 4 — Logical Target Lock Disabled (CWE-362)
    if compact_low.contains("skip_target_lock=true")
        || compact_low.contains("disable_distributed_lock=true")
    {
        hits.push(FinopsSafetyHit::new(
            "fdai-ql/safety-missing-target-lock",
            "CWE-362",
            "Safeguard-TargetLock",
            "Concurrent state-change executor disables logical target lock safeguard",
            "error",
        ));
    }

    // 8. Safeguard 5 — Silence/Timeout Treated as Human Approval (CWE-285)
    if compact_low.contains("approve_on_timeout=true")
        || compact_low.contains("approve_on_timeout:true")
        || compact_low.contains("silence_grants_approval=true")
    {
        hits.push(FinopsSafetyHit::new(
            "fdai-ql/safety-silent-auto-approval",
            "CWE-285",
            "Safeguard-HumanApproval",
            "Approval workflow treats silence/timeout as authorization (silence must never grant authority)",
            "error",
        ));
    }

    // 9. Safeguard 6 — Unverified Effect (Trusting Dispatch/API ACK as Success, CWE-754)
    if compact_low.contains("skip_effect_verification=true")
        || compact_low.contains("trust_dispatch_ack=true")
    {
        hits.push(FinopsSafetyHit::new(
            "fdai-ql/safety-unverified-effect-dispatch",
            "CWE-754",
            "Safeguard-EffectVerify",
            "Executor treats dispatch/broker ACK as operational success without independent observation",
            "error",
        ));
    }

    // 10. Safeguard 7 — Shadow-Mode Gate Bypassed (CWE-285)
    if compact_low.contains("skip_shadow_mode=true")
        || compact_low.contains("bypass_rollout_gate=true")
    {
        hits.push(FinopsSafetyHit::new(
            "fdai-ql/safety-shadow-rollout-bypass",
            "CWE-285",
            "Safeguard-ShadowGate",
            "Autonomous capability bypasses shadow mode and authoritative rollout gate",
            "error",
        ));
    }

    hits
}

/// Returns the 7 Autonomous Safety & FinOps Cost-Governance domains covered by FDAI.
#[must_use]
pub fn finops_safety_coverage() -> &'static [&'static str] {
    &[
        "FINOPS-BUDGET-QUOTA",
        "SAFEGUARD-DRY-RUN",
        "SAFEGUARD-ROLLBACK",
        "SAFEGUARD-BLAST-RADIUS",
        "SAFEGUARD-TARGET-LOCK",
        "SAFEGUARD-EXPLICIT-APPROVAL",
        "SAFEGUARD-EFFECT-VERIFICATION",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{Language, SourceSpan, SymId};

    fn fin_node() -> EdbNode {
        EdbNode {
            id: 1,
            kind: NodeKind::CallSite,
            language: Language::Python,
            name: SymId(0),
            qual_name: SymId(0),
            type_name: SymId(0),
            enclosing_fn: 0,
            span: SourceSpan {
                file_id: SymId(0),
                start_line: 1,
                start_col: 1,
                end_line: 1,
                end_col: 10,
            },
            code_snippet: SymId(0),
            active_guards: Vec::new(),
            sanitizer_domains: Vec::new(),
            field_key: SymId(0),
            is_route_entry: false,
            is_constant_literal: false,
            int_range: None,
            const_str: None,
        }
    }

    #[test]
    fn covers_all_10_finops_and_autonomous_safety_rules_with_zero_fp_safe_twins() {
        assert_eq!(finops_safety_coverage().len(), 7);
        let cases = [
            ("autoscale(gpu_quota_limit=None)", "fdai-ql/finops-unbounded-gpu-autoscale"),
            ("billing(enforce_spend_limit=False)", "fdai-ql/finops-missing-budget-cap"),
            ("serve_llm(cost_throttle=False)", "fdai-ql/finops-unthrottled-cost-amp"),
            ("mutate_cluster(skip_dry_run=True)", "fdai-ql/safety-missing-dry-run-gate"),
            ("deploy(rollback_tested=False)", "fdai-ql/safety-missing-rollback-plan"),
            ("remediate(blast_radius_limit=None)", "fdai-ql/safety-blast-radius-unbounded"),
            ("mutate_target(skip_target_lock=True)", "fdai-ql/safety-missing-target-lock"),
            ("approval_gate(approve_on_timeout=True)", "fdai-ql/safety-silent-auto-approval"),
            ("dispatch_action(skip_effect_verification=True)", "fdai-ql/safety-unverified-effect-dispatch"),
            ("rollout_agent(skip_shadow_mode=True)", "fdai-ql/safety-shadow-rollout-bypass"),
        ];
        for (code, expected) in cases {
            let n = fin_node();
            let low = code.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_finops_safety_node(&n, &low, &compact);
            assert!(
                hits.iter().any(|h| h.rule_id == expected),
                "expected {expected} for: {code}"
            );
        }

        let safe_twins = [
            "billing(enforce_spend_limit=True, budget_cap=500)",
            "mutate_cluster(skip_dry_run=False, rollback_tested=True)",
            "approval_gate(approve_on_timeout=False)",
            "dispatch_action(skip_effect_verification=False)",
        ];
        for safe in safe_twins {
            let n = fin_node();
            let low = safe.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_finops_safety_node(&n, &low, &compact);
            assert!(hits.is_empty(), "Safe-Twin produced FP for `{safe}`: {hits:?}");
        }
    }
}

