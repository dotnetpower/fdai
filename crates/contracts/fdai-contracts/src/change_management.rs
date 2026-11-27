//! Synthesized Pure-Rust Module (`change_management`).
//! Layer: L6/L7 | Domain: autonomous_synth/change_management
//! Goal: FDAI 상용 수준 Change Management의 순수 Serde 데이터 계약 구조체와 검증·다이제스트 헬퍼.
#![deny(clippy::all)]

use serde::{Deserialize, Serialize};

pub const CHANGE_MODELS: [&str; 4] = ["standard", "normal", "emergency", "unauthorized"];

pub const CHANGE_STATES: [&str; 10] = [
    "draft",
    "assessed",
    "scheduled",
    "pending_approval",
    "approved",
    "implementing",
    "verifying",
    "closed",
    "rolled_back",
    "rejected",
];

pub const CHANGE_RISK_TIERS: [&str; 5] = ["A0", "A1", "A2", "A3", "A4"];
pub const CHANGE_WINDOW_KINDS: [&str; 3] = ["maintenance", "freeze", "blackout"];
pub const CHANGE_GATE_NAMES: [&str; 5] = [
    "policy_what_if",
    "baseline_drift",
    "ontology_blast_radius",
    "calendar_freeze_conflict",
    "active_incident_hold",
];

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeRequestContract {
    pub change_id: String,
    pub change_model: String,
    pub state: String,
    pub risk_tier: String,
    pub promotion_mode: String,
    pub target_scope: String,
    pub affected_resources: Vec<String>,
    pub summary: String,
    pub requested_by: String,
    pub planned_start_utc: String,
    pub planned_end_utc: String,
    pub rollback_ref: String,
    pub idempotency_key: String,
    pub evidence_digest: String,
    pub quorum_required: u8,
    pub quorum_approved: u8,
    pub external_ticket_ref: Option<String>,
}

