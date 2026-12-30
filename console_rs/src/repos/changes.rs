// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust Change Management Repository (`console_rs/src/repos/changes.rs`).
//!
//! Bridges `fdai-contracts::change_management`, `fdai-domain-core::change_management`,
//! and `fdai-domain-core::change_verification` with PostgreSQL (`migrations/0003_change_management.sql`).
//! Preserves strict honest `not_measured` semantics whenever PostgreSQL is unconfigured,
//! unreachable, or the change-management tables have not yet been migrated.

use std::collections::BTreeMap;

use fdai_contracts::change_management::{
    ChangeConflictContract, ChangeGateCheckContract, ChangeRequestContract, ChangeWindowContract,
    PostImplementationReviewContract, StandardChangeTemplateContract,
    UnauthorizedChangeFindingContract,
};
use fdai_domain_core::change_management::{
    compute_change_success_score, detect_change_conflicts, evaluate_five_change_gates,
    find_blocking_freeze_windows, ChangeGateEvaluation, ChangeGateInputs,
    ChangeSuccessScoreSnapshot,
};
use fdai_domain_core::change_verification::{
    build_verification_receipt, evaluate_continuous_verification,
    generate_post_implementation_review, ContinuousVerificationSample,
};
use serde_json::{json, Value};

use crate::db::{cell_i64, cell_str, DbHandle};

pub const CHANGE_SCHEMA_VERSION: &str = "v4.changes.1";

#[must_use]
pub fn default_standard_templates() -> Vec<StandardChangeTemplateContract> {
    vec![
        StandardChangeTemplateContract {
            template_id: "std.tls-cert-rotation".to_string(),
            title: "Standard TLS Certificate Rotation".to_string(),
            action_type_id: "ops.rotate-tls-cert".to_string(),
            max_risk_tier: "A2".to_string(),
            promotion_mode: "shadow".to_string(),
            min_success_score_pct: 92,
            max_blast_radius_resources: 5,
            rollback_contract_id: "rb.restore-previous-keyvault-secret-version".to_string(),
            requires_dry_run: true,
        },
        StandardChangeTemplateContract {
            template_id: "std.nonprod-autoscale-tuning".to_string(),
            title: "Non-Production HPA / Autoscale Threshold Adjustment".to_string(),
            action_type_id: "ops.tune-autoscale-bounds".to_string(),
            max_risk_tier: "A1".to_string(),
            promotion_mode: "shadow".to_string(),
            min_success_score_pct: 90,
            max_blast_radius_resources: 3,
            rollback_contract_id: "rb.git-revert-hpa-manifest".to_string(),
            requires_dry_run: true,
        },
        StandardChangeTemplateContract {
            template_id: "std.change-summary-publish".to_string(),
            title: "Publish Audited Change Summary".to_string(),
            action_type_id: "ops.publish-change-summary".to_string(),
            max_risk_tier: "A1".to_string(),
            promotion_mode: "shadow".to_string(),
            min_success_score_pct: 90,
            max_blast_radius_resources: 1,
            rollback_contract_id: "rb.pr-revert".to_string(),
            requires_dry_run: true,
        },
    ]
}

fn not_measured_payload(reason: &str, domain_view: &str) -> Value {
    json!({
        "schema_version": CHANGE_SCHEMA_VERSION,
        "measurement_status": "not_measured",
        "reason": reason,
        "view": domain_view,
        "items": [],
        "summary": null,
    })
}

