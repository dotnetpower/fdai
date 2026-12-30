// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Wave 2: Visibility Sensor Gap, KEV 24h Emergency Patch SLA, 2-Stage Post-Patch Closure & EDR Tamper Engine (T02, T03, T04, T11).

#![forbid(unsafe_code)]

use crate::threat_coverage_control_plane::{
    ActionExecutionPath, AutonomyClass, EpistemicCoverageState,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SensorCoverageReport {
    pub subscription_id: String,
    pub total_compute_assets: usize,
    pub covered_assets: usize,
    pub uncovered_asset_ids: Vec<String>,
    pub standard_assignment_active: bool,
    pub coverage_state: EpistemicCoverageState,
    pub recommended_action: Option<&'static str>,
}

/// Compute VM/Arc/AKS inventory vs MDE/AMA sensor set-difference (T02).
///
/// Missing sensors or disabled `Microsoft.Security/standardAssignments` never report VerifiedCovered.
#[must_use]
pub fn evaluate_sensor_coverage_gap(
    subscription_id: &str,
    inventory_asset_ids: &[String],
    sensor_reporting_asset_ids: &[String],
    standard_assignment_active: bool,
) -> SensorCoverageReport {
    let reporting: BTreeSet<&str> = sensor_reporting_asset_ids
        .iter()
        .map(String::as_str)
        .collect();
    let uncovered: Vec<String> = inventory_asset_ids
        .iter()
        .filter(|id| !reporting.contains(id.as_str()))
        .cloned()
        .collect();
    let covered = inventory_asset_ids.len().saturating_sub(uncovered.len());

    let coverage_state = if inventory_asset_ids.is_empty() || covered == 0 {
        EpistemicCoverageState::BlindspotUnknown
    } else if !uncovered.is_empty() || !standard_assignment_active {
        EpistemicCoverageState::DegradedStale
    } else {
        EpistemicCoverageState::VerifiedCovered
    };

    let recommended_action = if !uncovered.is_empty() || !standard_assignment_active {
        Some("remediate.deploy-security-sensor")
    } else {
        None
    };

    SensorCoverageReport {
        subscription_id: subscription_id.to_string(),
        total_compute_assets: inventory_asset_ids.len(),
        covered_assets: covered,
        uncovered_asset_ids: uncovered,
        standard_assignment_active,
        coverage_state,
        recommended_action,
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KevExposureRecord {
    pub cve_id: String,
    pub is_cisa_kev: bool,
    pub internet_exposed: bool,
    pub production_service: bool,
    pub detected_at_unix_s: u64,
    pub now_unix_s: u64,
    pub patch_applied: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct KevSlaDecision {
    pub sla_window_secs: u64,
    pub remaining_secs: i64,
    pub breached_or_imminent: bool,
    pub recommended_action: Option<&'static str>,
    pub autonomy_class: AutonomyClass,
}

/// Deterministic KEV x exposure x production SLA engine (T03: 24h SLA for exposed prod KEV).
#[must_use]
pub fn evaluate_kev_emergency_patch_sla(rec: &KevExposureRecord) -> KevSlaDecision {
    let sla_window_secs: u64 = if rec.is_cisa_kev && rec.internet_exposed && rec.production_service
    {
        86_400
    } else if rec.is_cisa_kev {
        259_200
    } else {
        604_800
    };
    if rec.patch_applied {
        return KevSlaDecision {
            sla_window_secs,
            remaining_secs: i64::try_from(sla_window_secs).unwrap_or(i64::MAX),
            breached_or_imminent: false,
            recommended_action: None,
            autonomy_class: AutonomyClass::A0,
        };
    }
    let elapsed = rec.now_unix_s.saturating_sub(rec.detected_at_unix_s);
    let remaining_secs =
        i64::try_from(sla_window_secs).unwrap_or(i64::MAX) - i64::try_from(elapsed).unwrap_or(i64::MAX);
    let imminent_threshold_secs: i64 = 14_400;
    let breached_or_imminent = remaining_secs <= imminent_threshold_secs;

    if breached_or_imminent && rec.internet_exposed {
        KevSlaDecision {
            sla_window_secs,
            remaining_secs,
            breached_or_imminent: true,
            recommended_action: Some("remediate.restrict-network-access"),
            autonomy_class: AutonomyClass::A3E,
        }
    } else {
        KevSlaDecision {
            sla_window_secs,
            remaining_secs,
            breached_or_imminent,
            recommended_action: Some("remediate.emergency-patch-workload"),
            autonomy_class: AutonomyClass::A3H,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostPatchEvidence {
    pub patch_applied: bool,
    pub webshell_scan_completed: bool,
    pub webshell_findings: u64,
    pub rogue_account_findings: u64,
    pub credential_rotation_verified: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PostPatchClosureVerdict {
    pub closed: bool,
    pub blocking_reasons: Vec<&'static str>,
    pub required_follow_up_action: Option<&'static str>,
}

/// 2-stage post-patch closure verifier (T04): patch alone never closes a potentially exploited asset.
#[must_use]
pub fn evaluate_post_patch_closure(ev: &PostPatchEvidence) -> PostPatchClosureVerdict {
    let mut reasons = Vec::new();
    if !ev.patch_applied {
        reasons.push("patch_not_applied");
    }
    if !ev.webshell_scan_completed {
        reasons.push("persistence_scan_incomplete");
    }
    if ev.webshell_findings > 0 {
        reasons.push("webshell_persistence_detected");
    }
    if ev.rogue_account_findings > 0 {
        reasons.push("rogue_account_detected");
    }
    if !ev.credential_rotation_verified {
        reasons.push("secret_rotation_unverified");
    }

    let required_follow_up_action = if !ev.credential_rotation_verified {
        Some("remediate.rotate-secret")
    } else if ev.webshell_findings > 0 || ev.rogue_account_findings > 0 {
        Some("remediate.restrict-network-access")
    } else {
        None
    };

    PostPatchClosureVerdict {
        closed: reasons.is_empty(),
        blocking_reasons: reasons,
        required_follow_up_action,
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EdrTamperObservation {
    pub asset_id: String,
    pub tamper_protection_enabled: bool,
    pub asr_rules_enforced: bool,
    pub wdac_enforced: bool,
    pub heartbeat_missing_secs: u64,
    pub vulnerable_driver_loaded: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DualDefenseAction {
    pub action_type: &'static str,
    pub execution_path: ActionExecutionPath,
    pub autonomy_class: AutonomyClass,
    pub rationale: &'static str,
}

/// Evaluate MDE Tamper/ASR/WDAC drift & BYOVD signals (T11) with dual cloud + endpoint defense.
#[must_use]
pub fn evaluate_edr_tamper_and_byovd(obs: &EdrTamperObservation) -> Vec<DualDefenseAction> {
    let mut actions = Vec::new();
    let critical_evasion =
        !obs.tamper_protection_enabled || obs.vulnerable_driver_loaded || obs.heartbeat_missing_secs > 900;
    if critical_evasion {
        actions.push(DualDefenseAction {
            action_type: "remediate.restrict-network-access",
            execution_path: ActionExecutionPath::DirectApi,
            autonomy_class: AutonomyClass::A3E,
            rationale: "cloud_side_preemptive_network_isolation_on_edr_evasion",
        });
        actions.push(DualDefenseAction {
            action_type: "tool.mde-isolate-machine",
            execution_path: ActionExecutionPath::ToolCall,
            autonomy_class: AutonomyClass::A3H,
            rationale: "endpoint_isolation_via_governed_edr_tool_call",
        });
    } else if !obs.asr_rules_enforced || !obs.wdac_enforced {
        actions.push(DualDefenseAction {
            action_type: "remediate.enforce-edr-hardening-policy",
            execution_path: ActionExecutionPath::DirectApi,
            autonomy_class: AutonomyClass::A3H,
            rationale: "restore_asr_wdac_policy_drift",
        });
    }
    actions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sensor_gap_never_reports_verified_when_assets_missing() {
        let inv = vec![String::from("vm-1"), String::from("vm-2")];
        let rep = vec![String::from("vm-1")];
        let report = evaluate_sensor_coverage_gap("sub-1", &inv, &rep, true);
        assert_eq!(report.coverage_state, EpistemicCoverageState::DegradedStale);
        assert_eq!(report.uncovered_asset_ids, vec![String::from("vm-2")]);
        assert_eq!(report.recommended_action, Some("remediate.deploy-security-sensor"));
    }

    #[test]
    fn exposed_prod_kev_near_24h_sla_triggers_a3e_network_block() {
        let decision = evaluate_kev_emergency_patch_sla(&KevExposureRecord {
            cve_id: String::from("CVE-2026-0001"),
            is_cisa_kev: true,
            internet_exposed: true,
            production_service: true,
            detected_at_unix_s: 1_000,
            now_unix_s: 76_000,
            patch_applied: false,
        });
        assert_eq!(decision.sla_window_secs, 86_400);
        assert!(decision.breached_or_imminent);
        assert_eq!(decision.recommended_action, Some("remediate.restrict-network-access"));
        assert_eq!(decision.autonomy_class, AutonomyClass::A3E);
    }

    #[test]
    fn post_patch_requires_persistence_clean_and_secret_rotation() {
        let verdict = evaluate_post_patch_closure(&PostPatchEvidence {
            patch_applied: true,
            webshell_scan_completed: true,
            webshell_findings: 0,
            rogue_account_findings: 0,
            credential_rotation_verified: false,
        });
        assert!(!verdict.closed);
        assert_eq!(verdict.required_follow_up_action, Some("remediate.rotate-secret"));
    }

    #[test]
    fn byovd_triggers_dual_cloud_a3e_and_mde_tool_a3h() {
        let actions = evaluate_edr_tamper_and_byovd(&EdrTamperObservation {
            asset_id: String::from("vm-app-1"),
            tamper_protection_enabled: true,
            asr_rules_enforced: true,
            wdac_enforced: true,
            heartbeat_missing_secs: 30,
            vulnerable_driver_loaded: true,
        });
        assert_eq!(actions.len(), 2);
        assert_eq!(actions[0].autonomy_class, AutonomyClass::A3E);
        assert_eq!(actions[1].execution_path, ActionExecutionPath::ToolCall);
        assert_eq!(actions[1].autonomy_class, AutonomyClass::A3H);
    }
}
