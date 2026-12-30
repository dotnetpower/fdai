// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Section 3 #6 (`fdai.mon.ex-06`): Governed Short-Term High-Cost Containment Runbook & RiskGate Contract.
//!
//! Enforces FDAI Constitution Principle 7 (Safely Autonomous):
//! - Cost data lags hours behind usage, so short-term usage metric alerts + budget alerts feed
//!   this deterministic RiskGate before any Azure Automation Runbook containment executes.
//! - Requires explicit Human approval or valid Standing A3-E authorization (within blast-radius cap).
//! - Enforces distinct approver and executor identities.
//! - Enforces all seven safeguards: stop condition, tested rollback, blast-radius limit,
//!   successful dry-run, logical-target lock, stable idempotency key, and two-phase audit.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use serde::{Deserialize, Serialize};

use super::CostUsageSpikeSample;

pub const MAX_COST_CONTAINMENT_BLAST_RADIUS: u16 = 5;

/// Governed containment actions (design 4.5): AOAI deployment capacity 0, key rotation, public
/// access block, App Service stop, plus non-essential workload disable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CostContainmentActionKind {
    ScaleAoaiDeploymentToZero,
    DisableAoaiPublicAccess,
    StopAppService,
    DisableNonEssentialWorkload,
    /// Rotate (regenerate) AOAI / Cognitive Services account keys to cut off leaked-key abuse.
    RotateKeys,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum CostContainmentAuthorization {
    ShadowProposalOnly,
    HumanApproved {
        approver_id: String,
        approval_ticket_id: String,
    },
    StandingA3E {
        policy_id: String,
        authorized_by: String,
        max_blast_radius: u16,
    },
}

/// All seven mandatory FDAI execution safeguards required prior to governed runbook execution.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CostContainmentSevenSafeguards {
    pub stop_condition: String,
    pub tested_rollback_plan: String,
    pub blast_radius_resources: u16,
    pub dry_run_passed: bool,
    pub logical_target_lock_id: String,
    pub idempotency_key: String,
    pub two_phase_audit_token: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CostContainmentProposal {
    pub proposal_id: String,
    pub trigger: CostUsageSpikeSample,
    pub action: CostContainmentActionKind,
    pub target_resource_ids: Vec<String>,
    #[serde(default)]
    pub deployment_name: Option<String>,
    pub safeguards: CostContainmentSevenSafeguards,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GovernedRunbookDispatchPayload {
    pub proposal_id: String,
    pub action: CostContainmentActionKind,
    pub subscription_id: String,
    pub target_resource_ids: Vec<String>,
    #[serde(default)]
    pub deployment_name: Option<String>,
    pub dry_run: bool,
    pub idempotency_key: String,
    pub logical_target_lock_id: String,
    pub two_phase_audit_token: String,
    pub authorization_ref: String,
    pub executor_identity: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "decision", rename_all = "snake_case")]
pub enum CostContainmentGateDecision {
    ShadowOnly {
        proposal_id: String,
        reason: String,
    },
    Denied {
        proposal_id: String,
        reason_codes: Vec<String>,
    },
    ApprovedForGovernedExecution {
        payload: GovernedRunbookDispatchPayload,
    },
}

