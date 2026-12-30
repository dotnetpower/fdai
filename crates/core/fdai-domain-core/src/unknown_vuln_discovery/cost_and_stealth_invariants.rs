// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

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
    ActivitySignalKind, OffHoursWindowPolicy, SubscriptionSecuritySnapshot,
    DEFAULT_HOURLY_COST_VELOCITY_LIMIT_CENTS,
};

use super::{InvariantViolationRecord, SecurityInvariantDsl};

const HIGH_COST_BURST_WINDOW_MS: i64 = 600_000;
const HIGH_COST_BURST_THRESHOLD: usize = 3;
const AGENT_FANOUT_WINDOW_MS: i64 = 60_000;
const AGENT_FANOUT_TARGET_THRESHOLD: usize = 4;

/// Deterministically checks whether `timestamp_ms` falls within the configured local off-hours
/// window (e.g. `00:00..06:00` or overnight `22:00..06:00`), using overflow-safe integer math.
#[must_use]
pub fn is_off_hours_local(timestamp_ms: i64, policy: &OffHoursWindowPolicy) -> bool {
    if !policy.enabled {
        return false;
    }
    let start = policy.start_hour % 24;
    let end = policy.end_hour % 24;
    if start == end {
        return false;
    }
    let offset_secs = i64::from(policy.utc_offset_minutes.clamp(-720, 840)).saturating_mul(60);
    let local_secs = timestamp_ms.div_euclid(1_000).saturating_add(offset_secs);
    let secs_in_day = local_secs.rem_euclid(86_400);
    let local_hour = u8::try_from(secs_in_day / 3_600).unwrap_or(0);
    if start < end {
        local_hour >= start && local_hour < end
    } else {
        local_hour >= start || local_hour < end
    }
}

fn has_sku_token_segment(low: &str, token: &str) -> bool {
    low.split(|c: char| !c.is_ascii_alphanumeric())
        .any(|seg| seg == token)
}

