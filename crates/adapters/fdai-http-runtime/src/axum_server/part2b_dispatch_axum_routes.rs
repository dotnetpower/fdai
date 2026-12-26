//! SRP submodule `part2b_dispatch_axum_routes` split from `part2_dispatch_axum_request`.

#[allow(unused_imports)]
use super::*;
use crate::incident_interventions::{Intervention, InterventionError, InterventionOutcome};

/// The answer for a list that could not be read. An empty list would say that nothing exists.
fn read_unavailable(reason: &str, entitlement: Option<&str>, head_only: bool) -> Response {
    let body = serde_json::json!({
        "reason": reason,
        "measurement_status": "not-measured",
        "execution_authority": false,
    });
    json_api_response(StatusCode::SERVICE_UNAVAILABLE, &body, entitlement, &[], head_only)
}

/// Role an incident intervention needs. The request may ask for a stricter role than the action
/// implies, but it can never lower the floor.
fn intervention_role_floor(action_kind: &str, requested: Option<&str>) -> OperatorRole {
    let floor = if action_kind.contains("approve") || action_kind.contains("enforce") {
        OperatorRole::Approver
    } else {
        OperatorRole::Contributor
    };
    requested
        .and_then(OperatorRole::parse_str)
        .filter(|role| role.rank() > floor.rank())
        .unwrap_or(floor)
}

#[cfg(test)]
mod intervention_role_tests {
    use super::*;

    #[test]
    fn a_request_cannot_lower_the_role_floor() {
        for lower in ["reader", "contributor", "break_glass", "unknown"] {
            assert_eq!(
                intervention_role_floor("incident.approve", Some(lower)),
                OperatorRole::Approver
            );
        }
        assert_eq!(
            intervention_role_floor("incident.note", Some("reader")),
            OperatorRole::Contributor
        );
        assert_eq!(
            intervention_role_floor("incident.note", Some("owner")),
            OperatorRole::Owner
        );
        assert_eq!(
            intervention_role_floor("incident.enforce", None),
            OperatorRole::Approver
        );
    }
}

