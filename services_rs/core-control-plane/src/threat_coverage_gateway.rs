//! Constitutional Threat Coverage Gateway (Waves 0-5 Live Control-Plane Routes).
//!
//! Exposes read-only epistemic coverage matrices and deterministic Wave 0-5 evaluation
//! projections over FDAI's 15 canonical threat trends without granting direct execution authority.

#![forbid(unsafe_code)]

use fdai_domain_core::dr_cleanroom_ai_governance::{
    audit_recovery_admin_separation, build_ai_mlbom_inventory, evaluate_cleanroom_dr_drill,
    evaluate_customer_ai_redteam_gate, AiComponentAsset, CleanRoomDrDrillEvidence,
    CustomerAiRedTeamInput,
};
use fdai_domain_core::edge_devpc_living_rules::{
    audit_cicd_pipeline_and_trap_repo, evaluate_dev_endpoint_cloud_containment,
    evaluate_edge_appliance_integrity_and_containment, evaluate_living_rule_candidate_promotion,
    CicdPipelineAuditInput, DevEndpointComplianceObservation, EdgeApplianceIntegrityObservation,
    LivingRuleCandidateReview,
};
use fdai_domain_core::egress_updater_dlp_engine::{
    analyze_egress_beacon_causality, evaluate_dlp_exfiltration_guard,
    evaluate_updater_supply_chain_drift, DlpExfiltrationObservation, EgressBeaconObservation,
    UpdaterSupplyChainObservation,
};
use fdai_domain_core::identity_containment_engine::{
    evaluate_mfa_ca_posture_drift, evaluate_oauth_permission_grant,
    verify_helpdesk_reset_against_ticket, verify_identity_containment_effect, ApprovedItsmTicket,
    HelpdeskResetAuditEvent, IdentityEffectObservation, MfaCaPostureObservation,
    OAuthGrantObservation,
};
use fdai_domain_core::threat_coverage_control_plane::{
    arbitrate_objective_precedence, build_trend_coverage_entry, compute_security_replay_digest,
    project_full_15_trend_matrix, simulate_security_containment_twin,
    validate_a3e_standing_envelope, ObjectiveRank, StandingEmergencyEnvelope,
    CANONICAL_SECURITY_ACTION_TYPES, CANONICAL_THREAT_TRENDS,
};
use fdai_domain_core::visibility_kev_edr_engine::{
    evaluate_edr_tamper_and_byovd, evaluate_kev_emergency_patch_sla, evaluate_post_patch_closure,
    evaluate_sensor_coverage_gap, EdrTamperObservation, KevExposureRecord, PostPatchEvidence,
};
use fdai_http_runtime::axum::{
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use fdai_http_runtime::serde_json::{self, json, Value};

async fn get_threat_coverage_specs() -> (StatusCode, Json<Value>) {
    (
        StatusCode::OK,
        Json(json!({
            "schema_version": "fdai.threat_coverage.specs.v1",
            "execution_authority": false,
            "total_trends": CANONICAL_THREAT_TRENDS.len(),
            "trends": CANONICAL_THREAT_TRENDS,
        })),
    )
}

async fn post_evaluate_coverage_matrix(Json(body): Json<Value>) -> (StatusCode, Json<Value>) {
    let items = body
        .get("observations")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut entries = Vec::with_capacity(items.len());
    for item in &items {
        let trend_id = item.get("trend_id").and_then(Value::as_str).unwrap_or("");
        let sub_id = item
            .get("subscription_id")
            .and_then(Value::as_str)
            .unwrap_or("unknown_subscription");
        let svc_id = item
            .get("business_service_id")
            .and_then(Value::as_str)
            .unwrap_or("");
        let source_connected = item
            .get("source_connected")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let observed = item
            .get("observed_assets")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let total = item
            .get("total_assets")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let lag = item
            .get("freshness_lag_secs")
            .and_then(Value::as_u64)
            .unwrap_or(u64::MAX);
        let max_lag = item
            .get("max_freshness_secs")
            .and_then(Value::as_u64)
            .unwrap_or(300);
        let source = item
            .get("evidence_source")
            .and_then(Value::as_str)
            .unwrap_or("unspecified");
        entries.push(build_trend_coverage_entry(
            trend_id,
            sub_id,
            svc_id,
            source_connected,
            observed,
            total,
            lag,
            max_lag,
            source,
        ));
    }
    let default_sub = body
        .get("subscription_id")
        .and_then(Value::as_str)
        .unwrap_or("unknown_subscription");
    let (complete_entries, summary) = project_full_15_trend_matrix(default_sub, &entries);
    (
        StatusCode::OK,
        Json(json!({
            "schema_version": "fdai.threat_coverage.matrix.v1",
            "execution_authority": false,
            "false_healthy_blocked": true,
            "summary": summary,
            "entries": complete_entries,
        })),
    )
}

async fn get_live_coverage_matrix() -> (StatusCode, Json<Value>) {
    let default_sub = std::env::var("FDAI_PRIMARY_SUBSCRIPTION_ID")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| String::from("unassigned_subscription"));
    let (entries, summary) = project_full_15_trend_matrix(&default_sub, &[]);
    (
        StatusCode::OK,
        Json(json!({
            "schema_version": "fdai.threat_coverage.live_matrix.v1",
            "execution_authority": false,
            "false_healthy_blocked": true,
            "registered_security_action_types": CANONICAL_SECURITY_ACTION_TYPES,
            "summary": summary,
            "entries": entries,
        })),
    )
}

