//! Generalized Zero-Day Security Invariants (`INV-07..INV-11`) covering:
//! - `INV-07`: Resource Provisioning x Financial Burn-Rate Velocity Bound
//! - `INV-08`: Control-Plane x Data-Plane Closed-Loop Consumption Causality
//! - `INV-09`: Spatial (Rare Region), Temporal & Identity Baseline Sovereignty
//! - `INV-10`: Governance, Policy Exemption & Quota Anti-Bypass Integrity
//! - `INV-11`: Autonomous Agent Execution & Recursion Budget Bound
//!
//! Pure Rust, zero I/O, zero `unsafe`, zero panics, deterministic evaluation.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_contracts::subscription_security::{
    ActivitySignalKind, SubscriptionSecuritySnapshot, DEFAULT_HOURLY_COST_VELOCITY_LIMIT_CENTS,
};

use super::{InvariantViolationRecord, SecurityInvariantDsl};

const HIGH_COST_BURST_WINDOW_MS: i64 = 600_000;
const HIGH_COST_BURST_THRESHOLD: usize = 3;
const AGENT_FANOUT_WINDOW_MS: i64 = 60_000;
const AGENT_FANOUT_TARGET_THRESHOLD: usize = 4;

fn is_high_cost_sku_token(sku: &str) -> bool {
    let low = sku.trim().to_ascii_lowercase();
    if low.is_empty() {
        return false;
    }
    low.contains("provisionedmanaged")
        || low.contains("standard_nc")
        || low.contains("standard_nd")
        || low.contains("standard_nv")
        || low.contains("h100")
        || low.contains("a100")
        || low.contains("ultrassd_lrs")
        || low.contains("marketplace_saas")
}