impl ChangeRequestContract {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.change_id.trim().is_empty() {
            return Err("change_id must be non-empty");
        }
        if !CHANGE_MODELS.contains(&self.change_model.as_str()) {
            return Err("invalid change_model");
        }
        if !CHANGE_STATES.contains(&self.state.as_str()) {
            return Err("invalid change state");
        }
        if !CHANGE_RISK_TIERS.contains(&self.risk_tier.as_str()) {
            return Err("invalid risk_tier");
        }
        if !matches!(self.promotion_mode.as_str(), "shadow" | "enforce") {
            return Err("invalid promotion_mode");
        }
        if self.target_scope.trim().is_empty() {
            return Err("target_scope must be non-empty");
        }
        if self.summary.trim().is_empty() {
            return Err("summary must be non-empty");
        }
        if self.requested_by.trim().is_empty() {
            return Err("requested_by must be non-empty");
        }
        if self.rollback_ref.trim().is_empty() {
            return Err("rollback_ref must be non-empty");
        }
        if self.idempotency_key.trim().is_empty() {
            return Err("idempotency_key must be non-empty");
        }
        if !self.planned_start_utc.is_empty()
            && !self.planned_end_utc.is_empty()
            && self.planned_start_utc >= self.planned_end_utc
        {
            return Err("planned_start_utc must precede planned_end_utc");
        }
        if self.risk_tier == "A4" && self.state == "approved" {
            return Err("A4 risk tier cannot be admitted for execution");
        }
        Ok(())
    }

    #[must_use]
    pub fn canonical_digest_hex(&self) -> String {
        let bytes = crate::canonical_kv_jcs_bytes(&[
            ("change_id", self.change_id.trim()),
            ("change_model", self.change_model.trim()),
            ("evidence_digest", self.evidence_digest.trim()),
            ("idempotency_key", self.idempotency_key.trim()),
            ("risk_tier", self.risk_tier.trim()),
            ("rollback_ref", self.rollback_ref.trim()),
            ("target_scope", self.target_scope.trim()),
        ]);
        format!("{:016x}", crate::canonical_digest_fnv1a64(&bytes))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeWindowContract {
    pub window_id: String,
    pub window_kind: String,
    pub title: String,
    pub scope_pattern: String,
    pub start_utc: String,
    pub end_utc: String,
    pub timezone: String,
    pub emergency_override_allowed: bool,
    pub active: bool,
}

impl ChangeWindowContract {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.window_id.trim().is_empty() {
            return Err("window_id must be non-empty");
        }
        if !CHANGE_WINDOW_KINDS.contains(&self.window_kind.as_str()) {
            return Err("invalid window_kind");
        }
        if self.title.trim().is_empty() || self.scope_pattern.trim().is_empty() {
            return Err("title and scope_pattern must be non-empty");
        }
        if self.start_utc.trim().is_empty()
            || self.end_utc.trim().is_empty()
            || self.start_utc >= self.end_utc
        {
            return Err("window start_utc must precede end_utc");
        }
        if self.timezone.trim().is_empty() {
            return Err("timezone must be non-empty");
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeGateCheckContract {
    pub gate_name: String,
    pub status: String,
    pub reason_code: String,
    pub evidence_ref: Option<String>,
    pub observed_at_utc: String,
}

impl ChangeGateCheckContract {
    pub fn validate(&self) -> Result<(), &'static str> {
        if !CHANGE_GATE_NAMES.contains(&self.gate_name.as_str()) {
            return Err("invalid gate_name");
        }
        if !matches!(
            self.status.as_str(),
            "pass" | "hold" | "fail" | "stale" | "not_measured"
        ) {
            return Err("invalid gate status");
        }
        if self.reason_code.trim().is_empty() {
            return Err("reason_code must be non-empty");
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeConflictContract {
    pub conflict_id: String,
    pub primary_change_id: String,
    pub conflicting_change_id: String,
    pub conflict_kind: String,
    pub shared_resources: Vec<String>,
    pub hop_distance: u8,
    pub blocking: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StandardChangeTemplateContract {
    pub template_id: String,
    pub title: String,
    pub action_type_id: String,
    pub max_risk_tier: String,
    pub promotion_mode: String,
    pub min_success_score_pct: u8,
    pub max_blast_radius_resources: u32,
    pub rollback_contract_id: String,
    pub requires_dry_run: bool,
}

impl StandardChangeTemplateContract {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.template_id.trim().is_empty() || self.action_type_id.trim().is_empty() {
            return Err("template_id and action_type_id must be non-empty");
        }
        if !matches!(self.max_risk_tier.as_str(), "A0" | "A1" | "A2") {
            return Err("standard change max_risk_tier must be A0, A1, or A2");
        }
        if !matches!(self.promotion_mode.as_str(), "shadow" | "enforce") {
            return Err("invalid promotion_mode");
        }
        if self.min_success_score_pct > 100 {
            return Err("min_success_score_pct must be between 0 and 100");
        }
        if self.rollback_contract_id.trim().is_empty() {
            return Err("rollback_contract_id must be non-empty");
        }
        Ok(())
    }

    #[must_use]
    pub fn is_auto_approval_eligible(&self, observed_score_pct: u8) -> bool {
        self.validate().is_ok()
            && self.promotion_mode == "enforce"
            && self.requires_dry_run
            && observed_score_pct >= self.min_success_score_pct
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeVerificationReceiptContract {
    pub verification_id: String,
    pub change_id: String,
    pub stage_label: String,
    pub traffic_pct: u8,
    pub slo_delta_bps: i32,
    pub error_rate_delta_bps: i32,
    pub drift_detected: bool,
    pub verdict: String,
    pub rollback_triggered: bool,
    pub verified_at_utc: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostImplementationReviewContract {
    pub pir_id: String,
    pub change_id: String,
    pub outcome: String,
    pub planned_vs_actual_summary: String,
    pub slo_impact_summary: String,
    pub rollback_executed: bool,
    pub evidence_digest: String,
    pub lessons_learned: Vec<String>,
    pub generated_at_utc: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnauthorizedChangeFindingContract {
    pub finding_id: String,
    pub resource_id: String,
    pub actor_principal: String,
    pub source_feed: String,
    pub detected_at_utc: String,
    pub matched_change_id: Option<String>,
    pub severity: String,
    pub remediation_pr_ref: Option<String>,
}

#[inline]
#[must_use]
pub fn compute_change_contract_digest_hex(payload: &str) -> String {
    format!(
        "{:016x}",
        crate::canonical_digest_fnv1a64(payload.trim().as_bytes())
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_change_request_and_rejects_a4_execution() {
        let mut req = ChangeRequestContract {
            change_id: "CHG-2026-0001".to_string(),
            change_model: "normal".to_string(),
            state: "pending_approval".to_string(),
            risk_tier: "A3".to_string(),
            promotion_mode: "shadow".to_string(),
            target_scope: "sub-prod/rg-orders".to_string(),
            affected_resources: vec!["aks-orders-01".to_string()],
            summary: "Scale AKS node pool for peak traffic".to_string(),
            requested_by: "operator@example.com".to_string(),
            planned_start_utc: "2026-11-28T01:00:00Z".to_string(),
            planned_end_utc: "2026-11-28T02:00:00Z".to_string(),
            rollback_ref: "git:revert/pr-421".to_string(),
            idempotency_key: "chg-2026-0001-v1".to_string(),
            evidence_digest: "ev-digest-abc".to_string(),
            quorum_required: 1,
            quorum_approved: 0,
            external_ticket_ref: Some("CHG0042190".to_string()),
        };
        assert_eq!(req.validate(), Ok(()));
        assert_eq!(req.canonical_digest_hex().len(), 16);
        assert_eq!(compute_change_contract_digest_hex("CHG-2026-0001").len(), 16);

        req.risk_tier = "A4".to_string();
        req.state = "approved".to_string();
        assert!(req.validate().is_err());
    }

    #[test]
    fn validates_window_and_standard_template_auto_eligibility() {
        let win = ChangeWindowContract {
            window_id: "WIN-FREEZE-Q4".to_string(),
            window_kind: "freeze".to_string(),
            title: "Peak Commerce Change Freeze".to_string(),
            scope_pattern: "sub-prod/*".to_string(),
            start_utc: "2026-11-27T00:00:00Z".to_string(),
            end_utc: "2026-11-30T23:59:59Z".to_string(),
            timezone: "UTC".to_string(),
            emergency_override_allowed: true,
            active: true,
        };
        assert_eq!(win.validate(), Ok(()));

        let mut tpl = StandardChangeTemplateContract {
            template_id: "STD-TLS-RENEW".to_string(),
            title: "Standard TLS Certificate Rotation".to_string(),
            action_type_id: "ops.rotate-tls-cert".to_string(),
            max_risk_tier: "A2".to_string(),
            promotion_mode: "shadow".to_string(),
            min_success_score_pct: 90,
            max_blast_radius_resources: 5,
            rollback_contract_id: "rb-tls-prev-secret".to_string(),
            requires_dry_run: true,
        };
        assert!(!tpl.is_auto_approval_eligible(96));
        tpl.promotion_mode = "enforce".to_string();
        assert!(tpl.is_auto_approval_eligible(96));
        assert!(!tpl.is_auto_approval_eligible(85));
    }
}