fn dispatch_wave_evaluator(kind: &str, payload: Value) -> Result<Value, String> {
    match kind {
        "a3e_envelope" => {
            let env: StandingEmergencyEnvelope = serde_json::from_value(
                payload.get("envelope").cloned().unwrap_or(Value::Null),
            )
            .map_err(|e| format!("invalid_envelope:{e}"))?;
            let now_s = payload.get("now_unix_s").and_then(Value::as_u64).unwrap_or(0);
            let intensity = payload
                .get("containment_intensity")
                .and_then(Value::as_f64)
                .unwrap_or(1.5);
            let burn = payload
                .get("baseline_slo_burn_pct")
                .and_then(Value::as_f64)
                .unwrap_or(0.5);
            let deps = payload
                .get("coupled_dependencies")
                .and_then(Value::as_u64)
                .unwrap_or(1);
            let twin = simulate_security_containment_twin(&env.action_type, intensity, burn, deps)
                .map_err(String::from)?;
            let verdict = validate_a3e_standing_envelope(&env, now_s, twin.predicted_blast_radius);
            let arb = arbitrate_objective_precedence(
                ObjectiveRank::SafetySecurityIdentity,
                ObjectiveRank::ServiceSloRtoRpo,
                twin.predicted_slo_burn_pct.round().clamp(0.0, 100.0) as u8,
                false,
            );
            let replay = compute_security_replay_digest(
                payload.get("trend_id").and_then(Value::as_str).unwrap_or("T01"),
                payload.get("subscription_id").and_then(Value::as_str).unwrap_or("sub"),
                payload
                    .get("business_service_id")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown_service"),
                if verdict.is_ok() { "a3_e_authorized" } else { "denied" },
                now_s,
            );
            Ok(json!({
                "authorized": verdict.is_ok(),
                "autonomy_or_error": verdict.map(|c| json!(c)).unwrap_or_else(|e| json!(e)),
                "odin_arbitration": arb,
                "twin_preview": twin,
                "replay_digest": replay,
            }))
        }
        "oauth_grant" => {
            let obs: OAuthGrantObservation =
                serde_json::from_value(payload).map_err(|e| format!("invalid_oauth:{e}"))?;
            Ok(json!({ "proposal": evaluate_oauth_permission_grant(&obs) }))
        }
        "mfa_ca_drift" => {
            let obs: MfaCaPostureObservation =
                serde_json::from_value(payload).map_err(|e| format!("invalid_mfa_ca:{e}"))?;
            Ok(json!({ "proposals": evaluate_mfa_ca_posture_drift(&obs) }))
        }
        "helpdesk_reset" => {
            let event: HelpdeskResetAuditEvent = serde_json::from_value(
                payload.get("event").cloned().unwrap_or(Value::Null),
            )
            .map_err(|e| format!("invalid_event:{e}"))?;
            let ticket: Option<ApprovedItsmTicket> = payload
                .get("ticket")
                .filter(|v| !v.is_null())
                .cloned()
                .map(serde_json::from_value)
                .transpose()
                .map_err(|e| format!("invalid_ticket:{e}"))?;
            Ok(json!(verify_helpdesk_reset_against_ticket(&event, ticket.as_ref())))
        }
        "identity_effect" => {
            let obs: IdentityEffectObservation =
                serde_json::from_value(payload).map_err(|e| format!("invalid_obs:{e}"))?;
            match verify_identity_containment_effect(&obs) {
                Ok(code) => Ok(json!({ "verified": true, "status": code })),
                Err(code) => Ok(json!({ "verified": false, "error": code })),
            }
        }
        "sensor_gap" => {
            let sub = payload.get("subscription_id").and_then(Value::as_str).unwrap_or("sub");
            let inv: Vec<String> = serde_json::from_value(
                payload.get("inventory_asset_ids").cloned().unwrap_or_else(|| json!([])),
            )
            .map_err(|e| format!("invalid_inventory:{e}"))?;
            let rep: Vec<String> = serde_json::from_value(
                payload
                    .get("sensor_reporting_asset_ids")
                    .cloned()
                    .unwrap_or_else(|| json!([])),
            )
            .map_err(|e| format!("invalid_reporting:{e}"))?;
            let std_ok = payload
                .get("standard_assignment_active")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            Ok(json!(evaluate_sensor_coverage_gap(sub, &inv, &rep, std_ok)))
        }
        "kev_sla" => {
            let rec: KevExposureRecord =
                serde_json::from_value(payload).map_err(|e| format!("invalid_kev:{e}"))?;
            Ok(json!(evaluate_kev_emergency_patch_sla(&rec)))
        }
        "post_patch" => {
            let ev: PostPatchEvidence =
                serde_json::from_value(payload).map_err(|e| format!("invalid_post_patch:{e}"))?;
            Ok(json!(evaluate_post_patch_closure(&ev)))
        }
        "edr_tamper" => {
            let obs: EdrTamperObservation =
                serde_json::from_value(payload).map_err(|e| format!("invalid_edr:{e}"))?;
            Ok(json!({ "actions": evaluate_edr_tamper_and_byovd(&obs) }))
        }
        "egress_beacon" => {
            let obs: EgressBeaconObservation =
                serde_json::from_value(payload).map_err(|e| format!("invalid_beacon:{e}"))?;
            let verdict = analyze_egress_beacon_causality(&obs).map_err(String::from)?;
            Ok(json!(verdict))
        }
        "updater_drift" => {
            let obs: UpdaterSupplyChainObservation =
                serde_json::from_value(payload).map_err(|e| format!("invalid_updater:{e}"))?;
            Ok(json!(evaluate_updater_supply_chain_drift(&obs)))
        }
        "dlp_exfil" => {
            let obs: DlpExfiltrationObservation =
                serde_json::from_value(payload).map_err(|e| format!("invalid_dlp:{e}"))?;
            Ok(json!(evaluate_dlp_exfiltration_guard(&obs)))
        }
        "recovery_separation" => {
            let backup: Vec<String> = serde_json::from_value(
                payload.get("backup_admins").cloned().unwrap_or_else(|| json!([])),
            )
            .map_err(|e| format!("invalid_backup_admins:{e}"))?;
            let ops: Vec<String> = serde_json::from_value(
                payload.get("daily_ops_admins").cloned().unwrap_or_else(|| json!([])),
            )
            .map_err(|e| format!("invalid_ops_admins:{e}"))?;
            let shared_mfa = payload
                .get("shared_mfa_recovery_path")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let locked = payload
                .get("backup_vault_immutable_locked")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let mua = payload.get("mua_enabled").and_then(Value::as_bool).unwrap_or(false);
            Ok(json!(audit_recovery_admin_separation(
                &backup, &ops, shared_mfa, locked, mua
            )))
        }
        "cleanroom_dr" => {
            let ev: CleanRoomDrDrillEvidence =
                serde_json::from_value(payload).map_err(|e| format!("invalid_dr:{e}"))?;
            Ok(json!(evaluate_cleanroom_dr_drill(&ev)))
        }
        "ai_mlbom" => {
            let assets: Vec<AiComponentAsset> =
                serde_json::from_value(payload).map_err(|e| format!("invalid_mlbom:{e}"))?;
            Ok(json!(build_ai_mlbom_inventory(&assets)))
        }
        "ai_redteam" => {
            let input: CustomerAiRedTeamInput =
                serde_json::from_value(payload).map_err(|e| format!("invalid_redteam:{e}"))?;
            Ok(json!(evaluate_customer_ai_redteam_gate(&input)))
        }
        "cicd_audit" => {
            let input: CicdPipelineAuditInput =
                serde_json::from_value(payload).map_err(|e| format!("invalid_cicd:{e}"))?;
            Ok(json!(audit_cicd_pipeline_and_trap_repo(&input)))
        }
        "dev_endpoint" => {
            let obs: DevEndpointComplianceObservation =
                serde_json::from_value(payload).map_err(|e| format!("invalid_dev_ep:{e}"))?;
            Ok(json!(evaluate_dev_endpoint_cloud_containment(&obs)))
        }
        "edge_appliance" => {
            let obs: EdgeApplianceIntegrityObservation =
                serde_json::from_value(payload).map_err(|e| format!("invalid_edge:{e}"))?;
            Ok(json!(evaluate_edge_appliance_integrity_and_containment(&obs)))
        }
        "living_rule" => {
            let rev: LivingRuleCandidateReview =
                serde_json::from_value(payload).map_err(|e| format!("invalid_living_rule:{e}"))?;
            Ok(json!(evaluate_living_rule_candidate_promotion(&rev)))
        }
        _ => Err(format!("unsupported_evaluator:{kind}")),
    }
}