/// Evaluates generalized Zero-Day invariants `INV-07..INV-11` against a subscription snapshot.
#[must_use]
pub fn evaluate_cost_and_stealth_invariants(
    _dsl: &SecurityInvariantDsl,
    snapshot: &SubscriptionSecuritySnapshot,
) -> Vec<InvariantViolationRecord> {
    let mut out = Vec::with_capacity(5);

    // INV-07: Resource Provisioning x Financial Burn-Rate Velocity Bound
    let cost_limit = if snapshot.hourly_cost_velocity_limit_cents == 0 {
        DEFAULT_HOURLY_COST_VELOCITY_LIMIT_CENTS
    } else {
        snapshot.hourly_cost_velocity_limit_cents
    };
    let total_hourly_cost_cents: u64 = snapshot
        .nodes
        .iter()
        .filter(|n| {
            !n.tags
                .get("cost_budget_approved")
                .is_some_and(|v| v.eq_ignore_ascii_case("true"))
        })
        .fold(0_u64, |acc, n| {
            acc.saturating_add(n.estimated_hourly_cost_cents)
        });
    let unapproved_high_cost_sku_nodes = snapshot
        .nodes
        .iter()
        .filter(|n| {
            is_high_cost_sku_token(&n.sku_tier)
                && !n
                    .tags
                    .get("cost_budget_approved")
                    .is_some_and(|v| v.eq_ignore_ascii_case("true"))
        })
        .count();
    let cost_signals: Vec<_> = snapshot
        .activity_signals
        .iter()
        .filter(|s| s.kind == ActivitySignalKind::HighCostResourceProvisioned)
        .collect();
    let cost_burst = cost_signals.iter().any(|sig| {
        let count = cost_signals
            .iter()
            .filter(|o| {
                o.actor_id.eq_ignore_ascii_case(&sig.actor_id)
                    && (o.event_time_ms - sig.event_time_ms).abs() <= HIGH_COST_BURST_WINDOW_MS
            })
            .count();
        count >= HIGH_COST_BURST_THRESHOLD
    });
    let severe_cost_signal = cost_signals.iter().any(|s| s.anomaly_score_x100 >= 350);
    let inv07_violated = total_hourly_cost_cents > cost_limit
        || unapproved_high_cost_sku_nodes > 0
        || cost_burst
        || severe_cost_signal;
    out.push(InvariantViolationRecord {
        invariant_id: String::from("INV-07"),
        violated: inv07_violated,
        severity_score: if inv07_violated {
            if total_hourly_cost_cents > cost_limit.saturating_mul(2) || cost_burst {
                97
            } else {
                92
            }
        } else {
            0
        },
        evidence_summary: format!(
            "unapproved_hourly_cost_cents={total_hourly_cost_cents}, limit_cents={cost_limit}, high_cost_sku_nodes={unapproved_high_cost_sku_nodes}, cost_signals={}, burst={cost_burst}",
            cost_signals.len()
        ),
    });

    // INV-08: Control-Plane x Data-Plane Closed-Loop Consumption Causality
    let cp_signals: Vec<_> = snapshot
        .activity_signals
        .iter()
        .filter(|s| {
            matches!(
                s.kind,
                ActivitySignalKind::UnapprovedAiResourceCreated
                    | ActivitySignalKind::UnauthorizedModelDeploymentBurst
                    | ActivitySignalKind::HighCostResourceProvisioned
                    | ActivitySignalKind::PublicAccessEnabled
            )
        })
        .collect();
    let dp_signals: Vec<_> = snapshot
        .activity_signals
        .iter()
        .filter(|s| {
            matches!(
                s.kind,
                ActivitySignalKind::AiEndpointUsageSpike
                    | ActivitySignalKind::DataPlaneConsumptionSurge
                    | ActivitySignalKind::AnomalousOutboundExfiltration
            )
        })
        .collect();
    let mut closed_loop_pairs = 0_usize;
    for cp in &cp_signals {
        let matched = dp_signals.iter().any(|dp| {
            let delta = (dp.event_time_ms - cp.event_time_ms).abs();
            delta <= snapshot.correlation_window_ms
                && (dp.actor_id.eq_ignore_ascii_case(&cp.actor_id)
                    || dp.target_node_id.eq_ignore_ascii_case(&cp.target_node_id))
        });
        if matched {
            closed_loop_pairs += 1;
        }
    }
    let extreme_dp_surge = dp_signals
        .iter()
        .any(|s| s.kind == ActivitySignalKind::DataPlaneConsumptionSurge && s.anomaly_score_x100 >= 400);
    let inv08_violated = closed_loop_pairs > 0 || extreme_dp_surge;
    out.push(InvariantViolationRecord {
        invariant_id: String::from("INV-08"),
        violated: inv08_violated,
        severity_score: if closed_loop_pairs > 0 {
            96
        } else if extreme_dp_surge {
            90
        } else {
            0
        },
        evidence_summary: format!(
            "closed_loop_cp_dp_pairs={closed_loop_pairs}, extreme_dp_surge={extreme_dp_surge}, cp_signals={}, dp_signals={}",
            cp_signals.len(),
            dp_signals.len()
        ),
    });

    // INV-09: Spatial (Rare Region), Temporal & Identity Baseline Sovereignty
    let allowed_lower: BTreeSet<String> = snapshot
        .allowed_regions
        .iter()
        .map(|r| r.trim().to_ascii_lowercase())
        .filter(|r| !r.is_empty())
        .collect();
    let rare_region_nodes = if allowed_lower.is_empty() {
        0
    } else {
        snapshot
            .nodes
            .iter()
            .filter(|n| {
                let loc = n.location.trim().to_ascii_lowercase();
                !loc.is_empty() && !allowed_lower.contains(&loc)
            })
            .count()
    };
    let rare_region_signals = snapshot
        .activity_signals
        .iter()
        .filter(|s| s.kind == ActivitySignalKind::RareRegionDeployment)
        .count();
    let stealth_persistence_signals = snapshot
        .activity_signals
        .iter()
        .filter(|s| s.kind == ActivitySignalKind::StealthPersistenceMutated)
        .count();
    let primary_tenant = snapshot
        .nodes
        .iter()
        .find(|n| {
            !n.tenant_id.trim().is_empty()
                && n.tags.get("primary_tenant").is_some_and(|v| v == "true")
        })
        .map(|n| n.tenant_id.trim().to_ascii_lowercase());
    let cross_tenant_nodes = primary_tenant.as_ref().map_or(0, |pt| {
        snapshot
            .nodes
            .iter()
            .filter(|n| {
                let tid = n.tenant_id.trim().to_ascii_lowercase();
                !tid.is_empty() && tid != *pt
            })
            .count()
    });
    let inv09_violated = rare_region_nodes > 0
        || rare_region_signals > 0
        || stealth_persistence_signals > 0
        || cross_tenant_nodes > 0;
    out.push(InvariantViolationRecord {
        invariant_id: String::from("INV-09"),
        violated: inv09_violated,
        severity_score: if stealth_persistence_signals > 0 || cross_tenant_nodes > 0 {
            95
        } else if inv09_violated {
            91
        } else {
            0
        },
        evidence_summary: format!(
            "rare_region_nodes={rare_region_nodes}, rare_region_signals={rare_region_signals}, stealth_persistence_signals={stealth_persistence_signals}, cross_tenant_nodes={cross_tenant_nodes}"
        ),
    });

    // INV-10: Governance, Policy Exemption & Quota Anti-Bypass Integrity
    let exemption_signals = snapshot
        .activity_signals
        .iter()
        .filter(|s| s.kind == ActivitySignalKind::PolicyExemptionOrBypassRegistered)
        .count();
    let quota_signals = snapshot
        .activity_signals
        .iter()
        .filter(|s| s.kind == ActivitySignalKind::QuotaIncreaseRequested)
        .count();
    let guardrail_delete_signals = snapshot
        .activity_signals
        .iter()
        .filter(|s| {
            matches!(
                s.kind,
                ActivitySignalKind::GuardrailOrResourceDeleted
                    | ActivitySignalKind::PolicyAssignmentDeleted
                    | ActivitySignalKind::ResourceLockDeleted
            )
        })
        .count();
    let inv10_violated =
        exemption_signals > 0 || quota_signals > 0 || guardrail_delete_signals > 0;
    out.push(InvariantViolationRecord {
        invariant_id: String::from("INV-10"),
        violated: inv10_violated,
        severity_score: if exemption_signals > 0 || guardrail_delete_signals > 0 {
            96
        } else if quota_signals > 0 {
            91
        } else {
            0
        },
        evidence_summary: format!(
            "policy_exemption_signals={exemption_signals}, quota_increase_signals={quota_signals}, guardrail_delete_signals={guardrail_delete_signals}"
        ),
    });

    // INV-11: Autonomous Agent Execution & Recursion Budget Bound
    let recursion_signals = snapshot
        .activity_signals
        .iter()
        .filter(|s| s.kind == ActivitySignalKind::AutonomousAgentRecursionBurst)
        .count();
    let mut by_actor_events: BTreeMap<String, Vec<(i64, &str)>> = BTreeMap::new();
    for s in &snapshot.activity_signals {
        by_actor_events
            .entry(s.actor_id.trim().to_ascii_lowercase())
            .or_default()
            .push((s.event_time_ms, s.target_node_id.as_str()));
    }
    let mut max_fanout_targets = 0_usize;
    for mut evs in by_actor_events.into_values() {
        evs.sort_by_key(|(ts, _)| *ts);
        for left in 0..evs.len() {
            let mut distinct_targets = BTreeSet::new();
            for &(ts, target) in &evs[left..] {
                if ts.saturating_sub(evs[left].0) > AGENT_FANOUT_WINDOW_MS {
                    break;
                }
                distinct_targets.insert(target.to_ascii_lowercase());
            }
            if distinct_targets.len() > max_fanout_targets {
                max_fanout_targets = distinct_targets.len();
            }
        }
    }
    let prompt_injection_with_exec = snapshot
        .activity_signals
        .iter()
        .any(|s| s.kind == ActivitySignalKind::SuspiciousPromptInjectionAttempt)
        && snapshot.activity_signals.iter().any(|s| {
            matches!(
                s.kind,
                ActivitySignalKind::UnapprovedAiResourceCreated
                    | ActivitySignalKind::UnauthorizedModelDeploymentBurst
                    | ActivitySignalKind::HighCostResourceProvisioned
                    | ActivitySignalKind::StealthPersistenceMutated
            )
        });
    let inv11_violated = recursion_signals > 0
        || max_fanout_targets >= AGENT_FANOUT_TARGET_THRESHOLD
        || prompt_injection_with_exec;
    out.push(InvariantViolationRecord {
        invariant_id: String::from("INV-11"),
        violated: inv11_violated,
        severity_score: if prompt_injection_with_exec || recursion_signals > 0 {
            95
        } else if inv11_violated {
            90
        } else {
            0
        },
        evidence_summary: format!(
            "recursion_signals={recursion_signals}, max_60s_distinct_target_fanout={max_fanout_targets}, prompt_injection_with_exec={prompt_injection_with_exec}"
        ),
    });

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_contracts::subscription_security::{
        SecurityActivitySignal, SecurityNode, SecurityNodeKind,
    };

    #[test]
    fn inv07_through_inv11_detect_cost_stealth_bypass_and_agent_recursion_with_zero_fp_on_approved_baseline() {
        let dsl = SecurityInvariantDsl::default();
        let now = 1_750_000_000_000_i64;

        // Negative calibration: approved scheduled GPU deployment in allowed region
        let mut clean = SubscriptionSecuritySnapshot::new("sub-approved", now);
        clean.allowed_regions = vec![String::from("koreacentral"), String::from("eastus")];
        let mut approved_vm = SecurityNode::hardened_default(
            "vm-ml-approved",
            SecurityNodeKind::ComputeWorkload,
            "Microsoft.Compute/virtualMachines",
            "rg-ml",
            "vm-ml-approved",
        );
        approved_vm.location = String::from("koreacentral");
        approved_vm.sku_tier = String::from("Standard_NC24ads_A100_v4");
        approved_vm.estimated_hourly_cost_cents = 120_000;
        approved_vm
            .tags
            .insert(String::from("cost_budget_approved"), String::from("true"));
        clean.nodes.push(approved_vm);
        let clean_res = evaluate_cost_and_stealth_invariants(&dsl, &clean);
        assert_eq!(clean_res.len(), 5);
        assert!(clean_res.iter().all(|r| !r.violated));

        // Positive calibration: unapproved PTU/GPU + consumption surge + rare region + policy exemption + recursion
        let mut dirty = SubscriptionSecuritySnapshot::new("sub-attack", now);
        dirty.allowed_regions = vec![String::from("koreacentral")];
        let mut rogue_node = SecurityNode::hardened_default(
            "vm-h100-rogue",
            SecurityNodeKind::ComputeWorkload,
            "Microsoft.Compute/virtualMachines",
            "rg-shadow",
            "vm-h100-rogue",
        );
        rogue_node.location = String::from("brazilsouth");
        rogue_node.sku_tier = String::from("Standard_ND96isr_H100_v5");
        rogue_node.estimated_hourly_cost_cents = 980_000;
        dirty.nodes.push(rogue_node);
        dirty.activity_signals = vec![
            SecurityActivitySignal {
                signal_id: String::from("s-cost"),
                event_time_ms: now - 15_000,
                actor_id: String::from("spn-rogue-agent"),
                target_node_id: String::from("vm-h100-rogue"),
                kind: ActivitySignalKind::HighCostResourceProvisioned,
                anomaly_score_x100: 470,
                detail: String::from("H100 GPU cluster provisioned"),
            },
            SecurityActivitySignal {
                signal_id: String::from("s-dp"),
                event_time_ms: now - 5_000,
                actor_id: String::from("spn-rogue-agent"),
                target_node_id: String::from("vm-h100-rogue"),
                kind: ActivitySignalKind::DataPlaneConsumptionSurge,
                anomaly_score_x100: 480,
                detail: String::from("GPUUtilization z=4.80"),
            },
            SecurityActivitySignal {
                signal_id: String::from("s-ex"),
                event_time_ms: now - 20_000,
                actor_id: String::from("spn-rogue-agent"),
                target_node_id: String::from("sub-attack"),
                kind: ActivitySignalKind::PolicyExemptionOrBypassRegistered,
                anomaly_score_x100: 490,
                detail: String::from("policyExemptions/write registered"),
            },
            SecurityActivitySignal {
                signal_id: String::from("s-rec"),
                event_time_ms: now - 1_000,
                actor_id: String::from("spn-rogue-agent"),
                target_node_id: String::from("aoai-prod"),
                kind: ActivitySignalKind::AutonomousAgentRecursionBurst,
                anomaly_score_x100: 510,
                detail: String::from("Agent recursion depth=14 exceeded cap=4"),
            },
        ];
        let dirty_res = evaluate_cost_and_stealth_invariants(&dsl, &dirty);
        for id in ["INV-07", "INV-08", "INV-09", "INV-10", "INV-11"] {
            assert!(
                dirty_res.iter().any(|r| r.invariant_id == id && r.violated),
                "expected {id} violated"
            );
        }
    }
}
