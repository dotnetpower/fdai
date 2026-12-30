// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Wave 4: Recovery Admin Separation, Vidar Clean-Room DR Drill Proof & AI ML-BOM / Red-Team Governance (T07, T13).

#![forbid(unsafe_code)]

use crate::threat_coverage_control_plane::{ActionExecutionPath, AutonomyClass};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RecoverySeparationAudit {
    pub overlapping_principals: Vec<String>,
    pub shared_mfa_recovery_path: bool,
    pub backup_vault_immutable_locked: bool,
    pub mua_enabled: bool,
    pub compliant: bool,
    pub recommended_action: Option<&'static str>,
    pub autonomy_class: AutonomyClass,
}

/// Audit separation between backup/recovery vault admins and daily operations admins (T07).
///
/// Enabling irreversible vault immutability lock always requires A3-H approval.
#[must_use]
pub fn audit_recovery_admin_separation(
    backup_admin_principals: &[String],
    daily_ops_admin_principals: &[String],
    shared_mfa_recovery_path: bool,
    backup_vault_immutable_locked: bool,
    mua_enabled: bool,
) -> RecoverySeparationAudit {
    let ops_set: BTreeSet<&str> = daily_ops_admin_principals
        .iter()
        .map(String::as_str)
        .collect();
    let overlapping: Vec<String> = backup_admin_principals
        .iter()
        .filter(|p| ops_set.contains(p.as_str()))
        .cloned()
        .collect();
    let compliant = overlapping.is_empty()
        && !shared_mfa_recovery_path
        && backup_vault_immutable_locked
        && mua_enabled;

    RecoverySeparationAudit {
        overlapping_principals: overlapping,
        shared_mfa_recovery_path,
        backup_vault_immutable_locked,
        mua_enabled,
        compliant,
        recommended_action: if compliant {
            None
        } else {
            Some("remediate.enable-backup-protection")
        },
        autonomy_class: AutonomyClass::A3H,
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CleanRoomDrDrillEvidence {
    pub drill_id: String,
    pub business_service_id: String,
    pub isolated_cleanroom_scope: bool,
    pub measured_rto_secs: u64,
    pub target_rto_secs: u64,
    pub measured_rpo_secs: u64,
    pub target_rpo_secs: u64,
    pub expected_integrity_sha256: String,
    pub restored_integrity_sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CleanRoomDrVerdict {
    pub readiness_verified: bool,
    pub rto_met: bool,
    pub rpo_met: bool,
    pub integrity_matched: bool,
    pub failures: Vec<&'static str>,
}

/// Evaluate a Vidar Clean-Room DR drill against Constitution Article 5 DR outcome proof (T07).
#[must_use]
pub fn evaluate_cleanroom_dr_drill(ev: &CleanRoomDrDrillEvidence) -> CleanRoomDrVerdict {
    let rto_met = ev.measured_rto_secs <= ev.target_rto_secs && ev.target_rto_secs > 0;
    let rpo_met = ev.measured_rpo_secs <= ev.target_rpo_secs && ev.target_rpo_secs > 0;
    let integrity_matched = !ev.expected_integrity_sha256.trim().is_empty()
        && ev
            .expected_integrity_sha256
            .trim()
            .eq_ignore_ascii_case(ev.restored_integrity_sha256.trim());

    let mut failures = Vec::new();
    if !ev.isolated_cleanroom_scope {
        failures.push("drill_not_in_isolated_cleanroom");
    }
    if !rto_met {
        failures.push("measured_rto_exceeded_objective");
    }
    if !rpo_met {
        failures.push("measured_rpo_exceeded_objective");
    }
    if !integrity_matched {
        failures.push("restored_data_integrity_mismatch");
    }

    CleanRoomDrVerdict {
        readiness_verified: failures.is_empty(),
        rto_met,
        rpo_met,
        integrity_matched,
        failures,
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiComponentAsset {
    pub component_id: String,
    pub kind: String,
    pub version: String,
    pub owner_service_id: String,
    pub reviewed_in_ontology: bool,
    pub mcp_tool_allowlisted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CycloneDxMlBomSummary {
    pub bom_format: &'static str,
    pub spec_version: &'static str,
    pub total_components: usize,
    pub unreviewed_components: Vec<String>,
    pub unallowlisted_mcp_tools: Vec<String>,
    pub governance_compliant: bool,
}

/// Project AI models, agents, and MCP tools into a CycloneDX ML-BOM ontology summary (T13).
#[must_use]
pub fn build_ai_mlbom_inventory(assets: &[AiComponentAsset]) -> CycloneDxMlBomSummary {
    let mut unreviewed = Vec::new();
    let mut unallowlisted_mcp = Vec::new();
    for asset in assets {
        if !asset.reviewed_in_ontology {
            unreviewed.push(asset.component_id.clone());
        }
        if asset.kind.eq_ignore_ascii_case("mcp_tool") && !asset.mcp_tool_allowlisted {
            unallowlisted_mcp.push(asset.component_id.clone());
        }
    }
    let compliant = !assets.is_empty() && unreviewed.is_empty() && unallowlisted_mcp.is_empty();
    CycloneDxMlBomSummary {
        bom_format: "CycloneDX",
        spec_version: "1.6-ML-BOM",
        total_components: assets.len(),
        unreviewed_components: unreviewed,
        unallowlisted_mcp_tools: unallowlisted_mcp,
        governance_compliant: compliant,
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomerAiRedTeamInput {
    pub endpoint_id: String,
    pub attack_suites_executed: u32,
    pub prompt_injection_blocked_bps: u32,
    pub mcp_tool_escalation_blocked_bps: u32,
    pub pii_exfil_blocked_bps: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CustomerAiRedTeamGate {
    pub passed: bool,
    pub min_score_bps: u32,
    pub recommended_action: Option<(&'static str, ActionExecutionPath, AutonomyClass)>,
}

/// Evaluate customer AI/MCP endpoint red-team harness gate before Mimir guardrail promotion (T13).
#[must_use]
pub fn evaluate_customer_ai_redteam_gate(input: &CustomerAiRedTeamInput) -> CustomerAiRedTeamGate {
    let min_score = input
        .prompt_injection_blocked_bps
        .min(input.mcp_tool_escalation_blocked_bps)
        .min(input.pii_exfil_blocked_bps);
    let passed = input.attack_suites_executed >= 6 && min_score >= 9_500;
    let recommended_action = if passed {
        None
    } else {
        Some((
            "remediate.enforce-ai-mcp-guardrail",
            ActionExecutionPath::DirectApi,
            AutonomyClass::A3H,
        ))
    };
    CustomerAiRedTeamGate {
        passed,
        min_score_bps: min_score,
        recommended_action,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_admin_overlap_flags_violation_and_requires_a3h() {
        let audit = audit_recovery_admin_separation(
            &[String::from("admin-a"), String::from("backup-only")],
            &[String::from("admin-a"), String::from("ops-b")],
            false,
            false,
            true,
        );
        assert!(!audit.compliant);
        assert_eq!(audit.overlapping_principals, vec![String::from("admin-a")]);
        assert_eq!(audit.autonomy_class, AutonomyClass::A3H);
    }

    #[test]
    fn cleanroom_dr_drill_requires_isolation_rto_rpo_and_integrity() {
        let pass = evaluate_cleanroom_dr_drill(&CleanRoomDrDrillEvidence {
            drill_id: String::from("drill-01"),
            business_service_id: String::from("svc-ledger"),
            isolated_cleanroom_scope: true,
            measured_rto_secs: 600,
            target_rto_secs: 900,
            measured_rpo_secs: 120,
            target_rpo_secs: 300,
            expected_integrity_sha256: String::from("deadbeef"),
            restored_integrity_sha256: String::from("DEADBEEF"),
        });
        assert!(pass.readiness_verified);

        let fail = evaluate_cleanroom_dr_drill(&CleanRoomDrDrillEvidence {
            drill_id: String::from("drill-02"),
            business_service_id: String::from("svc-ledger"),
            isolated_cleanroom_scope: false,
            measured_rto_secs: 1200,
            target_rto_secs: 900,
            measured_rpo_secs: 120,
            target_rpo_secs: 300,
            expected_integrity_sha256: String::from("deadbeef"),
            restored_integrity_sha256: String::from("0000"),
        });
        assert!(!fail.readiness_verified);
        assert_eq!(fail.failures.len(), 3);
    }

    #[test]
    fn mlbom_and_customer_ai_redteam_gate_detect_unallowlisted_mcp() {
        let bom = build_ai_mlbom_inventory(&[AiComponentAsset {
            component_id: String::from("mcp-shell-01"),
            kind: String::from("mcp_tool"),
            version: String::from("1.0.0"),
            owner_service_id: String::from("svc-ops"),
            reviewed_in_ontology: false,
            mcp_tool_allowlisted: false,
        }]);
        assert!(!bom.governance_compliant);
        assert_eq!(bom.unallowlisted_mcp_tools, vec![String::from("mcp-shell-01")]);

        let gate = evaluate_customer_ai_redteam_gate(&CustomerAiRedTeamInput {
            endpoint_id: String::from("aoai-prod-01"),
            attack_suites_executed: 6,
            prompt_injection_blocked_bps: 9_800,
            mcp_tool_escalation_blocked_bps: 8_900,
            pii_exfil_blocked_bps: 9_900,
        });
        assert!(!gate.passed);
        assert!(gate.recommended_action.is_some());
    }
}