async fn post_evaluate_wave(Json(body): Json<Value>) -> (StatusCode, Json<Value>) {
    let kind = body
        .get("evaluator")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let payload = body.get("payload").cloned().unwrap_or_else(|| json!({}));

    match dispatch_wave_evaluator(kind, payload) {
        Ok(data) => (
            StatusCode::OK,
            Json(json!({
                "evaluator": kind,
                "execution_authority": false,
                "result": data,
            })),
        ),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({
                "evaluator": kind,
                "execution_authority": false,
                "error": err,
            })),
        ),
    }
}

pub fn build_threat_coverage_routes() -> Router {
    Router::new()
        .route(
            "/v1/security/threat-coverage/specs",
            get(get_threat_coverage_specs),
        )
        .route(
            "/v1/security/threat-coverage/live-matrix",
            get(get_live_coverage_matrix),
        )
        .route(
            "/v1/security/threat-coverage/matrix",
            post(post_evaluate_coverage_matrix),
        )
        .route(
            "/v1/security/threat-coverage/evaluate-wave",
            post(post_evaluate_wave),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn threat_coverage_gateway_serves_15_specs_and_evaluates_matrix_honestly() {
        let (st, Json(specs)) = get_threat_coverage_specs().await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(specs["total_trends"], 15);
        assert_eq!(specs["execution_authority"], false);

        let (st_m, Json(mat)) = post_evaluate_coverage_matrix(Json(json!({
            "observations": [
                {
                    "trend_id": "T01",
                    "subscription_id": "sub-01",
                    "business_service_id": "svc-payments",
                    "source_connected": true,
                    "observed_assets": 10,
                    "total_assets": 10,
                    "freshness_lag_secs": 30,
                    "max_freshness_secs": 300,
                    "evidence_source": "entra-graph"
                },
                {
                    "trend_id": "T14",
                    "subscription_id": "sub-01",
                    "business_service_id": "",
                    "source_connected": false,
                    "observed_assets": 0,
                    "total_assets": 4,
                    "freshness_lag_secs": 0,
                    "max_freshness_secs": 300,
                    "evidence_source": "edge-syslog"
                }
            ]
        })))
        .await;
        assert_eq!(st_m, StatusCode::OK);
        assert_eq!(mat["summary"]["false_healthy_blocked"], true);
        assert_eq!(mat["summary"]["all_15_trends_verified"], false);
        assert_eq!(mat["entries"].as_array().map(Vec::len), Some(15));
        assert_eq!(mat["entries"][0]["trend_id"], "T01");
        assert_eq!(mat["entries"][0]["coverage_state"], "verified_covered");
        assert_eq!(mat["entries"][13]["trend_id"], "T14");
        assert_eq!(mat["entries"][13]["coverage_state"], "blindspot_unknown");
        assert_eq!(mat["entries"][13]["business_service_id"], "unknown_service");

        let (st_live, Json(live)) = get_live_coverage_matrix().await;
        assert_eq!(st_live, StatusCode::OK);
        assert_eq!(live["execution_authority"], false);
        assert_eq!(live["entries"].as_array().map(Vec::len), Some(15));
        assert_eq!(live["summary"]["blindspot_count"], 15);
    }

    #[test]
    fn threat_coverage_ssot_all_18_actions_exist_in_catalog_and_runtime_support() {
        let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .expect("repo root");
        let action_dir = repo_root.join("rule-catalog/action-types");
        let runtime_raw = std::fs::read_to_string(
            repo_root.join("config/action-type-runtime-support.json"),
        )
        .expect("read action-type-runtime-support.json");
        let runtime: Value =
            serde_json::from_str(&runtime_raw).expect("parse action-type-runtime-support.json");
        let bindings = runtime["bindings"].as_object().expect("bindings map");
        let profiles = runtime["support_profiles"]
            .as_object()
            .expect("support_profiles map");
        let actions = runtime["actions"].as_object().expect("actions map");

        for action_name in CANONICAL_SECURITY_ACTION_TYPES {
            let yaml_path = action_dir.join(format!("{action_name}.yaml"));
            assert!(
                yaml_path.exists(),
                "missing ActionType YAML manifest: {}",
                yaml_path.display()
            );
            let versioned = format!("{action_name}@1.0.0");
            let entry = actions
                .get(&versioned)
                .unwrap_or_else(|| panic!("missing runtime-support entry for {versioned}"));
            let entry_bindings = entry["bindings"]
                .as_object()
                .expect("action bindings map");
            assert!(
                !entry_bindings.is_empty(),
                "runtime-support bindings must not be empty for {versioned}"
            );
            for (b_key, p_val) in entry_bindings {
                assert!(
                    bindings.contains_key(b_key),
                    "dangling binding `{b_key}` referenced by {versioned}"
                );
                let p_name = p_val.as_str().expect("profile string");
                assert!(
                    profiles.contains_key(p_name),
                    "dangling support_profile `{p_name}` referenced by {versioned}"
                );
            }
        }
    }

    #[tokio::test]
    async fn threat_coverage_gateway_evaluates_wave_endpoints_with_zero_execution_authority() {
        let (st, Json(body)) = post_evaluate_wave(Json(json!({
            "evaluator": "kev_sla",
            "payload": {
                "cve_id": "CVE-2026-1001",
                "is_cisa_kev": true,
                "internet_exposed": true,
                "production_service": true,
                "detected_at_unix_s": 100,
                "now_unix_s": 80000,
                "patch_applied": false
            }
        })))
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(body["execution_authority"], false);
        assert_eq!(body["result"]["autonomy_class"], "autonomy.a3_e");
        assert_eq!(
            body["result"]["recommended_action"],
            "remediate.restrict-network-access"
        );
    }
}