fn is_high_cost_sku_token(sku: &str) -> bool {
    let low = sku.trim().to_ascii_lowercase();
    if low.is_empty() {
        return false;
    }
    low.contains("provisionedmanaged")
        || low.contains("standard_nc")
        || low.contains("standard_nd")
        || low.contains("standard_nv")
        || low.contains("consumption-gpu")
        || low.contains("dedicated-gpu")
        || low.contains("ultrassd_lrs")
        || low.contains("marketplace_saas")
        || ["gb200", "b200", "h200", "h100", "a100", "mi300", "mi300x"]
            .iter()
            .any(|tok| has_sku_token_segment(&low, tok))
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
                    && o.event_time_ms >= sig.event_time_ms
                    && (o.event_time_ms - sig.event_time_ms) <= HIGH_COST_BURST_WINDOW_MS
            })
            .count();
        count >= HIGH_COST_BURST_THRESHOLD
    });
    let severe_cost_signal = cost_signals.iter().any(|s| s.anomaly_score_x100 >= 350);
    let off_hours_now = is_off_hours_local(snapshot.observed_at_ms, &snapshot.off_hours_policy);
    let vel = &snapshot.rolling_provisioning_velocity;
    let off_hours_burst_signals = snapshot
        .activity_signals
        .iter()
        .filter(|s| s.kind == ActivitySignalKind::OffHoursMassProvisioningBurst)
        .count();
    let ai_account_cap = if off_hours_now { 3 } else { 5 };
    let ai_deploy_cap = if off_hours_now { 3 } else { 6 };
    let quota_split_accounts_cap = if off_hours_now { 2 } else { 3 };
    let quota_split_capacity_cap = if off_hours_now { 5_000 } else { 10_000 };
    let rolling_velocity_sprawl = vel.ai_account_creates_1h >= ai_account_cap
        || vel.ai_deployment_creates_1h >= ai_deploy_cap
        || (vel.distinct_ai_accounts_1h >= quota_split_accounts_cap
            && vel.aggregate_ai_capacity_1h >= quota_split_capacity_cap)
        || vel.aggregate_ai_capacity_1h >= 20_000
        || vel.off_hours_creates_1h >= 3
        || off_hours_burst_signals > 0;
    let inv07_violated = total_hourly_cost_cents > cost_limit
        || unapproved_high_cost_sku_nodes > 0
        || cost_burst
        || severe_cost_signal
        || rolling_velocity_sprawl;
    out.push(InvariantViolationRecord {
        invariant_id: String::from("INV-07"),
        violated: inv07_violated,
        severity_score: if inv07_violated {
            if total_hourly_cost_cents > cost_limit.saturating_mul(2)
                || cost_burst
                || rolling_velocity_sprawl
            {
                97
            } else {
                92
            }
        } else {
            0
        },
        evidence_summary: format!(
            "unapproved_hourly_cost_cents={total_hourly_cost_cents}, limit_cents={cost_limit}, high_cost_sku_nodes={unapproved_high_cost_sku_nodes}, cost_signals={}, burst={cost_burst}, rolling_1h_accts={}, rolling_1h_deps={}, distinct_accts={}, agg_cap={}, off_hours={off_hours_now}",
            cost_signals.len(),
            vel.ai_account_creates_1h,
            vel.ai_deployment_creates_1h,
            vel.distinct_ai_accounts_1h,
            vel.aggregate_ai_capacity_1h,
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
            // Causal direction: data-plane surge follows control-plane provisioning (allowing 60s clock skew).
            let delta = dp.event_time_ms - cp.event_time_ms;
            delta >= -60_000
                && delta <= snapshot.correlation_window_ms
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
    let off_hours_temporal_sprawl = off_hours_burst_signals > 0 || vel.off_hours_creates_1h >= 3;
    let inv09_violated = rare_region_nodes > 0
        || rare_region_signals > 0
        || stealth_persistence_signals > 0
        || cross_tenant_nodes > 0
        || off_hours_temporal_sprawl;
    out.push(InvariantViolationRecord {
        invariant_id: String::from("INV-09"),
        violated: inv09_violated,
        severity_score: if stealth_persistence_signals > 0
            || cross_tenant_nodes > 0
            || off_hours_temporal_sprawl
        {
            95
        } else if inv09_violated {
            91
        } else {
            0
        },
        evidence_summary: format!(
            "rare_region_nodes={rare_region_nodes}, rare_region_signals={rare_region_signals}, stealth_persistence_signals={stealth_persistence_signals}, cross_tenant_nodes={cross_tenant_nodes}, off_hours_sprawl={off_hours_temporal_sprawl}"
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

    #[test]
    fn off_hours_quota_splitting_and_rolling_ai_sprawl_trigger_inv07_and_inv09_while_daytime_single_deploy_passes() {
        let dsl = SecurityInvariantDsl::default();
        // 2026-10-01T16:30:00Z = local 01:30 at UTC+9 (+540m) -> inside 00:00..06:00 off-hours
        let ts_off_hours_ms = 1_790_872_200_000_i64;
        // 2026-10-01T05:30:00Z = local 14:30 at UTC+9 (+540m) -> inside daytime business hours
        let ts_daytime_ms = 1_790_832_600_000_i64;

        let policy = OffHoursWindowPolicy {
            enabled: true,
            utc_offset_minutes: 540,
            start_hour: 0,
            end_hour: 6,
        };
        assert!(is_off_hours_local(ts_off_hours_ms, &policy));
        assert!(!is_off_hours_local(ts_daytime_ms, &policy));

        // Negative calibration: 1 routine daytime deployment -> zero violation
        let mut daytime = SubscriptionSecuritySnapshot::new("sub-synth-day", ts_daytime_ms);
        daytime.off_hours_policy = policy.clone();
        daytime.rolling_provisioning_velocity.ai_deployment_creates_1h = 1;
        daytime.rolling_provisioning_velocity.distinct_ai_accounts_1h = 1;
        daytime.rolling_provisioning_velocity.aggregate_ai_capacity_1h = 1_000;
        let day_res = evaluate_cost_and_stealth_invariants(&dsl, &daytime);
        assert!(day_res.iter().all(|r| !r.violated));

        // Positive calibration: overnight multi-account high-capacity GlobalStandard quota-splitting
        let mut overnight = SubscriptionSecuritySnapshot::new("sub-synth-night", ts_off_hours_ms);
        overnight.off_hours_policy = policy;
        overnight.rolling_provisioning_velocity.ai_account_creates_1h = 4;
        overnight.rolling_provisioning_velocity.ai_deployment_creates_1h = 4;
        overnight.rolling_provisioning_velocity.distinct_ai_accounts_1h = 4;
        overnight.rolling_provisioning_velocity.aggregate_ai_capacity_1h = 40_000;
        overnight.rolling_provisioning_velocity.off_hours_creates_1h = 4;
        let night_res = evaluate_cost_and_stealth_invariants(&dsl, &overnight);
        assert!(night_res.iter().any(|r| r.invariant_id == "INV-07" && r.violated));
        assert!(night_res.iter().any(|r| r.invariant_id == "INV-09" && r.violated));
    }

    #[test]
    fn inv07_detects_next_gen_gpu_skus_and_serverless_gpu_pools_while_honoring_budget_approval() {
        let dsl = SecurityInvariantDsl::default();
        let now = 1_750_000_000_000_i64;

        for sku in [
            "Standard_ND96isr_H200_v5",
            "Standard_ND128isr_GB200_v6",
            "Standard_ND96isr_MI300X_v5",
            "Consumption-GPU-NC24-A100",
            "Standard_NV36ads_A10_v5",
        ] {
            let mut snap = SubscriptionSecuritySnapshot::new("sub-gpu-test", now);
            let mut node = SecurityNode::hardened_default(
                "gpu-node-1",
                SecurityNodeKind::ComputeWorkload,
                "Microsoft.Compute/virtualMachines",
                "rg-gpu",
                "gpu-node-1",
            );
            node.sku_tier = String::from(sku);
            snap.nodes.push(node);
            let res = evaluate_cost_and_stealth_invariants(&dsl, &snap);
            assert!(
                res.iter().any(|r| r.invariant_id == "INV-07" && r.violated),
                "expected INV-07 violated for unapproved GPU sku `{sku}`"
            );

            snap.nodes[0]
                .tags
                .insert(String::from("cost_budget_approved"), String::from("true"));
            let approved_res = evaluate_cost_and_stealth_invariants(&dsl, &snap);
            assert!(
                approved_res.iter().all(|r| !r.violated),
                "approved GPU sku `{sku}` must not false-positive"
            );
        }

        // Round 4: Non-GPU SKU containing `a1000`/`h1000` substring must NOT FP on INV-07,
        // and data-plane surge 30m BEFORE control-plane create must NOT FP on INV-08.
        let mut benign = SubscriptionSecuritySnapshot::new("sub-r4-cost", now);
        let mut node = SecurityNode::hardened_default(
            "vm-cpu-1",
            SecurityNodeKind::ComputeWorkload,
            "Microsoft.Compute/virtualMachines",
            "rg-cpu",
            "vm-cpu-1",
        );
        node.sku_tier = String::from("Standard_D8_A1000_v5");
        benign.nodes.push(node);
        benign.activity_signals.push(SecurityActivitySignal {
            signal_id: String::from("dp-early"),
            event_time_ms: now - 1_800_000,
            actor_id: String::from("ops@contoso.example"),
            target_node_id: String::from("aoai-1"),
            kind: ActivitySignalKind::AiEndpointUsageSpike,
            anomaly_score_x100: 300,
            detail: String::from("earlier batch job"),
        });
        benign.activity_signals.push(SecurityActivitySignal {
            signal_id: String::from("cp-later"),
            event_time_ms: now - 60_000,
            actor_id: String::from("ops@contoso.example"),
            target_node_id: String::from("aoai-1"),
            kind: ActivitySignalKind::UnapprovedAiResourceCreated,
            anomaly_score_x100: 300,
            detail: String::from("new resource created 29m after unrelated spike"),
        });
        let res = evaluate_cost_and_stealth_invariants(&dsl, &benign);
        assert!(
            res.iter().any(|r| r.invariant_id == "INV-07" && !r.violated),
            "non-GPU SKU containing a1000 substring must not FP on INV-07"
        );
        assert!(
            res.iter().any(|r| r.invariant_id == "INV-08" && !r.violated),
            "data-plane spike occurring 29m BEFORE control-plane create must not FP on INV-08"
        );
    }
}