/// Evaluates whether a short-term high-cost spike containment proposal satisfies
/// FDAI Constitution Principle 7 and may dispatch to the Azure Automation Runbook.
#[must_use]
pub fn evaluate_cost_containment_gate(
    proposal: &CostContainmentProposal,
    authorization: &CostContainmentAuthorization,
    executor_identity: &str,
) -> CostContainmentGateDecision {
    if matches!(authorization, CostContainmentAuthorization::ShadowProposalOnly) {
        return CostContainmentGateDecision::ShadowOnly {
            proposal_id: proposal.proposal_id.clone(),
            reason: String::from(
                "No active Human approval or Standing A3-E authorization; recorded as shadow proposal only.",
            ),
        };
    }

    let mut reasons = Vec::new();
    let exec = executor_identity.trim();
    if exec.is_empty() {
        reasons.push(String::from("missing_executor_identity"));
    }
    if proposal.target_resource_ids.is_empty() {
        reasons.push(String::from("empty_target_resource_ids"));
    }
    if proposal.action == CostContainmentActionKind::ScaleAoaiDeploymentToZero
        && proposal
            .deployment_name
            .as_deref()
            .map(str::trim)
            .unwrap_or("")
            .is_empty()
    {
        reasons.push(String::from("missing_deployment_name_for_aoai_scale_to_zero"));
    }

    let sg = &proposal.safeguards;
    if sg.stop_condition.trim().is_empty() {
        reasons.push(String::from("missing_stop_condition"));
    }
    if sg.tested_rollback_plan.trim().is_empty() {
        reasons.push(String::from("missing_tested_rollback_plan"));
    }
    let target_count = proposal.target_resource_ids.len() as u16;
    if sg.blast_radius_resources == 0
        || sg.blast_radius_resources > MAX_COST_CONTAINMENT_BLAST_RADIUS
        || target_count > sg.blast_radius_resources
    {
        reasons.push(String::from("blast_radius_limit_exceeded"));
    }
    if !sg.dry_run_passed {
        reasons.push(String::from("dry_run_not_verified"));
    }
    if sg.logical_target_lock_id.trim().is_empty() {
        reasons.push(String::from("missing_logical_target_lock"));
    }
    if sg.idempotency_key.trim().is_empty() {
        reasons.push(String::from("missing_idempotency_key"));
    }
    if sg.two_phase_audit_token.trim().is_empty() {
        reasons.push(String::from("missing_two_phase_audit_token"));
    }

    let auth_ref = match authorization {
        CostContainmentAuthorization::ShadowProposalOnly => String::new(),
        CostContainmentAuthorization::HumanApproved {
            approver_id,
            approval_ticket_id,
        } => {
            if approver_id.trim().is_empty() || approval_ticket_id.trim().is_empty() {
                reasons.push(String::from("incomplete_human_approval"));
            }
            if !exec.is_empty() && approver_id.trim().eq_ignore_ascii_case(exec) {
                reasons.push(String::from("approver_and_executor_identity_must_be_distinct"));
            }
            format!("human:{approval_ticket_id}")
        }
        CostContainmentAuthorization::StandingA3E {
            policy_id,
            authorized_by,
            max_blast_radius,
        } => {
            if policy_id.trim().is_empty() || authorized_by.trim().is_empty() {
                reasons.push(String::from("incomplete_standing_a3e_policy"));
            }
            if !exec.is_empty() && authorized_by.trim().eq_ignore_ascii_case(exec) {
                reasons.push(String::from("approver_and_executor_identity_must_be_distinct"));
            }
            if *max_blast_radius == 0 || target_count > *max_blast_radius {
                reasons.push(String::from("standing_a3e_blast_radius_exceeded"));
            }
            format!("a3e:{policy_id}")
        }
    };

    if !reasons.is_empty() {
        return CostContainmentGateDecision::Denied {
            proposal_id: proposal.proposal_id.clone(),
            reason_codes: reasons,
        };
    }

    CostContainmentGateDecision::ApprovedForGovernedExecution {
        payload: GovernedRunbookDispatchPayload {
            proposal_id: proposal.proposal_id.clone(),
            action: proposal.action,
            subscription_id: proposal.trigger.subscription_id.clone(),
            target_resource_ids: proposal.target_resource_ids.clone(),
            deployment_name: proposal.deployment_name.clone(),
            dry_run: false,
            idempotency_key: sg.idempotency_key.clone(),
            logical_target_lock_id: sg.logical_target_lock_id.clone(),
            two_phase_audit_token: sg.two_phase_audit_token.clone(),
            authorization_ref: auth_ref,
            executor_identity: exec.to_string(),
        },
    }
}