pub(super) fn parse_dynamical_causal_edges(
    parsed: &serde_json::Value,
) -> Result<Vec<crate::causal_ontology::DynamicalCausalEdge>, &'static str> {
    let mut edges = Vec::new();
    let Some(arr) = parsed.get("edges").and_then(serde_json::Value::as_array) else {
        return Err("graph requires at least one edge");
    };
    if arr.len() > 512 {
        return Err("graph exceeds 512 edge limit");
    }
    for e in arr {
        let from = e.get("from").and_then(serde_json::Value::as_str).unwrap_or("").trim();
        let to = e.get("to").and_then(serde_json::Value::as_str).unwrap_or("").trim();
        let weight = e.get("weight").and_then(serde_json::Value::as_f64).unwrap_or(1.0);
        if from.is_empty() || to.is_empty() || from.len() > 128 || to.len() > 128 || !weight.is_finite() {
            return Err("invalid dynamical causal edge endpoint or non-finite weight");
        }
        let polarity = match e.get("polarity").and_then(serde_json::Value::as_str).unwrap_or("excitatory") {
            "inhibitory" => crate::causal_ontology::CausalPolarity::Inhibitory,
            "homeostatic" => crate::causal_ontology::CausalPolarity::Homeostatic,
            _ => crate::causal_ontology::CausalPolarity::Excitatory,
        };
        let mechanism = match e.get("mechanism").and_then(serde_json::Value::as_str).unwrap_or("linear") {
            "piecewise_saturation" => {
                let threshold = e.get("threshold").and_then(serde_json::Value::as_f64).unwrap_or(0.7);
                let knee_gain = e.get("knee_gain").and_then(serde_json::Value::as_f64).unwrap_or(2.0);
                if !threshold.is_finite() || !knee_gain.is_finite() {
                    return Err("non-finite piecewise_saturation mechanism parameter");
                }
                crate::causal_ontology::CausalMechanismKind::PiecewiseSaturation { threshold, knee_gain }
            }
            "queueing_kingman" => {
                let capacity_ceiling = e.get("capacity_ceiling").and_then(serde_json::Value::as_f64).unwrap_or(1.0);
                if !capacity_ceiling.is_finite() || capacity_ceiling <= 0.0 {
                    return Err("invalid queueing_kingman capacity_ceiling");
                }
                crate::causal_ontology::CausalMechanismKind::QueueingKingman { capacity_ceiling }
            }
            "threshold_breaker" => {
                let trip_point = e.get("trip_point").and_then(serde_json::Value::as_f64).unwrap_or(0.8);
                if !trip_point.is_finite() {
                    return Err("non-finite threshold_breaker trip_point");
                }
                crate::causal_ontology::CausalMechanismKind::ThresholdBreaker { trip_point }
            }
            _ => crate::causal_ontology::CausalMechanismKind::Linear,
        };
        let inh: Vec<String> = e
            .get("unless")
            .and_then(serde_json::Value::as_array)
            .map(|a| a.iter().filter_map(serde_json::Value::as_str).take(16).map(String::from).collect())
            .unwrap_or_default();
        edges.push(crate::causal_ontology::DynamicalCausalEdge {
            from: from.to_string(),
            to: to.to_string(),
            weight,
            polarity,
            mechanism,
            lag_steps: e.get("lag_steps").and_then(serde_json::Value::as_u64).unwrap_or(1) as usize,
            unless_inhibitors: inh,
        });
    }
    if edges.is_empty() {
        return Err("graph requires at least one edge");
    }
    Ok(edges)
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) async fn dispatch_axum_request_tail(
    state: &AppState,
    req: Request,
    headers: &HeaderMap,
    eff_method: &str,
    norm_path: &str,
    identity: &VerifiedOperatorIdentity,
    entitlement: Option<&str>,
    now_iso: &String,
    query_str: &str,
    head_only: bool,
) -> Response {
    match (eff_method, norm_path) {
        ("POST", "/ontology/causal/simulate-feedback") => {
            let raw_bytes = match to_bytes(req.into_body(), MAX_INTERVENTION_BODY_BYTES).await {
                Ok(b) => b,
                Err(_) => {
                    let err = serde_json::json!({"error":{"status":413,"message":"feedback payload exceeds 16 KiB limit"}});
                    return json_api_response(StatusCode::PAYLOAD_TOO_LARGE, &err, entitlement, &[], false);
                }
            };
            let parsed: serde_json::Value = match serde_json::from_slice(&raw_bytes) {
                Ok(v) => v,
                Err(_) => {
                    let err = serde_json::json!({"error":{"status":400,"message":"invalid feedback JSON payload"}});
                    return json_api_response(StatusCode::BAD_REQUEST, &err, entitlement, &[], false);
                }
            };
            let edges = match parse_dynamical_causal_edges(&parsed) {
                Ok(e) => e,
                Err(msg) => {
                    let err = serde_json::json!({"error":{"status":400,"message":msg}});
                    return json_api_response(StatusCode::BAD_REQUEST, &err, entitlement, &[], false);
                }
            };
            let mut init = BTreeMap::new();
            if let Some(obj) = parsed.get("initial_state").and_then(serde_json::Value::as_object) {
                for (k, v) in obj.iter().take(256) {
                    if let Some(f) = v.as_f64().filter(|x| x.is_finite()) {
                        init.insert(k.clone(), f);
                    }
                }
            }
            let mut inhibitors = BTreeMap::new();
            if let Some(obj) = parsed.get("inhibitors").and_then(serde_json::Value::as_object) {
                for (k, v) in obj.iter().take(256) {
                    inhibitors.insert(k.clone(), v.as_bool());
                }
            }
            let target = parsed.get("treatment").or_else(|| parsed.get("target")).and_then(serde_json::Value::as_str).unwrap_or("");
            let do_val = parsed.get("do_value").and_then(serde_json::Value::as_f64).unwrap_or(0.0);
            let steps = parsed.get("steps").and_then(serde_json::Value::as_u64).unwrap_or(12) as usize;
            let damping = parsed.get("damping").and_then(serde_json::Value::as_f64).unwrap_or(0.6);
            match crate::causal_ontology::simulate_time_unrolled_feedback(
                &edges, &init, target, do_val, steps, damping, &inhibitors,
            ) {
                Ok(rec) => {
                    let body = serde_json::json!({
                        "execution_authority": false,
                        "treatment": rec.treatment,
                        "do_value": rec.do_value,
                        "steps_executed": rec.steps_executed,
                        "converged": rec.converged,
                        "max_step_delta": rec.max_step_delta,
                        "inhibited_edges": rec.inhibited_edges,
                        "uncertain_edges": rec.uncertain_edges,
                        "final_values": rec.final_values
                    });
                    json_api_response(StatusCode::OK, &body, entitlement, &[], false)
                }
                Err(e) => {
                    let err = serde_json::json!({"error":{"status":422,"message":e}});
                    json_api_response(StatusCode::UNPROCESSABLE_ENTITY, &err, entitlement, &[], false)
                }
            }
        }
        ("POST", "/ontology/temporal/infer") => {
            let raw_bytes = match to_bytes(req.into_body(), MAX_TEMPORAL_BODY_BYTES).await {
                Ok(b) => b,
                Err(_) => {
                    let err = serde_json::json!({"error":{"status":413,"message":"temporal payload exceeds 1 MiB limit"}});
                    return json_api_response(StatusCode::PAYLOAD_TOO_LARGE, &err, entitlement, &[], false);
                }
            };
            let parsed: serde_json::Value = match serde_json::from_slice(&raw_bytes) {
                Ok(v) => v,
                Err(_) => {
                    let err = serde_json::json!({"error":{"status":400,"message":"invalid temporal JSON payload"}});
                    return json_api_response(StatusCode::BAD_REQUEST, &err, entitlement, &[], false);
                }
            };
            let cause_concept = parsed.get("cause_concept").and_then(serde_json::Value::as_str).unwrap_or("").trim();
            let effect_concept = parsed.get("effect_concept").and_then(serde_json::Value::as_str).unwrap_or("").trim();
            if cause_concept.is_empty() || effect_concept.is_empty() {
                let err = serde_json::json!({"error":{"status":400,"message":"cause_concept and effect_concept are required"}});
                return json_api_response(StatusCode::BAD_REQUEST, &err, entitlement, &[], false);
            }
            let wants_persist = parsed
                .get("persist_evidence")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false);
            if wants_persist {
                let can_write = identity.principal.roles.contains(&OperatorRole::Contributor)
                    || identity.principal.roles.contains(&OperatorRole::Approver)
                    || identity.principal.roles.contains(&OperatorRole::Owner);
                if !can_write {
                    let err = serde_json::json!({
                        "error": {
                            "status": 403,
                            "code": "temporal_persist_evidence_forbidden",
                            "message": "persist_evidence requires Contributor, Approver, or Owner role"
                        }
                    });
                    return json_api_response(StatusCode::FORBIDDEN, &err, entitlement, &[], false);
                }
            }
            if let Some(req_cutoff) = parsed.get("cutoff").and_then(serde_json::Value::as_str) {
                if !fdai_domain_core::anti_hallucination::bind_as_of_cutoff(req_cutoff, &now_iso, 300)
                    .map(|b| b.accepted)
                    .unwrap_or(false)
                {
                    let err = serde_json::json!({
                        "error": {
                            "status": 400,
                            "code": "temporal_cutoff_exceeds_now",
                            "message": "requested cutoff exceeds server clock skew bound"
                        }
                    });
                    return json_api_response(StatusCode::BAD_REQUEST, &err, entitlement, &[], false);
                }
            }
            let parse_pts = |key: &str| -> Vec<fdai_domain_core::temporal_causal::TelemetryPoint> {
                parsed
                    .get(key)
                    .and_then(serde_json::Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .take(4096)
                            .filter_map(|p| {
                                let ts = p.get("valid_at_ms").and_then(serde_json::Value::as_i64)?;
                                let val = p.get("value").and_then(serde_json::Value::as_f64)?;
                                Some(fdai_domain_core::temporal_causal::TelemetryPoint {
                                    valid_at_ms: ts,
                                    value: val,
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            };
            let mut cause_pts = parse_pts("cause_series");
            let mut effect_pts = parse_pts("effect_series");
            let mut series_source = "request_payload";
            let mut tiers_used: Vec<String> = Vec::new();
            if cause_pts.is_empty() || effect_pts.is_empty() {
                if let (Some(rid), Some(from_iso)) = (
                    parsed.get("resource_id").and_then(serde_json::Value::as_str),
                    parsed.get("from").and_then(serde_json::Value::as_str),
                ) {
                    let cutoff_iso = parsed.get("cutoff").and_then(serde_json::Value::as_str).unwrap_or(&now_iso);
                    let hot_days = parsed.get("hot_retention_days").and_then(serde_json::Value::as_u64).unwrap_or(7) as u32;
                    if let Some(c_rows) = state
                        .infra
                        .query_tiered_telemetry_series(rid, cause_concept, from_iso, cutoff_iso, hot_days, 2048, &now_iso)
                        .await
                    {
                        series_source = "postgres_tiered_hot_warm";
                        for (ts, val, tier) in c_rows {
                            if !tiers_used.contains(&tier) {
                                tiers_used.push(tier);
                            }
                            cause_pts.push(fdai_domain_core::temporal_causal::TelemetryPoint { valid_at_ms: ts, value: val });
                        }
                    }
                    if let Some(e_rows) = state
                        .infra
                        .query_tiered_telemetry_series(rid, effect_concept, from_iso, cutoff_iso, hot_days, 2048, &now_iso)
                        .await
                    {
                        for (ts, val, tier) in e_rows {
                            if !tiers_used.contains(&tier) {
                                tiers_used.push(tier);
                            }
                            effect_pts.push(fdai_domain_core::temporal_causal::TelemetryPoint { valid_at_ms: ts, value: val });
                        }
                    }
                }
            }
            if cause_pts.is_empty() || effect_pts.is_empty() {
                let err = serde_json::json!({
                    "error": {
                        "status": 422,
                        "code": "empty_temporal_series",
                        "message": "cause_series and effect_series must be non-empty"
                    }
                });
                return json_api_response(StatusCode::UNPROCESSABLE_ENTITY, &err, entitlement, &[], false);
            }
            let max_lag = parsed.get("max_lag").and_then(serde_json::Value::as_u64).unwrap_or(4).clamp(1, 12) as usize;
            let cutoff_ms = parsed
                .get("evidence_cutoff_ms")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or_else(|| {
                    cause_pts
                        .iter()
                        .chain(effect_pts.iter())
                        .map(|p| p.valid_at_ms)
                        .max()
                        .unwrap_or(0)
                });
            let cause_series = fdai_domain_core::temporal_causal::MetricTimeSeries {
                concept: cause_concept.to_string(),
                points: cause_pts,
            };
            let effect_series = fdai_domain_core::temporal_causal::MetricTimeSeries {
                concept: effect_concept.to_string(),
                points: effect_pts,
            };
            let mut confounder_series: Vec<fdai_domain_core::temporal_causal::MetricTimeSeries> = Vec::new();
            if let Some(arr) = parsed
                .get("confounders")
                .or_else(|| parsed.get("confounder_series"))
                .and_then(serde_json::Value::as_array)
            {
                for item in arr.iter().take(16) {
                    let concept = item
                        .get("concept")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("")
                        .trim();
                    if concept.is_empty() || concept.len() > 128 {
                        continue;
                    }
                    let pts: Vec<fdai_domain_core::temporal_causal::TelemetryPoint> = item
                        .get("series")
                        .or_else(|| item.get("points"))
                        .and_then(serde_json::Value::as_array)
                        .map(|s| {
                            s.iter()
                                .take(4096)
                                .filter_map(|p| {
                                    let ts = p.get("valid_at_ms").and_then(serde_json::Value::as_i64)?;
                                    let val = p
                                        .get("value")
                                        .and_then(serde_json::Value::as_f64)
                                        .filter(|v| v.is_finite())?;
                                    Some(fdai_domain_core::temporal_causal::TelemetryPoint {
                                        valid_at_ms: ts,
                                        value: val,
                                    })
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    if !pts.is_empty() {
                        confounder_series.push(fdai_domain_core::temporal_causal::MetricTimeSeries {
                            concept: concept.to_string(),
                            points: pts,
                        });
                    }
                }
            }
            let max_skew_ms = parsed
                .get("max_skew_ms")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(60_000)
                .clamp(1_000, 3_600_000);
            let mut graph = fdai_domain_core::temporal_causal::build_azure_failure_ontology_graph();
            let mut topology_source = "static_template_fallback";
            if let Some(sub_id) = parsed
                .get("subscription_id")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let as_of = parsed
                    .get("cutoff")
                    .or_else(|| parsed.get("as_of"))
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or(&now_iso);
                if let Some(db_edges) = state
                    .infra
                    .query_bitemporal_causal_topology(sub_id, as_of, as_of, &now_iso)
                    .await
                {
                    if !db_edges.is_empty() {
                        topology_source = "bitemporal_postgres";
                        for (from, to, weight, inh) in db_edges.into_iter().take(256) {
                            let inh_refs: Vec<&str> = inh.iter().map(String::as_str).collect();
                            graph.add_edge(&from, &to, weight, &inh_refs);
                        }
                    }
                }
            }
            if let Some(arr) = parsed.get("edges").and_then(serde_json::Value::as_array) {
                for e in arr.iter().take(128) {
                    let from = e.get("from").and_then(serde_json::Value::as_str).unwrap_or("").trim();
                    let to = e.get("to").and_then(serde_json::Value::as_str).unwrap_or("").trim();
                    let weight = e.get("weight").and_then(serde_json::Value::as_f64).unwrap_or(0.8);
                    if !from.is_empty() && !to.is_empty() && from != to && weight.is_finite() {
                        graph.add_edge(from, to, weight, &[]);
                    }
                }
            }
            let confounders_evaluated = confounder_series.len();
            // Long series take a while to compare, which must not hold up other requests.
            let verdict = tokio::task::spawn_blocking(move || {
                fdai_domain_core::temporal_causal::infer_temporal_causal_verdict(
                    &cause_series,
                    &effect_series,
                    &confounder_series,
                    &graph,
                    cutoff_ms,
                    max_skew_ms,
                    max_lag,
                )
            })
            .await
            .unwrap_or_default();
            let confounder_controlled = verdict.confounders_controlled();
            let grade_slug = match verdict.grade {
                fdai_domain_core::temporal_causal::CausalEvidenceGrade::InsufficientEvidence => "insufficient_evidence",
                fdai_domain_core::temporal_causal::CausalEvidenceGrade::AssociationOnly => "association_only",
                fdai_domain_core::temporal_causal::CausalEvidenceGrade::Confounded => "confounded",
                fdai_domain_core::temporal_causal::CausalEvidenceGrade::TemporalGrangerSupported => "temporal_granger_supported",
                fdai_domain_core::temporal_causal::CausalEvidenceGrade::QuasiExperimental => "quasi_experimental",
                fdai_domain_core::temporal_causal::CausalEvidenceGrade::InterventionalVerified => "interventional_verified",
            };
            let mut persisted = false;
            if wants_persist {
                if let Some(sub_id) = parsed.get("subscription_id").and_then(serde_json::Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
                    let g_digest = fdai_domain_core::ontology_catalog::sha256_prefixed(
                        format!("{cause_concept}:{effect_concept}:{}", verdict.aligned_samples).as_bytes(),
                    );
                    let rec = fdai_adapter_postgres::temporal_causal_pg::CausalEdgeEvidenceRecord {
                        subscription_id: sub_id.to_string(),
                        cause_concept: verdict.cause_concept.clone(),
                        relation_type: String::from("causes"),
                        effect_concept: verdict.effect_concept.clone(),
                        evidence_grade: grade_slug.to_string(),
                        optimal_lag_seconds: verdict.lag_seconds(),
                        granger_r2_gain: verdict.forward_granger_r2_gain.clamp(0.0, 1.0),
                        confounder_controlled,
                        counterfactual_verified: false,
                        evidence_cutoff_iso: parsed.get("cutoff").and_then(serde_json::Value::as_str).unwrap_or(&now_iso).to_string(),
                        graph_digest: g_digest,
                    };
                    persisted = state.infra.persist_causal_edge_evidence(&rec, &now_iso).await;
                }
            }
            let body = serde_json::json!({
                "execution_authority": false,
                "series_source": series_source,
                "topology_source": topology_source,
                "tiers_used": tiers_used,
                "confounders_evaluated": confounders_evaluated,
                "unmeasured_confounders": verdict.unmeasured_confounders,
                "confounder_controlled": confounder_controlled,
                "evidence_persisted": persisted,
                "cause_concept": verdict.cause_concept,
                "effect_concept": verdict.effect_concept,
                "evidence_cutoff_ms": verdict.evidence_cutoff_ms,
                "aligned_samples": verdict.aligned_samples,
                "optimal_lag_steps": verdict.optimal_lag_steps,
                "lag_seconds": verdict.lag_seconds(),
                "p_value": verdict.p_value,
                "forward_granger_r2_gain": verdict.forward_granger_r2_gain,
                "reverse_granger_r2_gain": verdict.reverse_granger_r2_gain,
                "partial_corr_controlled": verdict.partial_corr_controlled,
                "differencing_applied": verdict.differencing_applied,
                "confounder_blocked": verdict.confounder_blocked,
                "evidence_grade": grade_slug,
                "reason_code": verdict.reason_code
            });
            json_api_response(StatusCode::OK, &body, entitlement, &[], false)
        }
        ("POST", "/ontology/temporal/predict-change-risk") => {
            let raw_bytes = match to_bytes(req.into_body(), MAX_INTERVENTION_BODY_BYTES).await {
                Ok(b) => b,
                Err(_) => {
                    let err = serde_json::json!({"error":{"status":413,"message":"change-risk payload exceeds 16 KiB limit"}});
                    return json_api_response(StatusCode::PAYLOAD_TOO_LARGE, &err, entitlement, &[], false);
                }
            };
            let parsed: serde_json::Value = match serde_json::from_slice(&raw_bytes) {
                Ok(v) => v,
                Err(_) => {
                    let err = serde_json::json!({"error":{"status":400,"message":"invalid change-risk JSON payload"}});
                    return json_api_response(StatusCode::BAD_REQUEST, &err, entitlement, &[], false);
                }
            };
            let resource_id = parsed.get("resource_id").and_then(serde_json::Value::as_str).unwrap_or("").trim();
            let change_concept = parsed.get("change_concept").and_then(serde_json::Value::as_str).unwrap_or("").trim();
            let magnitude = parsed.get("magnitude").and_then(serde_json::Value::as_f64).unwrap_or(1.0);
            if resource_id.is_empty() || change_concept.is_empty() || !magnitude.is_finite() {
                let err = serde_json::json!({"error":{"status":400,"message":"resource_id, change_concept, and finite magnitude are required"}});
                return json_api_response(StatusCode::BAD_REQUEST, &err, entitlement, &[], false);
            }
            let mut active_guards = BTreeMap::new();
            if let Some(obj) = parsed.get("active_guards").and_then(serde_json::Value::as_object) {
                for (k, v) in obj.iter().take(64) {
                    active_guards.insert(k.clone(), v.as_bool());
                }
            }
            let wants_persist_gaps = parsed
                .get("persist_gaps")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false);
            if wants_persist_gaps {
                let can_write = identity.principal.roles.contains(&OperatorRole::Contributor)
                    || identity.principal.roles.contains(&OperatorRole::Approver)
                    || identity.principal.roles.contains(&OperatorRole::Owner);
                if !can_write {
                    let err = serde_json::json!({
                        "error": {
                            "status": 403,
                            "code": "persist_gaps_forbidden",
                            "message": "persist_gaps requires Contributor, Approver, or Owner role"
                        }
                    });
                    return json_api_response(StatusCode::FORBIDDEN, &err, entitlement, &[], false);
                }
            }
            let mut graph = fdai_domain_core::causal_ontology::CausalGraph::default();
            let mut topology_source = "static_template_fallback";
            let mut live_topology_edges = 0usize;
            if let Some(sub_id) = parsed
                .get("subscription_id")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let as_of = parsed
                    .get("as_of")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or(&now_iso);
                let eff = parsed
                    .get("effective_at")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or(as_of);
                if let Some(edges) = state
                    .infra
                    .query_bitemporal_causal_topology(sub_id, as_of, eff, &now_iso)
                    .await
                {
                    for (from, to, weight, inh) in &edges {
                        let inh_refs: Vec<&str> = inh.iter().map(String::as_str).collect();
                        graph.add_edge(from, to, *weight, &inh_refs);
                        live_topology_edges += 1;
                    }
                }
            }
            if live_topology_edges > 0 {
                topology_source = "bitemporal_postgres";
                // Merge canonical failure mechanisms so change_concept always has typed downstream linkage
                let base_tpl = fdai_domain_core::temporal_causal::build_azure_failure_ontology_graph();
                for e in base_tpl.edges {
                    let inh_refs: Vec<&str> = e.unless_inhibitors.iter().map(String::as_str).collect();
                    graph.add_edge(&e.from, &e.to, e.weight, &inh_refs);
                }
            } else {
                graph = fdai_domain_core::temporal_causal::build_azure_failure_ontology_graph();
            }
            let pred = fdai_domain_core::temporal_causal::predict_azure_change_risk(
                resource_id,
                change_concept,
                magnitude,
                &active_guards,
                &graph,
            );
            let mut gap_persisted = false;
            if wants_persist_gaps {
                if let (Some(sub_id), Some(missing_guard)) = (
                    parsed.get("subscription_id").and_then(serde_json::Value::as_str).map(str::trim).filter(|s| !s.is_empty()),
                    pred.missing_recommended_guard.as_deref(),
                ) {
                    let rec = fdai_adapter_postgres::temporal_causal_pg::PreventiveGuardGapRecord {
                        subscription_id: sub_id.to_string(),
                        resource_id: pred.resource_id.clone(),
                        resource_type: parsed.get("resource_type").and_then(serde_json::Value::as_str).unwrap_or("resource").to_string(),
                        failure_class: pred.failure_class.slug().to_string(),
                        missing_guard: missing_guard.to_string(),
                        reason: format!("change_risk_prediction:{change_concept}"),
                    };
                    gap_persisted = state.infra.upsert_preventive_guard_gap(&rec, &now_iso).await;
                }
            }
            let body = serde_json::json!({
                "execution_authority": false,
                "topology_source": topology_source,
                "live_topology_edges": live_topology_edges,
                "gap_persisted": gap_persisted,
                "resource_id": pred.resource_id,
                "change_concept": pred.change_concept,
                "failure_class": pred.failure_class.slug(),
                "peak_risk_score": pred.peak_risk_score,
                "inhibited_edges": pred.inhibited_edges,
                "uncertain_edges": pred.uncertain_edges,
                "missing_recommended_guard": pred.missing_recommended_guard,
                "requires_review": pred.requires_review,
                "expected_downstream_impact": pred.expected_downstream_impact
            });
            json_api_response(StatusCode::OK, &body, entitlement, &[], false)
        }
        ("POST", "/ontology/causal/intervene" | "/ontology/causal/counterfactual") => {
            let raw_bytes = match to_bytes(req.into_body(), MAX_INTERVENTION_BODY_BYTES).await {
                Ok(b) => b,
                Err(_) => {
                    let err = serde_json::json!({"error":{"status":413,"message":"causal payload exceeds 16 KiB limit"}});
                    return json_api_response(StatusCode::PAYLOAD_TOO_LARGE, &err, entitlement, &[], false);
                }
            };
            let parsed: serde_json::Value = match serde_json::from_slice(&raw_bytes) {
                Ok(v) => v,
                Err(_) => {
                    let err = serde_json::json!({"error":{"status":400,"message":"invalid causal JSON payload"}});
                    return json_api_response(StatusCode::BAD_REQUEST, &err, entitlement, &[], false);
                }
            };
            let mut g = crate::causal_ontology::CausalGraph::default();
            let mut topology_source = "request_payload";
            let subscription_id = parsed
                .get("subscription_id")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            if let Some(edges) = parsed.get("edges").and_then(serde_json::Value::as_array) {
                if edges.len() > 512 {
                    let err = serde_json::json!({"error":{"status":400,"message":"causal graph exceeds 512 edge limit"}});
                    return json_api_response(StatusCode::BAD_REQUEST, &err, entitlement, &[], false);
                }
                for e in edges {
                    let from = e.get("from").and_then(serde_json::Value::as_str).unwrap_or("");
                    let to = e.get("to").and_then(serde_json::Value::as_str).unwrap_or("");
                    let weight = e.get("weight").and_then(serde_json::Value::as_f64).unwrap_or(1.0);
                    if !weight.is_finite() || from.len() > 128 || to.len() > 128 {
                        let err = serde_json::json!({"error":{"status":400,"message":"invalid causal edge weight or node name"}});
                        return json_api_response(StatusCode::BAD_REQUEST, &err, entitlement, &[], false);
                    }
                    let inh: Vec<&str> = e
                        .get("unless")
                        .and_then(serde_json::Value::as_array)
                        .map(|a| a.iter().filter_map(serde_json::Value::as_str).take(16).collect())
                        .unwrap_or_default();
                    if !from.is_empty() && !to.is_empty() {
                        g.add_edge(from, to, weight, &inh);
                    }
                }
            }
            if g.edges.is_empty() {
                if let Some(sub_id) = subscription_id {
                    let as_of = parsed
                        .get("as_of")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or(&now_iso);
                    let effective = parsed
                        .get("effective")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or(as_of);
                    if let Some(db_edges) = state
                        .infra
                        .query_bitemporal_causal_topology(sub_id, as_of, effective, &now_iso)
                        .await
                    {
                        if db_edges.is_empty() {
                            let err = serde_json::json!({
                                "error": {
                                    "status": 422,
                                    "code": "empty_bitemporal_topology",
                                    "message": "no bitemporal ontology topology edges found for subscription at cutoff"
                                }
                            });
                            return json_api_response(StatusCode::UNPROCESSABLE_ENTITY, &err, entitlement, &[], false);
                        }
                        topology_source = "postgres_bitemporal_topology";
                        for (from, to, weight, inh) in db_edges.into_iter().take(512) {
                            let inh_refs: Vec<&str> = inh.iter().map(String::as_str).collect();
                            g.add_edge(&from, &to, weight, &inh_refs);
                        }
                    } else {
                        let err = serde_json::json!({
                            "error": {
                                "status": 422,
                                "code": "empty_bitemporal_topology",
                                "message": "bitemporal ontology topology store unavailable for subscription"
                            }
                        });
                        return json_api_response(StatusCode::UNPROCESSABLE_ENTITY, &err, entitlement, &[], false);
                    }
                }
            }
            let evidence_grades = match subscription_id {
                Some(sub_id) => state.infra.query_causal_edge_evidence(sub_id, &now_iso).await,
                None => Vec::new(),
            };
            const MAX_CAUSAL_NODES: usize = 256;
            if g.nodes.len() > MAX_CAUSAL_NODES {
                let err = serde_json::json!({"error":{"status":400,"message":"causal graph exceeds 256 node limit"}});
                return json_api_response(StatusCode::BAD_REQUEST, &err, entitlement, &[], false);
            }
            let target = parsed.get("treatment").or_else(|| parsed.get("target")).and_then(serde_json::Value::as_str).unwrap_or("x");
            let outcome = parsed.get("outcome").and_then(serde_json::Value::as_str).unwrap_or("y");
            let do_val = parsed.get("do_value").and_then(serde_json::Value::as_f64).unwrap_or(0.0);
            if !do_val.is_finite() {
                let err = serde_json::json!({"error":{"status":400,"message":"do_value must be finite"}});
                return json_api_response(StatusCode::BAD_REQUEST, &err, entitlement, &[], false);
            }
            let mut obs: BTreeMap<String, f64> = BTreeMap::new();
            if let Some(obj) = parsed.get("observed").and_then(serde_json::Value::as_object) {
                if obj.len() > MAX_CAUSAL_NODES {
                    let err = serde_json::json!({"error":{"status":400,"message":"observed map exceeds 256 entries"}});
                    return json_api_response(StatusCode::BAD_REQUEST, &err, entitlement, &[], false);
                }
                for (k, v) in obj {
                    if let Some(f) = v.as_f64() {
                        if !f.is_finite() {
                            let err = serde_json::json!({"error":{"status":400,"message":"observed values must be finite"}});
                            return json_api_response(StatusCode::BAD_REQUEST, &err, entitlement, &[], false);
                        }
                        obs.insert(k.clone(), f);
                    }
                }
            }
            let mut inhibitors: BTreeMap<String, Option<bool>> = BTreeMap::new();
            if let Some(obj) = parsed.get("inhibitors").and_then(serde_json::Value::as_object) {
                if obj.len() > MAX_CAUSAL_NODES {
                    let err = serde_json::json!({"error":{"status":400,"message":"inhibitors map exceeds 256 entries"}});
                    return json_api_response(StatusCode::BAD_REQUEST, &err, entitlement, &[], false);
                }
                for (k, v) in obj {
                    inhibitors.insert(k.clone(), v.as_bool());
                }
            }
            state.causal_inferences_total.fetch_add(1, Ordering::Relaxed);
            if norm_path.ends_with("/counterfactual") {
                let wants_persist = parsed
                    .get("persist_evidence")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false);
                if wants_persist {
                    let can_persist_evidence = identity
                        .principal
                        .roles
                        .contains(&OperatorRole::Contributor)
                        || identity.principal.roles.contains(&OperatorRole::Approver)
                        || identity.principal.roles.contains(&OperatorRole::Owner);
                    if !can_persist_evidence {
                        let err = serde_json::json!({
                            "error": {
                                "status": 403,
                                "code": "persist_evidence_forbidden",
                                "message": "persist_evidence requires Contributor, Approver, or Owner role"
                            }
                        });
                        return json_api_response(StatusCode::FORBIDDEN, &err, entitlement, &[], false);
                    }
                }
                let backdoor_set = g.find_backdoor_adjustment_set(target, outcome);
                let backdoor_observed = backdoor_set.iter().all(|n| obs.contains_key(n));
                match g.evaluate_counterfactual(&obs, target, do_val, outcome, &inhibitors) {
                    Ok(cf) => {
                        let confounder_controlled = backdoor_observed && cf.uncertain_edges == 0;
                        // The model computes this outcome. Nobody observed it, so it is no experiment.
                        let persisted_grade = "association_only";
                        let mut persisted = false;
                        if wants_persist {
                            if let Some(sub_id) = subscription_id {
                                let graph_digest = canonical_causal_graph_digest(&g);
                                let rec = fdai_adapter_postgres::temporal_causal_pg::CausalEdgeEvidenceRecord {
                                    subscription_id: sub_id.to_string(),
                                    cause_concept: cf.treatment.clone(),
                                    relation_type: String::from("causes"),
                                    effect_concept: cf.outcome.clone(),
                                    evidence_grade: String::from(persisted_grade),
                                    optimal_lag_seconds: 0,
                                    granger_r2_gain: 0.0,
                                    confounder_controlled,
                                    counterfactual_verified: false,
                                    evidence_cutoff_iso: now_iso.clone(),
                                    graph_digest,
                                };
                                persisted = state.infra.persist_causal_edge_evidence(&rec, &now_iso).await;
                            }
                        }
                        let body = serde_json::json!({
                            "rung": 3,
                            "topology_source": topology_source,
                            "evidence_grades": evidence_grades,
                            "evidence_persisted": persisted,
                            "evidence_grade_cap": persisted_grade,
                            "backdoor_adjustment_set": backdoor_set,
                            "confounder_controlled": confounder_controlled,
                            "treatment": cf.treatment,
                            "outcome": cf.outcome,
                            "factual_outcome": cf.factual_outcome,
                            "counterfactual_outcome": cf.counterfactual_outcome,
                            "individual_treatment_effect": cf.individual_treatment_effect,
                            "severed_incoming_edges": cf.severed_incoming_edges,
                            "uncertain_edges": cf.uncertain_edges,
                            "abducted_exogenous": cf.abducted_exogenous
                        });
                        json_api_response(StatusCode::OK, &body, entitlement, &[], false)
                    }
                    Err(e) => {
                        let err = serde_json::json!({"error":{"status":422,"message":e}});
                        json_api_response(StatusCode::UNPROCESSABLE_ENTITY, &err, entitlement, &[], false)
                    }
                }
            } else {
                match g.do_intervention(target, do_val, Some(outcome), &obs, &inhibitors) {
                    Ok(rec) => {
                        let body = serde_json::json!({
                            "rung": 2,
                            "topology_source": topology_source,
                            "evidence_grades": evidence_grades,
                            "target": rec.target,
                            "do_value": rec.do_value,
                            "severed_incoming_edges": rec.severed_incoming_edges,
                            "backdoor_adjustment_set": rec.backdoor_adjustment_set,
                            "inhibited_edges": rec.inhibited_edges,
                            "uncertain_edges": rec.uncertain_edges,
                            "post_intervention_values": rec.post_intervention_values
                        });
                        json_api_response(StatusCode::OK, &body, entitlement, &[], false)
                    }
                    Err(e) => {
                        let err = serde_json::json!({"error":{"status":422,"message":e}});
                        json_api_response(StatusCode::UNPROCESSABLE_ENTITY, &err, entitlement, &[], false)
                    }
                }
            }
        }
        ("GET", "/live/stream" | "/incidents/stream" | "/access-grants/stream" | "/agents/stream" | "/ontology/instances/stream") => {
            let mut initial_events: Vec<Event> = Vec::new();
            let mut emit_source_keepalive = false;
            match norm_path {
                "/live/stream" => {
                    emit_source_keepalive = true;
                    let hello = serde_json::json!({"event": "hello", "ts": now_iso});
                    let src = serde_json::json!({"status": "ready", "source": "runtime-observed", "ts": now_iso});
                    let act = serde_json::json!({"type": "live.activity-status", "status": "ready", "reason": null, "ts": now_iso});
                    initial_events.push(Event::default().event("hello").data(hello.to_string()));
                    initial_events.push(Event::default().event("source").data(src.to_string()));
                    initial_events.push(Event::default().event("activity-status-snapshot").data(act.to_string()));
                    for st_ev in state.infra.query_recent_live_stages(12, &now_iso).await {
                        initial_events.push(
                            Event::default()
                                .id(st_ev.seq.to_string())
                                .event(st_ev.event_type)
                                .data(st_ev.payload_json),
                        );
                    }
                }
                "/incidents/stream" => {
                    let inc_items = state.infra.query_incident_attention_items(&now_iso).await;
                    let snap = serde_json::json!({"event": "incident_attention.snapshot", "ts": now_iso, "incidents": inc_items});
                    initial_events.push(Event::default().event("snapshot").data(snap.to_string()));
                }
                "/access-grants/stream" => {
                    let snap = serde_json::json!({"event": "access_grant.snapshot", "ts": now_iso, "requests": []});
                    initial_events.push(Event::default().event("snapshot").data(snap.to_string()));
                }
                _ => {
                    let hb = serde_json::json!({
                        "service": state.cfg.service_id,
                        "observed_at": now_iso,
                        "principal": identity.principal.subject_id
                    });
                    initial_events.push(Event::default().event("heartbeat").data(hb.to_string()));
                }
            }
            if query_str.contains("once=1") {
                build_single_shot_sse_response(Arc::clone(&state.active_sse_leases), initial_events, entitlement)
            } else {
                let rx = state.store.subscribe_events();
                build_live_broadcast_sse_response(
                    Arc::clone(&state.active_sse_leases),
                    initial_events,
                    emit_source_keepalive,
                    rx,
                    entitlement,
                )
            }
        }
        ("GET", "/system/data-sources") => {
            let durable = state.store.is_durable_disk_backed();
            let body = state.infra.status_snapshot(&now_iso, durable).await;
            json_api_response(StatusCode::OK, &body, entitlement, &[], head_only)
        }
        ("GET", "/kpi") => {
            let body = match state.infra.query_kpi(&now_iso).await {
                Some(live) => live,
                // An unreadable ledger is not an empty one.
                None if state.infra.pg_configured() => {
                    let err = serde_json::json!({
                        "reason": "audit_ledger_unavailable",
                        "measurement_status": "not-measured",
                        "execution_authority": false,
                    });
                    return json_api_response(StatusCode::SERVICE_UNAVAILABLE, &err, entitlement, &[], head_only);
                }
                None => state.store.kpi_snapshot().await,
            };
            json_api_response(StatusCode::OK, &body, entitlement, &[], head_only)
        }
        ("GET", "/audit") => {
            let body = match state.infra.query_audit(&query_str, &now_iso).await {
                Some(live) => live,
                // An unreadable ledger is not an empty one.
                None if state.infra.pg_configured() => {
                    let err = serde_json::json!({
                        "reason": "audit_ledger_unavailable",
                        "measurement_status": "not-measured",
                        "execution_authority": false,
                    });
                    return json_api_response(StatusCode::SERVICE_UNAVAILABLE, &err, entitlement, &[], head_only);
                }
                None => state.store.audit_snapshot(&now_iso).await,
            };
            json_api_response(StatusCode::OK, &body, entitlement, &[], head_only)
        }
        ("GET", "/incidents") => {
            match state.infra.query_incidents(&query_str, &now_iso).await {
                Some(body) => json_api_response(StatusCode::OK, &body, entitlement, &[], head_only),
                None => read_unavailable("incident_projection_unavailable", entitlement, head_only),
            }
        }
        ("GET", "/hil-queue") => match state.infra.query_hil_queue(query_str, now_iso).await {
            Some(body) => json_api_response(StatusCode::OK, &body, entitlement, &[], head_only),
            None => read_unavailable("approval_queue_unavailable", entitlement, head_only),
        },
        ("GET", "/browser-evidence") => {
            match state.infra.query_browser_evidence(query_str, now_iso).await {
                Some(body) if body["items"].as_array().is_some_and(|items| !items.is_empty()) => {
                    json_api_response(StatusCode::OK, &body, entitlement, &[], head_only)
                }
                // No service captures pages yet. An empty list would read as "checked, none found".
                Some(_) => {
                    let body = serde_json::json!({
                        "error": {"status": 404, "message": "Optional source unavailable."},
                        "detail": "Optional source unavailable.",
                        "reason": "browser_evidence_not_collected",
                        "measurement_status": "not-measured",
                        "execution_authority": false,
                    });
                    json_api_response(StatusCode::NOT_FOUND, &body, entitlement, &[], head_only)
                }
                None => read_unavailable("browser_evidence_unavailable", entitlement, head_only),
            }
        }
        ("GET", "/agents/activity") => {
            match state.infra.query_agent_activity(query_str, now_iso).await {
                Some(body) => json_api_response(StatusCode::OK, &body, entitlement, &[], head_only),
                None => read_unavailable("agent_activity_unavailable", entitlement, head_only),
            }
        }
        ("GET", "/routes") => {
            let body = serde_json::json!({
                "service": state.cfg.service_id,
                "runtime": "axum-0.8",
                "auth_mode": state.authenticator.mode_label(),
                "registered_paths": state.compat_router.routes.len(),
                "method_bindings": state.compat_router.total_method_bindings()
            });
            json_api_response(StatusCode::OK, &body, entitlement, &[], head_only)
        }
        ("PATCH", p) if p.starts_with("/rules/") && p.ends_with("/activation") => {
            let rule_id = p
                .trim_start_matches("/rules/")
                .trim_end_matches("/activation")
                .trim();
            let valid_id = !rule_id.is_empty()
                && rule_id.len() <= 160
                && rule_id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'));
            if !valid_id {
                let err = serde_json::json!({
                    "error": {"status": 400, "code": "invalid_rule_id", "message": "rule_id must contain 1..160 safe identifier characters"}
                });
                return json_api_response(StatusCode::BAD_REQUEST, &err, entitlement, &[], false);
            }
            let raw_bytes = match to_bytes(req.into_body(), MAX_INTERVENTION_BODY_BYTES).await {
                Ok(b) => b,
                Err(_) => {
                    let err = serde_json::json!({"error":{"status":413,"message":"rule activation body exceeds 16 KiB limit"}});
                    return json_api_response(StatusCode::PAYLOAD_TOO_LARGE, &err, entitlement, &[], false);
                }
            };
            let parsed: serde_json::Value = match serde_json::from_slice::<serde_json::Value>(&raw_bytes) {
                Ok(v) if v.is_object() => v,
                _ => {
                    let err = serde_json::json!({"error":{"status":400,"message":"rule activation body must be a JSON object"}});
                    return json_api_response(StatusCode::BAD_REQUEST, &err, entitlement, &[], false);
                }
            };
            let Some(enabled) = parsed.get("enabled").and_then(serde_json::Value::as_bool) else {
                let err = serde_json::json!({"error":{"status":400,"code":"missing_enabled","message":"boolean field 'enabled' is required"}});
                return json_api_response(StatusCode::BAD_REQUEST, &err, entitlement, &[], false);
            };
            let mode = parsed.get("mode").and_then(serde_json::Value::as_str);
            let reason = parsed
                .get("reason")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            let requested_severity = parsed
                .get("severity")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("medium");

            let db_severity = state.infra.lookup_rule_severity(rule_id, &now_iso).await;
            let effective_severity = db_severity.as_deref().unwrap_or(requested_severity);

            if is_mandatory_rule_severity(effective_severity) && !enabled {
                let err = serde_json::json!({
                    "error": {
                        "status": 409,
                        "code": "mandatory_severity_cannot_be_disabled",
                        "message": "Critical and High severity rules are mandatory active and cannot be disabled."
                    },
                    "rule_id": rule_id,
                    "severity": effective_severity,
                    "mandatory_active": true,
                    "can_deactivate": false
                });
                return json_api_response(StatusCode::CONFLICT, &err, entitlement, &[], false);
            }

            let update = RuleActivationUpdate {
                rule_id,
                enabled,
                mode,
                severity: effective_severity,
                actor_subject_id: &identity.principal.subject_id,
                reason,
                now_iso: &now_iso,
            };
            let pg_persisted = match RuntimeStateStore::rule_activation_record(update) {
                Ok(record) => state.infra.persist_rule_activations(&[record], &now_iso).await,
                Err(_) => false,
            };
            if state.infra.pg_configured() && !pg_persisted {
                return rule_activation_not_saved(entitlement);
            }
            match state.store.set_rule_activation(update).await {
                Ok(record) => {
                    let persisted = pg_persisted || state.store.is_durable_disk_backed();
                    let body = serde_json::json!({
                        "status": if persisted { "applied" } else { "in_memory_only" },
                        "persisted": persisted,
                        "pg_persisted": pg_persisted,
                        "activation": record,
                        "activation_policy": {
                            "mandatory_severities": ["critical", "high"],
                            "critical_high_cannot_be_disabled": true
                        }
                    });
                    json_api_response(StatusCode::OK, &body, entitlement, &[], false)
                }
                Err(code) => {
                    let err = serde_json::json!({
                        "error": {
                            "status": 409,
                            "code": code,
                            "message": "Critical and High severity rules are mandatory active and cannot be disabled."
                        }
                    });
                    json_api_response(StatusCode::CONFLICT, &err, entitlement, &[], false)
                }
            }
        }
        ("POST", "/rules/activation/enforce-mandatory") => {
            let mandatory_rules = state.infra.list_mandatory_severity_rules(&now_iso).await;
            let saved = state.infra.load_pg_rule_activations(&now_iso).await;
            let missing: Vec<_> = mandatory_rules
                .iter()
                .filter(|(id, _)| !saved.get(id).is_some_and(|r| r.enabled && r.mandatory_active))
                .filter_map(|(rule_id, severity)| {
                    RuntimeStateStore::rule_activation_record(RuleActivationUpdate {
                        rule_id,
                        enabled: true,
                        mode: None,
                        severity,
                        actor_subject_id: &identity.principal.subject_id,
                        reason: "Mandatory activation enforced for Critical/High rule",
                        now_iso: &now_iso,
                    })
                    .ok()
                })
                .collect();
            let pg_persisted = state.infra.persist_rule_activations(&missing, &now_iso).await;
            if state.infra.pg_configured() && !pg_persisted {
                return rule_activation_not_saved(entitlement);
            }
            let kept = state
                .store
                .enforce_mandatory_rules(&mandatory_rules, &identity.principal.subject_id, &now_iso)
                .await;
            let enforced_count = if pg_persisted { missing.len() } else { kept };
            let persisted = pg_persisted || state.store.is_durable_disk_backed();
            let body = serde_json::json!({
                "status": if persisted { "applied" } else { "in_memory_only" },
                "persisted": persisted,
                "mandatory_rule_count": mandatory_rules.len(),
                "enforced_count": enforced_count,
                "pg_persisted": pg_persisted,
                "activation_policy": {
                    "mandatory_severities": ["critical", "high"],
                    "critical_high_cannot_be_disabled": true
                }
            });
            json_api_response(StatusCode::OK, &body, entitlement, &[], false)
        }
        ("PUT", "/runtime/settings") => {
            let raw_bytes = match to_bytes(req.into_body(), MAX_INTERVENTION_BODY_BYTES).await {
                Ok(b) => b,
                Err(_) => {
                    let err = serde_json::json!({"error":{"status":413,"message":"runtime settings body exceeds 16 KiB limit"}});
                    return json_api_response(StatusCode::PAYLOAD_TOO_LARGE, &err, entitlement, &[], false);
                }
            };
            let parsed: serde_json::Value = match serde_json::from_slice::<serde_json::Value>(&raw_bytes) {
                Ok(v) if v.is_object() => v,
                _ => {
                    let err = serde_json::json!({"error":{"status":400,"message":"runtime settings body must be a JSON object"}});
                    return json_api_response(StatusCode::BAD_REQUEST, &err, entitlement, &[], false);
                }
            };
            let expected_rev = parsed.get("revision").and_then(serde_json::Value::as_u64);
            let mut changes = BTreeMap::new();
            if let Some(obj) = parsed.get("changes").and_then(serde_json::Value::as_object) {
                for (k, v) in obj {
                    changes.insert(k.clone(), v.clone());
                }
            }
            match state
                .store
                .update_runtime_settings(expected_rev, changes, &identity.principal.subject_id, &now_iso)
                .await
            {
                Ok(updated) => {
                    let rev_str = updated.revision.to_string();
                    let body = build_runtime_settings_json(
                        &updated,
                        &identity,
                        state.store.is_durable_disk_backed(),
                    );
                    json_api_response(
                        StatusCode::OK,
                        &body,
                        entitlement,
                        &[("x-fdai-revision", &rev_str)],
                        false,
                    )
                }
                Err(cur_rev) => {
                    let err = serde_json::json!({
                        "error": {"status": 409, "message": format!("stale runtime settings revision (current={cur_rev})")}
                    });
                    json_api_response(StatusCode::CONFLICT, &err, entitlement, &[], false)
                }
            }
        }
        ("POST", p) if p.starts_with("/incidents/") && p.ends_with("/interventions") => {
            let idem = headers
                .get("idempotency-key")
                .and_then(|v| v.to_str().ok())
                .map(str::trim)
                .unwrap_or("");
            if idem.is_empty() || idem.len() > 256 {
                let err = serde_json::json!({"error":{"status":400,"message":"Idempotency-Key MUST contain 1 to 256 characters"}});
                return json_api_response(StatusCode::BAD_REQUEST, &err, entitlement, &[], false);
            }
            let raw_bytes = match to_bytes(req.into_body(), MAX_INTERVENTION_BODY_BYTES).await {
                Ok(b) => b,
                Err(_) => {
                    let err = serde_json::json!({"error":{"status":413,"message":"incident intervention body is too large"}});
                    return json_api_response(StatusCode::PAYLOAD_TOO_LARGE, &err, entitlement, &[], false);
                }
            };
            let parsed: serde_json::Value = match serde_json::from_slice::<serde_json::Value>(&raw_bytes) {
                Ok(v) if v.is_object() => v,
                _ => {
                    let err = serde_json::json!({"error":{"status":400,"message":"invalid incident intervention request"}});
                    return json_api_response(StatusCode::BAD_REQUEST, &err, entitlement, &[], false);
                }
            };
            let corr = crate::live_infra::url_decode_param(
                p.trim_start_matches("/incidents/")
                    .trim_end_matches("/interventions")
                    .trim_matches('/'),
            );
            let corr = corr.as_str();
            if let Some(body_corr) = parsed.get("correlation_id").and_then(serde_json::Value::as_str) {
                if body_corr != corr {
                    let err = serde_json::json!({"error":{"status":400,"message":"incident correlation does not match the route"}});
                    return json_api_response(StatusCode::BAD_REQUEST, &err, entitlement, &[], false);
                }
            }
            let action_kind = parsed
                .get("action_kind")
                .or_else(|| parsed.get("action"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("incident.intervene");
            let required_floor = intervention_role_floor(
                action_kind,
                parsed.get("required_role").and_then(serde_json::Value::as_str),
            );
            if let Err(err) = OperatorAuthenticator::enforce_min_rank(&identity, required_floor) {
                return auth_error_response(&err);
            }
            let actor = &identity.principal.subject_id;
            let recorded = match Intervention::from_body(corr, actor, idem, &parsed) {
                Ok(intervention) => state.infra.record_intervention(&intervention).await,
                Err(error) => Err(error),
            };
            let refuse = |status: StatusCode, code: &str, message: &str| {
                let body = serde_json::json!({
                    "error": {"status": status.as_u16(), "code": code, "message": message},
                    "reason": code,
                    "recorded": false,
                });
                json_api_response(status, &body, entitlement, &[], false)
            };
            match recorded {
                Ok(InterventionOutcome::Recorded(receipt)) => {
                    state.store.publish_live_event("incident.intervention.queued", receipt.to_string());
                    json_api_response(StatusCode::ACCEPTED, &receipt, entitlement, &[], false)
                }
                Ok(InterventionOutcome::Replayed(receipt)) => {
                    json_api_response(StatusCode::ACCEPTED, &receipt, entitlement, &[], false)
                }
                Ok(InterventionOutcome::Conflict) => refuse(
                    StatusCode::CONFLICT,
                    "idempotency_conflict",
                    "Idempotency-Key conflict: request payload differs from original submission",
                ),
                Ok(InterventionOutcome::UnknownIncident) => refuse(
                    StatusCode::NOT_FOUND,
                    "incident_not_found",
                    "No recorded incident has this correlation id. Nothing was recorded.",
                ),
                Err(InterventionError::Invalid(code)) => {
                    refuse(StatusCode::BAD_REQUEST, code, "invalid incident intervention request")
                }
                Err(InterventionError::Unsupported) => refuse(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "unsupported_intervention_action",
                    "Nothing acts on this kind of intervention. Nothing was recorded.",
                ),
                Err(InterventionError::Storage(_)) => refuse(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "intervention_store_unavailable",
                    "The intervention could not be stored. Try again with the same Idempotency-Key.",
                ),
            }
        }
        ("GET", path_key) => {
            handle_fallback_get_projection(
                path_key,
                &query_str,
                &state,
                &identity,
                entitlement,
                &now_iso,
                head_only,
            )
            .await
        }
        _ => {
            handle_fallback_mutation(
                req,
                eff_method,
                norm_path,
                &state,
                &identity,
                entitlement,
                head_only,
            )
            .await
        }
    }
}

fn rule_activation_not_saved(entitlement: Option<&str>) -> Response {
    let err = serde_json::json!({"error": {
        "status": 503,
        "code": "rule_activation_not_saved",
        "message": "The database did not save the change, so the rule stays as it was."
    }});
    json_api_response(StatusCode::SERVICE_UNAVAILABLE, &err, entitlement, &[], false)
}
