// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Wave 5: CI/CD & Developer Endpoint Cloud Containment, On-Prem Edge Federation & Norns/Mimir Living Rules Bridge (T06, T14).

#![forbid(unsafe_code)]

use crate::closed_loop_assurance::{
    evaluate_closed_loop_promotion_gate, ClosedLoopEvaluationInput, ClosedLoopGateDecision,
};
use crate::threat_coverage_control_plane::{
    ActionExecutionPath, AutonomyClass, EpistemicCoverageState,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CicdPipelineAuditInput {
    pub repo_name: String,
    pub workflow_has_write_all: bool,
    pub oidc_trust_unscoped: bool,
    pub suspicious_postinstall_or_hook: bool,
    pub ai_agent_config_modified_unreviewed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CicdAuditVerdict {
    pub blocked: bool,
    pub findings: Vec<&'static str>,
    pub recommended_action: Option<(&'static str, ActionExecutionPath, AutonomyClass)>,
}

/// Audit GitHub/AzDO org pipelines and trap-repository indicators (T06 Layer 2).
#[must_use]
pub fn audit_cicd_pipeline_and_trap_repo(input: &CicdPipelineAuditInput) -> CicdAuditVerdict {
    let mut findings = Vec::new();
    if input.workflow_has_write_all {
        findings.push("workflow_token_write_all");
    }
    if input.oidc_trust_unscoped {
        findings.push("oidc_federated_trust_unscoped");
    }
    if input.suspicious_postinstall_or_hook {
        findings.push("trap_repo_postinstall_or_git_hook");
    }
    if input.ai_agent_config_modified_unreviewed {
        findings.push("unreviewed_ai_coding_agent_config_drift");
    }
    let blocked = !findings.is_empty();
    let recommended_action = if blocked {
        Some((
            "tool.block-cicd-deployment-and-rotate-token",
            ActionExecutionPath::ToolCall,
            AutonomyClass::A3E,
        ))
    } else {
        None
    };
    CicdAuditVerdict {
        blocked,
        findings,
        recommended_action,
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DevEndpointComplianceObservation {
    pub device_id: String,
    pub user_principal_id: String,
    pub intune_mde_feed_connected: bool,
    pub device_compliant: bool,
    pub endpoint_risk_level: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CloudBoundaryContainmentVerdict {
    pub coverage_state: EpistemicCoverageState,
    pub cloud_containment_required: bool,
    pub reason: &'static str,
    pub recommended_actions: Vec<(&'static str, ActionExecutionPath, AutonomyClass)>,
}

/// Enforce cloud-side containment for non-compliant or compromised developer endpoints (T06 Layer 3).
#[must_use]
pub fn evaluate_dev_endpoint_cloud_containment(
    obs: &DevEndpointComplianceObservation,
) -> CloudBoundaryContainmentVerdict {
    if !obs.intune_mde_feed_connected {
        return CloudBoundaryContainmentVerdict {
            coverage_state: EpistemicCoverageState::BlindspotUnknown,
            cloud_containment_required: false,
            reason: "intune_mde_feed_disconnected_unknown_blindspot",
            recommended_actions: Vec::new(),
        };
    }
    let high_risk = matches!(
        obs.endpoint_risk_level.trim().to_ascii_lowercase().as_str(),
        "high" | "critical" | "compromised"
    );
    if !obs.device_compliant || high_risk {
        return CloudBoundaryContainmentVerdict {
            coverage_state: EpistemicCoverageState::VerifiedCovered,
            cloud_containment_required: true,
            reason: "noncompliant_or_high_risk_dev_endpoint_cloud_isolation",
            recommended_actions: vec![
                (
                    "remediate.revoke-entra-sessions",
                    ActionExecutionPath::DirectApi,
                    AutonomyClass::A3E,
                ),
                (
                    "tool.revoke-developer-deploy-token",
                    ActionExecutionPath::ToolCall,
                    AutonomyClass::A3E,
                ),
            ],
        };
    }
    CloudBoundaryContainmentVerdict {
        coverage_state: EpistemicCoverageState::VerifiedCovered,
        cloud_containment_required: false,
        reason: "developer_endpoint_compliant",
        recommended_actions: Vec::new(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EdgeApplianceIntegrityObservation {
    pub appliance_id: String,
    pub syslog_or_arc_connected: bool,
    pub firmware_kev_exposed: bool,
    pub baseline_boot_integrity_sha256: String,
    pub post_reboot_integrity_sha256: String,
    pub anomalous_vpn_auth_spike: bool,
}

/// Evaluate on-prem/edge appliance integrity drift & execute cloud-side ingress containment (T14 Layer 3).
#[must_use]
pub fn evaluate_edge_appliance_integrity_and_containment(
    obs: &EdgeApplianceIntegrityObservation,
) -> CloudBoundaryContainmentVerdict {
    if !obs.syslog_or_arc_connected {
        return CloudBoundaryContainmentVerdict {
            coverage_state: EpistemicCoverageState::BlindspotUnknown,
            cloud_containment_required: false,
            reason: "edge_telemetry_disconnected_unknown_blindspot",
            recommended_actions: Vec::new(),
        };
    }
    let bootkit_drift = !obs.baseline_boot_integrity_sha256.trim().is_empty()
        && !obs
            .baseline_boot_integrity_sha256
            .trim()
            .eq_ignore_ascii_case(obs.post_reboot_integrity_sha256.trim());
    if bootkit_drift || (obs.firmware_kev_exposed && obs.anomalous_vpn_auth_spike) {
        return CloudBoundaryContainmentVerdict {
            coverage_state: EpistemicCoverageState::VerifiedCovered,
            cloud_containment_required: true,
            reason: if bootkit_drift {
                "post_reboot_edge_integrity_drift_cloud_ingress_containment"
            } else {
                "exposed_edge_kev_auth_spike_cloud_ingress_containment"
            },
            recommended_actions: vec![
                (
                    "remediate.block-ca-named-location",
                    ActionExecutionPath::DirectApi,
                    AutonomyClass::A3E,
                ),
                (
                    "remediate.remove-rogue-app-credential",
                    ActionExecutionPath::DirectApi,
                    AutonomyClass::A3E,
                ),
                (
                    "remediate.restrict-network-access",
                    ActionExecutionPath::DirectApi,
                    AutonomyClass::A3H,
                ),
            ],
        };
    }
    CloudBoundaryContainmentVerdict {
        coverage_state: EpistemicCoverageState::VerifiedCovered,
        cloud_containment_required: false,
        reason: "edge_appliance_integrity_verified",
        recommended_actions: Vec::new(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LivingRuleCandidateReview {
    pub candidate_id: String,
    pub provenance_citation: String,
    pub champion_digest: String,
    pub challenger_digest: String,
    pub cohort_size: usize,
    pub regression_anchor_count: usize,
    pub regression_count: usize,
    pub newly_solved_count: usize,
    pub unseen_holdout_regressions: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LivingRulePromotionVerdict {
    pub promoted: bool,
    pub gate_decision: &'static str,
    pub reason: String,
}

/// Norns -> Mimir Living Rules promotion gate bridged directly to `closed_loop_assurance`.
#[must_use]
pub fn evaluate_living_rule_candidate_promotion(
    review: &LivingRuleCandidateReview,
) -> LivingRulePromotionVerdict {
    if review.provenance_citation.trim().is_empty() {
        return LivingRulePromotionVerdict {
            promoted: false,
            gate_decision: "reject_missing_provenance",
            reason: String::from("candidate lacks grounded provenance citation"),
        };
    }
    let receipt = evaluate_closed_loop_promotion_gate(&ClosedLoopEvaluationInput {
        domain: String::from("security_living_rules"),
        champion_digest: review.champion_digest.clone(),
        challenger_digest: review.challenger_digest.clone(),
        cohort_size: review.cohort_size,
        regression_anchor_count: review.regression_anchor_count,
        regression_count: review.regression_count,
        newly_solved_count: review.newly_solved_count,
        consecutive_stagnant_cycles: 0,
        unseen_holdout_regressions: review.unseen_holdout_regressions,
        min_regression_anchors: 5,
    });
    LivingRulePromotionVerdict {
        promoted: receipt.decision == ClosedLoopGateDecision::PromoteFullWave,
        gate_decision: receipt.decision.as_str(),
        reason: receipt.reason,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trap_repo_and_unscoped_oidc_blocked() {
        let v = audit_cicd_pipeline_and_trap_repo(&CicdPipelineAuditInput {
            repo_name: String::from("service-api"),
            workflow_has_write_all: true,
            oidc_trust_unscoped: true,
            suspicious_postinstall_or_hook: true,
            ai_agent_config_modified_unreviewed: false,
        });
        assert!(v.blocked);
        assert_eq!(v.findings.len(), 3);
    }

    #[test]
    fn disconnected_edge_and_dev_pc_emit_blindspot_never_healthy() {
        let dev = evaluate_dev_endpoint_cloud_containment(&DevEndpointComplianceObservation {
            device_id: String::from("dev-laptop-1"),
            user_principal_id: String::from("dev-1"),
            intune_mde_feed_connected: false,
            device_compliant: true,
            endpoint_risk_level: String::from("low"),
        });
        assert_eq!(dev.coverage_state, EpistemicCoverageState::BlindspotUnknown);

        let edge = evaluate_edge_appliance_integrity_and_containment(
            &EdgeApplianceIntegrityObservation {
                appliance_id: String::from("edge-vpn-01"),
                syslog_or_arc_connected: true,
                firmware_kev_exposed: true,
                baseline_boot_integrity_sha256: String::from("1111"),
                post_reboot_integrity_sha256: String::from("9999"),
                anomalous_vpn_auth_spike: true,
            },
        );
        assert!(edge.cloud_containment_required);
        assert_eq!(edge.recommended_actions.len(), 3);
    }

    #[test]
    fn living_rule_candidate_requires_provenance_and_zero_regression() {
        let no_prov = evaluate_living_rule_candidate_promotion(&LivingRuleCandidateReview {
            candidate_id: String::from("cand-1"),
            provenance_citation: String::new(),
            champion_digest: String::from("sha256:a"),
            challenger_digest: String::from("sha256:b"),
            cohort_size: 20,
            regression_anchor_count: 10,
            regression_count: 0,
            newly_solved_count: 4,
            unseen_holdout_regressions: 0,
        });
        assert!(!no_prov.promoted);
        assert_eq!(no_prov.gate_decision, "reject_missing_provenance");

        let promoted = evaluate_living_rule_candidate_promotion(&LivingRuleCandidateReview {
            candidate_id: String::from("cand-2"),
            provenance_citation: String::from("incident:inc-2026-042"),
            champion_digest: String::from("sha256:a"),
            challenger_digest: String::from("sha256:b"),
            cohort_size: 20,
            regression_anchor_count: 10,
            regression_count: 0,
            newly_solved_count: 4,
            unseen_holdout_regressions: 0,
        });
        assert!(promoted.promoted);
        assert_eq!(promoted.gate_decision, "promote_full_wave");
    }
}