pub async fn fetch_change_overview(db: &DbHandle) -> Value {
    if !db.is_configured() {
        return not_measured_payload("database_unconfigured", "overview");
    }
    let sql = "SELECT \
        COUNT(*) AS total_requests, \
        COUNT(*) FILTER (WHERE state = 'pending_approval') AS pending_approval, \
        COUNT(*) FILTER (WHERE state = 'rolled_back') AS rolled_back, \
        COUNT(*) FILTER (WHERE change_model = 'emergency') AS emergency_count, \
        (SELECT COALESCE(SUM(c.changes), 0)::bigint FROM ( \
           SELECT COALESCE(properties->>'target_resource_id', '') AS target, COUNT(*) AS changes \
           FROM ontology_resource \
           WHERE object_type = 'Change' AND created_at >= NOW() - INTERVAL '90 days' \
           GROUP BY 1) c \
         WHERE NOT EXISTS ( \
               SELECT 1 FROM change_request cr \
               WHERE cr.state IN ('approved', 'implementing', 'verifying', 'closed') \
                 AND (cr.target_scope = c.target OR c.target LIKE cr.target_scope || '%') \
           )) AS policy_escapes_90d \
        FROM change_request";
    match db.query_readonly(sql).await {
        Ok(res) => {
            let row = res.rows.first().map(Vec::as_slice).unwrap_or(&[]);
            let total = cell_i64(row, 0).unwrap_or(0);
            let pending = cell_i64(row, 1).unwrap_or(0);
            let rolled_back = cell_i64(row, 2).unwrap_or(0);
            let emergency = cell_i64(row, 3).unwrap_or(0);
            let policy_escapes = cell_i64(row, 4).unwrap_or(0).max(0);
            json!({
                "schema_version": CHANGE_SCHEMA_VERSION,
                "measurement_status": "measured",
                "summary": {
                    "total_requests": total,
                    "pending_approval": pending,
                    "rolled_back": rolled_back,
                    "emergency_count": emergency,
                    "policy_escapes_90d": policy_escapes,
                    "standard_templates_catalog_count": default_standard_templates().len(),
                }
            })
        }
        Err(_) => not_measured_payload("change_request_table_unavailable", "overview"),
    }
}

pub async fn fetch_change_requests(db: &DbHandle) -> Value {
    if !db.is_configured() {
        return not_measured_payload("database_unconfigured", "requests");
    }
    let sql = "SELECT change_id, change_model, state, risk_tier, promotion_mode, target_scope, \
               summary, requested_by, COALESCE(planned_start_utc::text, '') AS planned_start_utc, \
               COALESCE(planned_end_utc::text, '') AS planned_end_utc, rollback_ref, \
               idempotency_key, evidence_digest, quorum_required, quorum_approved, \
               COALESCE(external_ticket_ref, '') AS external_ticket_ref \
               FROM change_request ORDER BY created_at DESC LIMIT 100";
    match db.query_readonly(sql).await {
        Ok(res) => {
            let items: Vec<Value> = res
                .rows
                .iter()
                .map(|r| {
                    json!({
                        "change_id": cell_str(r, 0),
                        "change_model": cell_str(r, 1),
                        "state": cell_str(r, 2),
                        "risk_tier": cell_str(r, 3),
                        "promotion_mode": cell_str(r, 4),
                        "target_scope": cell_str(r, 5),
                        "summary": cell_str(r, 6),
                        "requested_by": cell_str(r, 7),
                        "planned_start_utc": cell_str(r, 8),
                        "planned_end_utc": cell_str(r, 9),
                        "rollback_ref": cell_str(r, 10),
                        "idempotency_key": cell_str(r, 11),
                        "evidence_digest": cell_str(r, 12),
                        "quorum_required": cell_i64(r, 13).unwrap_or(1),
                        "quorum_approved": cell_i64(r, 14).unwrap_or(0),
                        "external_ticket_ref": cell_str(r, 15),
                    })
                })
                .collect();
            json!({
                "schema_version": CHANGE_SCHEMA_VERSION,
                "measurement_status": "measured",
                "count": items.len(),
                "items": items,
            })
        }
        Err(_) => not_measured_payload("change_request_table_unavailable", "requests"),
    }
}

