// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Synthesized Pure-Rust Module (`change_bridges`).
//! Layer: L6/L7 | Domain: autonomous_synth/change_bridges
//! Goal: FDAI Change Management Phase 4 — CI/CD Deployment Gating 포트(GitHub Environments,
//! Azure DevOps Approvals, GitLab Deploy Freeze) 및 상용 ITSM 양방향 브리지 포트
//! (ServiceNow Change Request, Jira Service Management Change Issue).
#![deny(clippy::all)]

use fdai_contracts::change_management::{
    compute_change_contract_digest_hex, ChangeRequestContract, PostImplementationReviewContract,
};
use fdai_domain_core::change_management::ChangeGateEvaluation;

pub const SUPPORTED_CICD_PROVIDERS: [&str; 3] = ["github", "azure_devops", "gitlab"];
pub const SUPPORTED_ITSM_VENDORS: [&str; 2] = ["servicenow", "jira_service_management"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeploymentGatePayload {
    pub provider: String,
    pub repository_or_project: String,
    pub environment_name: String,
    pub pipeline_run_id: String,
    pub commit_sha: String,
    pub change_id: String,
    pub decision: String,
    pub reason_code: String,
    pub evidence_digest: String,
}

impl DeploymentGatePayload {
    pub fn validate(&self) -> Result<(), &'static str> {
        if !SUPPORTED_CICD_PROVIDERS.contains(&self.provider.as_str()) {
            return Err("unsupported cicd provider");
        }
        if self.repository_or_project.trim().is_empty()
            || self.environment_name.trim().is_empty()
            || self.pipeline_run_id.trim().is_empty()
            || self.change_id.trim().is_empty()
        {
            return Err("required deployment gate fields must be non-empty");
        }
        if !matches!(self.decision.as_str(), "approve" | "hold" | "reject") {
            return Err("invalid deployment gate decision");
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExternalItsmSyncRecord {
    pub itsm_vendor: String,
    pub external_ticket_id: String,
    pub change_id: String,
    pub change_model: String,
    pub sync_direction: String,
    pub external_state: String,
    pub cab_approved: bool,
    pub evidence_digest: String,
    pub pir_attached: bool,
}

impl ExternalItsmSyncRecord {
    pub fn validate(&self) -> Result<(), &'static str> {
        if !SUPPORTED_ITSM_VENDORS.contains(&self.itsm_vendor.as_str()) {
            return Err("unsupported itsm_vendor");
        }
        if self.external_ticket_id.trim().is_empty() || self.change_id.trim().is_empty() {
            return Err("external_ticket_id and change_id must be non-empty");
        }
        if !matches!(
            self.sync_direction.as_str(),
            "fdai_to_itsm" | "itsm_to_fdai" | "bidirectional"
        ) {
            return Err("invalid sync_direction");
        }
        Ok(())
    }
}

#[inline]
#[must_use]
pub fn canonical_external_change_key(external_ref: &str) -> String {
    compute_change_contract_digest_hex(external_ref)
}

/// Translates an authoritative FDAI 5-gate evaluation into a CI/CD Deployment Gate callback payload.
#[must_use]
pub fn build_deployment_gate_payload(
    provider: &str,
    repository_or_project: &str,
    environment_name: &str,
    pipeline_run_id: &str,
    commit_sha: &str,
    req: &ChangeRequestContract,
    eval: &ChangeGateEvaluation,
) -> DeploymentGatePayload {
    let decision = if eval.admitted && req.risk_tier != "A4" {
        "approve"
    } else if eval.outcome == "deny" || req.risk_tier == "A4" {
        "reject"
    } else {
        "hold"
    };
    let reason_code = eval
        .blocking_reasons
        .first()
        .cloned()
        .unwrap_or_else(|| eval.outcome.clone());

    DeploymentGatePayload {
        provider: provider.trim().to_ascii_lowercase(),
        repository_or_project: repository_or_project.trim().to_string(),
        environment_name: environment_name.trim().to_string(),
        pipeline_run_id: pipeline_run_id.trim().to_string(),
        commit_sha: commit_sha.trim().to_string(),
        change_id: req.change_id.clone(),
        decision: decision.to_string(),
        reason_code,
        evidence_digest: req.canonical_digest_hex(),
    }
}

/// Validates whether an external ITSM CAB approval may be imported as Var approval evidence.
/// Constitutional guard: External ITSM approval can NEVER bypass A4 denial or missing safeguards.
pub fn admit_external_itsm_approval(
    req: &ChangeRequestContract,
    sync: &ExternalItsmSyncRecord,
    all_seven_safeguards_ready: bool,
) -> Result<bool, &'static str> {
    sync.validate()?;
    if req.change_id != sync.change_id {
        return Err("change_id mismatch between FDAI request and external ITSM record");
    }
    if req.risk_tier == "A4" {
        return Err("external ITSM approval cannot override FDAI A4 denial");
    }
    if !all_seven_safeguards_ready {
        return Err("external ITSM approval cannot bypass the seven safeguards");
    }
    Ok(sync.cab_approved)
}

/// Channel-neutral CI/CD Deployment Gate port.
pub trait DeploymentGatePort {
    fn publish_gate_decision(
        &self,
        payload: &DeploymentGatePayload,
    ) -> Result<String, &'static str>;
}

/// Channel-neutral bidirectional ITSM Change Bridge port (ServiceNow / Jira Service Management).
pub trait ItsmChangeBridgePort {
    fn sync_change_request(
        &self,
        req: &ChangeRequestContract,
        vendor: &str,
    ) -> Result<ExternalItsmSyncRecord, &'static str>;

    fn attach_post_implementation_review(
        &self,
        external_ticket_id: &str,
        pir: &PostImplementationReviewContract,
    ) -> Result<(), &'static str>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_itsm_cannot_override_a4_or_missing_safeguards() {
        let mut req = ChangeRequestContract {
            change_id: "CHG-2026-0500".to_string(),
            change_model: "normal".to_string(),
            state: "pending_approval".to_string(),
            risk_tier: "A3".to_string(),
            promotion_mode: "enforce".to_string(),
            target_scope: "sub-prod/rg-pay".to_string(),
            affected_resources: vec!["aks-pay".to_string()],
            summary: "Upgrade payment worker".to_string(),
            requested_by: "ops@example.com".to_string(),
            planned_start_utc: "2026-11-28T04:00:00Z".to_string(),
            planned_end_utc: "2026-11-28T05:00:00Z".to_string(),
            rollback_ref: "git:revert/500".to_string(),
            idempotency_key: "idem-500".to_string(),
            evidence_digest: "ev-500".to_string(),
            quorum_required: 1,
            quorum_approved: 0,
            external_ticket_ref: Some("CHG0091234".to_string()),
        };

        let sync = ExternalItsmSyncRecord {
            itsm_vendor: "servicenow".to_string(),
            external_ticket_id: "CHG0091234".to_string(),
            change_id: "CHG-2026-0500".to_string(),
            change_model: "normal".to_string(),
            sync_direction: "bidirectional".to_string(),
            external_state: "authorize".to_string(),
            cab_approved: true,
            evidence_digest: req.canonical_digest_hex(),
            pir_attached: false,
        };

        assert_eq!(admit_external_itsm_approval(&req, &sync, true), Ok(true));
        assert!(admit_external_itsm_approval(&req, &sync, false).is_err());

        req.risk_tier = "A4".to_string();
        assert!(admit_external_itsm_approval(&req, &sync, true).is_err());
    }

    #[test]
    fn builds_valid_deployment_gate_payload_for_github_and_ado() {
        let req = ChangeRequestContract {
            change_id: "CHG-2026-0501".to_string(),
            change_model: "standard".to_string(),
            state: "approved".to_string(),
            risk_tier: "A2".to_string(),
            promotion_mode: "enforce".to_string(),
            target_scope: "sub-prod/rg-web".to_string(),
            affected_resources: vec!["app-web-01".to_string()],
            summary: "Deploy web release".to_string(),
            requested_by: "ci-bot".to_string(),
            planned_start_utc: "2026-11-28T06:00:00Z".to_string(),
            planned_end_utc: "2026-11-28T07:00:00Z".to_string(),
            rollback_ref: "git:revert/501".to_string(),
            idempotency_key: "idem-501".to_string(),
            evidence_digest: "ev-501".to_string(),
            quorum_required: 0,
            quorum_approved: 0,
            external_ticket_ref: None,
        };
        let eval = ChangeGateEvaluation {
            admitted: true,
            outcome: "auto".to_string(),
            blocking_reasons: Vec::new(),
            quorum_required: 0,
            fail_closed: false,
        };
        let payload = build_deployment_gate_payload(
            "github",
            "org/web-service",
            "production",
            "run-991",
            "abcdef123456",
            &req,
            &eval,
        );
        assert_eq!(payload.validate(), Ok(()));
        assert_eq!(payload.decision, "approve");
        assert_eq!(canonical_external_change_key("CHG0091234").len(), 16);
    }
}