pub async fn fetch_change_calendar(db: &DbHandle) -> Value {
    if !db.is_configured() {
        return not_measured_payload("database_unconfigured", "calendar");
    }
    let win_sql = "SELECT window_id, window_kind, title, scope_pattern, \
                   start_utc::text AS start_utc, end_utc::text AS end_utc, timezone, \
                   emergency_override_allowed, active \
                   FROM change_window ORDER BY start_utc ASC LIMIT 100";
    match db.query_readonly(win_sql).await {
        Ok(res) => {
            let mut freeze_count = 0usize;
            let windows: Vec<Value> = res
                .rows
                .iter()
                .map(|r| {
                    let kind = cell_str(r, 1);
                    if matches!(kind.as_str(), "freeze" | "blackout") {
                        freeze_count += 1;
                    }
                    json!({
                        "window_id": cell_str(r, 0),
                        "window_kind": kind,
                        "title": cell_str(r, 2),
                        "scope_pattern": cell_str(r, 3),
                        "start_utc": cell_str(r, 4),
                        "end_utc": cell_str(r, 5),
                        "timezone": cell_str(r, 6),
                        "emergency_override_allowed": cell_str(r, 7) == "t",
                        "active": cell_str(r, 8) == "t",
                    })
                })
                .collect();
            json!({
                "schema_version": CHANGE_SCHEMA_VERSION,
                "measurement_status": "measured",
                "windows": windows,
                "freeze_count": freeze_count,
            })
        }
        Err(_) => not_measured_payload("change_window_table_unavailable", "calendar"),
    }
}

pub async fn fetch_change_policies(db: &DbHandle) -> Value {
    let templates = default_standard_templates();
    let db_status = if db.is_configured() {
        match db
            .query_readonly("SELECT COUNT(*) AS n FROM standard_change_template")
            .await
        {
            Ok(_) => "measured",
            Err(_) => "catalog_defaults_only",
        }
    } else {
        "catalog_defaults_only"
    };
    json!({
        "schema_version": CHANGE_SCHEMA_VERSION,
        "measurement_status": db_status,
        "change_models": ["standard", "normal", "emergency", "unauthorized"],
        "five_gates": [
            "policy_what_if",
            "baseline_drift",
            "ontology_blast_radius",
            "calendar_freeze_conflict",
            "active_incident_hold"
        ],
        "seven_safeguards": [
            "stop_condition",
            "tested_rollback",
            "blast_radius_limit",
            "successful_dry_run",
            "logical_target_lock",
            "stable_idempotency_key",
            "two_phase_audit"
        ],
        "standard_templates": templates,
        "itsm_bridges": ["servicenow", "jira_service_management"],
        "cicd_gates": ["github", "azure_devops", "gitlab"],
    })
}

pub async fn fetch_unauthorized_changes(db: &DbHandle) -> Value {
    if !db.is_configured() {
        return not_measured_payload("database_unconfigured", "unauthorized");
    }
    let sql = "SELECT finding_id, resource_id, actor_principal, source_feed, \
               detected_at_utc::text AS detected_at_utc, COALESCE(matched_change_id, ''), \
               severity, COALESCE(remediation_pr_ref, '') \
               FROM unauthorized_change_finding ORDER BY detected_at_utc DESC LIMIT 100";
    // The list is capped, so the count reads every finding.
    let total = "SELECT count(*) FROM unauthorized_change_finding";
    let (found, total, alerts) = tokio::join!(
        db.query_readonly(sql),
        db.query_readonly(total),
        crate::repos::change_registration::change_alerts(db),
    );
    let total = total.ok().and_then(|res| res.rows.first().and_then(|row| cell_i64(row, 0)));
    match found {
        Ok(res) => {
            let items: Vec<Value> = res
                .rows
                .iter()
                .map(|r| {
                    json!({
                        "finding_id": cell_str(r, 0),
                        "resource_id": cell_str(r, 1),
                        "actor_principal": cell_str(r, 2),
                        "source_feed": cell_str(r, 3),
                        "detected_at_utc": cell_str(r, 4),
                        "matched_change_id": cell_str(r, 5),
                        "severity": cell_str(r, 6),
                        "remediation_pr_ref": cell_str(r, 7),
                    })
                })
                .collect();
            json!({
                "schema_version": CHANGE_SCHEMA_VERSION,
                "measurement_status": "measured",
                "count": total.unwrap_or(items.len() as i64),
                "items": items,
                "alerts": alerts,
            })
        }
        Err(_) => not_measured_payload("unauthorized_change_table_unavailable", "unauthorized"),
    }
}

/// Deterministic in-memory dry-run evaluation used by `/api/v1/changes/evaluate`
/// so operators can simulate 5-gate, freeze, conflict, CV, and PIR outcomes fail-closed.
#[must_use]
pub fn evaluate_change_dry_run(
    req: &ChangeRequestContract,
    inputs: &ChangeGateInputs,
    windows: &[ChangeWindowContract],
    peers: &[ChangeRequestContract],
    dependency_neighbors: &BTreeMap<String, Vec<String>>,
    template: Option<&StandardChangeTemplateContract>,
    score_override: Option<ChangeSuccessScoreSnapshot>,
) -> Value {
    let validation = req.validate();
    let blocking_windows = find_blocking_freeze_windows(req, windows);
    let conflicts: Vec<ChangeConflictContract> =
        detect_change_conflicts(req, peers, dependency_neighbors);

    let mut effective_inputs = inputs.clone();
    if !blocking_windows.is_empty() {
        effective_inputs.in_freeze_window = true;
    }
    if conflicts.iter().any(|c| c.blocking) {
        effective_inputs.has_blocking_conflict = true;
    }

    let score = score_override.unwrap_or_else(|| {
        compute_change_success_score(&req.target_scope, "ops.change", 10, 10, 0, 0)
    });

    let (eval, checks): (ChangeGateEvaluation, Vec<ChangeGateCheckContract>) =
        evaluate_five_change_gates(req, &effective_inputs, template, Some(&score));

    let cv_sample = ContinuousVerificationSample {
        stage_label: "dry-run-preview".to_string(),
        traffic_pct: 25,
        slo_delta_bps: 0,
        max_slo_drop_bps: 20,
        error_rate_delta_bps: 0,
        max_error_spike_bps: 15,
        drift_detected: !effective_inputs.baseline_drift_clear,
        telemetry_fresh: effective_inputs.policy_what_if_fresh,
    };
    let cv_decision = evaluate_continuous_verification(&cv_sample);
    let receipt = build_verification_receipt(
        &format!("VER-PREVIEW-{}", req.change_id),
        &req.change_id,
        &cv_sample,
        &cv_decision,
        "dry-run",
    );
    let pir_preview: PostImplementationReviewContract =
        generate_post_implementation_review(req, std::slice::from_ref(&receipt), "dry-run");

    let unauthorized_preview: Option<UnauthorizedChangeFindingContract> =
        if req.change_model == "unauthorized" {
            Some(UnauthorizedChangeFindingContract {
                finding_id: format!("UNAUTH-{}", req.change_id),
                resource_id: req
                    .affected_resources
                    .first()
                    .cloned()
                    .unwrap_or_else(|| req.target_scope.clone()),
                actor_principal: req.requested_by.clone(),
                source_feed: "manual_evaluation".to_string(),
                detected_at_utc: req.planned_start_utc.clone(),
                matched_change_id: None,
                severity: "high".to_string(),
                remediation_pr_ref: None,
            })
        } else {
            None
        };

    json!({
        "schema_version": CHANGE_SCHEMA_VERSION,
        "measurement_status": "dry_run_evaluated",
        "contract_valid": validation.is_ok(),
        "contract_error": validation.err(),
        "canonical_digest": req.canonical_digest_hex(),
        "evaluation": {
            "admitted": eval.admitted,
            "outcome": eval.outcome,
            "blocking_reasons": eval.blocking_reasons,
            "quorum_required": eval.quorum_required,
            "fail_closed": eval.fail_closed,
        },
        "five_gates": checks,
        "blocking_freeze_windows": blocking_windows,
        "conflicts": conflicts,
        "change_success_score": {
            "service_id": score.service_id,
            "action_type_id": score.action_type_id,
            "score_pct": score.score_pct,
            "policy_escapes_90d": score.policy_escapes_90d,
        },
        "verification_preview": receipt,
        "pir_preview": pir_preview,
        "unauthorized_preview": unauthorized_preview,
    })
}
