// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `shield_http_handlers` of `subscription_shield_gateway`.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

#[allow(unused_imports)]
use super::*;

pub(super) async fn handle_catalog(
    State(state): State<SubscriptionShieldGatewayState>,
    headers: HeaderMap,
) -> Response {
    if let Err((status, msg)) = state.verify_operator_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    let mut parsed: Value = fdai_http_runtime::serde_json::from_str(EMBEDDED_ATTACK_PATH_CATALOG_JSON)
        .unwrap_or_else(|_| json!({ "error": "catalog_parse_failed" }));
    if let Value::Object(ref mut map) = parsed {
        map.insert(
            String::from("threat_signature_catalog"),
            fdai_domain_core::subscription_security_shield::threat_catalog_summary_json(),
        );
    }
    json_no_store(StatusCode::OK, parsed)
}

pub(super) async fn handle_evaluate(
    State(state): State<SubscriptionShieldGatewayState>,
    headers: HeaderMap,
    Json(snapshot): Json<SubscriptionSecuritySnapshot>,
) -> Response {
    if let Err((status, msg)) = state.verify_operator_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    let sub_id = snapshot.subscription_id.clone();
    match evaluate_and_record(&state, snapshot, None) {
        Ok(resp) => {
            state.persist_checkpoint_if_configured();
            let _ = super::dynamic_rules_routes::sync_assessment_to_operator_if_configured(
                &state,
                &resp.assessment,
            )
            .await;
            if let Some(ref ont_sum) = resp.ontology_causal_hot {
                let hot_rep = state
                    .ledger
                    .read()
                    .ok()
                    .and_then(|g| g.hot_causal_reports.get(&sub_id).cloned());
                let _ = super::ontology_causal_hot_bridge::sync_ontology_hot_to_operator_if_configured(
                    &state,
                    &sub_id,
                    ont_sum,
                    hot_rep.as_ref(),
                )
                .await;
            }
            json_no_store(StatusCode::OK, json!(resp))
        }
        Err(msg) => json_no_store(StatusCode::BAD_REQUEST, json!({ "error": msg })),
    }
}

pub(super) async fn handle_project_azure(
    State(state): State<SubscriptionShieldGatewayState>,
    headers: HeaderMap,
    Json(bundle): Json<AzureSubscriptionTelemetryBundle>,
) -> Response {
    if let Err((status, msg)) = state.verify_operator_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    if bundle.resources.len() > MAX_BUNDLE_RESOURCES
        || bundle.role_bindings.len() > MAX_BUNDLE_RESOURCES
        || bundle.nsg_exposures.len() > MAX_BUNDLE_RESOURCES
        || bundle.activity_signals.len() > MAX_BUNDLE_RESOURCES
    {
        return json_no_store(
            StatusCode::BAD_REQUEST,
            json!({ "error": "telemetry bundle exceeds maximum bounded item cap" }),
        );
    }
    let snap = project_azure_inventory_to_snapshot(&bundle);
    let sub_id = snap.subscription_id.clone();
    match evaluate_and_record(&state, snap, bundle.available_channels.as_deref()) {
        Ok(resp) => {
            state.persist_checkpoint_if_configured();
            let _ = super::dynamic_rules_routes::sync_assessment_to_operator_if_configured(
                &state,
                &resp.assessment,
            )
            .await;
            if let Some(ref ont_sum) = resp.ontology_causal_hot {
                let hot_rep = state
                    .ledger
                    .read()
                    .ok()
                    .and_then(|g| g.hot_causal_reports.get(&sub_id).cloned());
                let _ = super::ontology_causal_hot_bridge::sync_ontology_hot_to_operator_if_configured(
                    &state,
                    &sub_id,
                    ont_sum,
                    hot_rep.as_ref(),
                )
                .await;
            }
            json_no_store(StatusCode::OK, json!(resp))
        }
        Err(msg) => json_no_store(StatusCode::BAD_REQUEST, json!({ "error": msg })),
    }
}

pub(super) async fn handle_get_assessment(
    State(state): State<SubscriptionShieldGatewayState>,
    headers: HeaderMap,
    Path(subscription_id): Path<String>,
) -> Response {
    if let Err((status, msg)) = state.verify_operator_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    if !is_valid_subscription_id(&subscription_id) {
        return json_no_store(StatusCode::BAD_REQUEST, json!({ "error": "invalid subscription_id" }));
    }
    let Ok(guard) = state.ledger.read() else {
        return json_no_store(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "ledger lock poisoned" }),
        );
    };
    match guard.assessments.get(&subscription_id) {
        Some(assessment) => {
            let receipts: Vec<&NotificationDispatchReceipt> = guard
                .receipts
                .iter()
                .filter(|r| r.subscription_id == subscription_id)
                .collect();
            let coverage = guard.multi_surface_coverages.get(&subscription_id);
            let ontology_causal_hot = guard.ontology_causal_hot_summaries.get(&subscription_id);
            json_no_store(
                StatusCode::OK,
                json!({
                    "measurement_status": "measured",
                    "assessment": assessment,
                    "dispatch_receipts": receipts,
                    "multi_surface_coverage": coverage,
                    "ontology_causal_hot": ontology_causal_hot,
                }),
            )
        }
        None => json_no_store(
            StatusCode::OK,
            json!({
                "measurement_status": "not-measured",
                "subscription_id": subscription_id,
                "reason": "no subscription security snapshot evaluated yet",
            }),
        ),
    }
}

pub(super) async fn handle_summary(
    State(state): State<SubscriptionShieldGatewayState>,
    headers: HeaderMap,
) -> Response {
    if let Err((status, msg)) = state.verify_operator_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    let Ok(guard) = state.ledger.read() else {
        return json_no_store(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "ledger lock poisoned" }),
        );
    };
    let active_threats = guard
        .assessments
        .values()
        .filter(|a| a.posture_grade == "ACTIVE_THREAT")
        .count();
    let total_paths: usize = guard
        .assessments
        .values()
        .map(|a| a.attack_paths.len())
        .sum();
    let hil_escalated: usize = guard
        .receipts
        .iter()
        .filter(|r| r.hil_escalated)
        .count();
    let multi_surface_observed = guard.multi_surface_coverages.len();
    let complete_multi_surface = guard
        .multi_surface_coverages
        .values()
        .filter(|c| c.complete_coverage)
        .count();
    let subs_with_blind_spots = guard
        .multi_surface_coverages
        .values()
        .filter(|c| !c.blind_spots.is_empty())
        .count();
    let total_blind_spots: usize = guard
        .multi_surface_coverages
        .values()
        .map(|c| c.blind_spots.len())
        .sum();
    let ontology_hot_observed = guard.ontology_causal_hot_summaries.len();
    let hot_ignited_subs = guard
        .ontology_causal_hot_summaries
        .values()
        .filter(|s| s.hot_awareness_ignited)
        .count();
    let total_distilled_entities: usize = guard
        .ontology_causal_hot_summaries
        .values()
        .map(|s| s.entities_count)
        .sum();
    json_no_store(
        StatusCode::OK,
        json!({
            "measurement_status": if guard.assessments.is_empty() { "not-measured" } else { "measured" },
            "tracked_subscriptions": guard.assessments.len(),
            "active_threat_subscriptions": active_threats,
            "total_attack_paths": total_paths,
            "total_dispatch_receipts": guard.receipts.len(),
            "hil_escalated_receipts": hil_escalated,
            "multi_surface_observed_subscriptions": multi_surface_observed,
            "complete_multi_surface_subscriptions": complete_multi_surface,
            "subscriptions_with_blind_spots": subs_with_blind_spots,
            "blind_spot_count": total_blind_spots,
            "ontology_hot_observed_subscriptions": ontology_hot_observed,
            "hot_ignited_subscriptions": hot_ignited_subs,
            "total_distilled_ontology_entities": total_distilled_entities,
            "autonomy_mode": SHADOW_AUTONOMY_MODE,
            "requires_hil_approval": true,
        }),
    )
}

pub(super) async fn handle_collect_live(
    State(state): State<SubscriptionShieldGatewayState>,
    headers: HeaderMap,
    Path(subscription_id): Path<String>,
) -> Response {
    if let Err((status, msg)) = state.verify_operator_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    if !is_valid_subscription_id(&subscription_id) {
        return json_no_store(StatusCode::BAD_REQUEST, json!({ "error": "invalid subscription_id" }));
    }
    match crate::subscription_shield_collector::collect_subscription_telemetry_live_with_receipt(
        &subscription_id,
        None,
        false,
    )
    .await
    {
        Ok((bundle, multi_surface_receipt)) => {
            let snap = project_azure_inventory_to_snapshot(&bundle);
            let resp = match evaluate_and_record(&state, snap.clone(), None) {
                Ok(r) => r,
                Err(msg) => {
                    return json_no_store(StatusCode::BAD_REQUEST, json!({ "error": msg }));
                }
            };
            let now_ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
            let (mut cal, mut neg, mut next_tid, live_probes_allowed) = match state.ledger.write() {
                Ok(mut g) => {
                    let allowed = g.check_and_stamp_live_probe_cooldown(&subscription_id, now_ms);
                    let start_tid = g.reserve_hot_ticket_block(4);
                    (
                        g.hot_calibration.clone(),
                        g.hot_negative_ledger.clone(),
                        start_tid,
                        allowed,
                    )
                }
                Err(_) => {
                    return json_no_store(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        json!({ "error": "shield ledger lock poisoned" }),
                    );
                }
            };
            let watched = state.observer_window().await;
            let cycle_req =
                crate::azure_hot_causal_agent_orchestrator::AutonomousHotCausalCycleRequest {
                    snapshot: snap,
                    guard_states: BTreeMap::new(),
                    telemetry_pairs: Vec::new(),
                    seed_probe_outcomes: Vec::new(),
                    observer_elapsed_seconds: watched.elapsed_secs,
                    observer_covered_seconds: watched.covered_secs,
                    observer_poll_interval_seconds: watched.poll_secs,
                    observer_has_error: watched.has_error,
                    observer_lineage_valid: watched.lineage_valid,
                    historical_residuals: Vec::new(),
                    execute_live_probes: live_probes_allowed,
                    arm_base_override: None,
                    allow_loopback_arm: false,
                    operator_base_url: std::env::var("FDAI_OPERATOR_URL").ok(),
                    operator_sync_token: state.operator_control_token.as_ref().clone(),
                    replay_backtest: None,
                };
            let cycle = crate::azure_hot_causal_agent_orchestrator::run_autonomous_hot_causal_protection_cycle(
                cycle_req,
                &mut cal,
                &mut neg,
                &mut next_tid,
            )
            .await;
            if !cycle.invariants_hold() {
                return json_no_store(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "error": "autonomous_cycle_constitutional_invariant_violation" }),
                );
            }
            if let Ok(mut guard) = state.ledger.write() {
                guard.merge_hot_cycle_ledger_monotonic(cal, neg, next_tid);
                guard.persist_hot_cycle_report_bounded(
                    &subscription_id,
                    cycle.final_report.clone(),
                    None,
                );
                if let Some(ref cand) = cycle.synthesized_candidate {
                    if guard.candidates.len() < MAX_CANDIDATE_RULES
                        || guard.candidates.contains_key(&cand.candidate_id)
                    {
                        guard
                            .candidates
                            .insert(cand.candidate_id.clone(), cand.clone());
                    }
                }
            }
            models_and_ledger::record_multi_surface_coverage(
                &state,
                &subscription_id,
                multi_surface_receipt.clone(),
            );
            state.persist_checkpoint_if_configured();
            let _ = super::dynamic_rules_routes::sync_assessment_to_operator_if_configured(
                &state,
                &resp.assessment,
            )
            .await;
            let operator_sync_pushed =
                super::dynamic_rules_routes::sync_multi_surface_coverage_to_operator_if_configured(
                    &state,
                    &subscription_id,
                    &multi_surface_receipt,
                )
                .await;
            let ontology_hot_synced = if let Some(ref ont_sum) = resp.ontology_causal_hot {
                super::ontology_causal_hot_bridge::sync_ontology_hot_to_operator_if_configured(
                    &state,
                    &subscription_id,
                    ont_sum,
                    Some(&cycle.final_report),
                )
                .await
            } else {
                false
            };
            json_no_store(
                StatusCode::OK,
                json!({
                    "shield": resp,
                    "hot_causal_cycle": cycle,
                    "multi_surface_coverage": multi_surface_receipt,
                    "operator_sync_pushed": operator_sync_pushed,
                    "ontology_hot_synced": ontology_hot_synced,
                }),
            )
        }
        Err(err) => json_no_store(
            StatusCode::BAD_GATEWAY,
            json!({
                "measurement_status": "not-measured",
                "error": err,
            }),
        ),
    }
}

#[derive(Clone, Debug, serde::Deserialize)]
pub(super) struct AutonomousCycleHttpRequest {
    pub snapshot: SubscriptionSecuritySnapshot,
    #[serde(default)]
    pub guard_states: BTreeMap<String, Option<bool>>,
    #[serde(default)]
    pub telemetry_pairs: Vec<WireCausalPairInput>,
    #[serde(default)]
    pub seed_probe_outcomes: Vec<AzureReadOnlyProbeOutcomeContract>,
    #[serde(default)]
    pub execute_live_probes: bool,
    #[serde(default)]
    pub replay_backtest:
        Option<crate::azure_hot_causal_agent_orchestrator::AutonomousReplayBacktestInput>,
}

/// Fail-closed input validator for `/hot-causal/autonomous-cycle` (`AZHC-W2-08`).
pub(super) fn validate_autonomous_cycle_request(
    req: &AutonomousCycleHttpRequest,
) -> Result<(), (StatusCode, &'static str)> {
    if !is_valid_subscription_id(&req.snapshot.subscription_id) {
        return Err((StatusCode::BAD_REQUEST, "invalid subscription_id"));
    }
    if req.snapshot.nodes.len() > MAX_BUNDLE_RESOURCES
        || req.guard_states.len() > 1_024
        || req.telemetry_pairs.len() > 24
        || req.seed_probe_outcomes.len() > MAX_PROBE_OUTCOMES_PER_SUBSCRIPTION
    {
        return Err((
            StatusCode::PAYLOAD_TOO_LARGE,
            "autonomous cycle payload exceeds bounded limits",
        ));
    }
    for key in req.guard_states.keys() {
        if key.trim().is_empty() || key.len() > 160 {
            return Err((StatusCode::BAD_REQUEST, "invalid guard_states key"));
        }
    }
    for pair in &req.telemetry_pairs {
        if pair.max_skew_ms <= 0
            || pair.cause_series.points.len() > 512
            || pair.effect_series.points.len() > 512
            || pair.confounders.len() > 8
        {
            return Err((
                StatusCode::BAD_REQUEST,
                "invalid telemetry_pairs bounds or max_skew_ms",
            ));
        }
        let all_finite = pair
            .cause_series
            .points
            .iter()
            .chain(pair.effect_series.points.iter())
            .chain(pair.confounders.iter().flat_map(|c| c.points.iter()))
            .all(|p| p.value.is_finite());
        if !all_finite {
            return Err((
                StatusCode::BAD_REQUEST,
                "non-finite telemetry value rejected",
            ));
        }
    }
    for probe in &req.seed_probe_outcomes {
        if probe.detail.len() > 512 || probe.target_resource_id.len() > 512 {
            return Err((StatusCode::BAD_REQUEST, "seed_probe_outcomes field too long"));
        }
    }
    if let Some(ref bt) = req.replay_backtest {
        let ep = bt.episode_id.trim();
        if ep.is_empty()
            || ep.len() > 128
            || ep.contains("..")
            || !ep
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        {
            return Err((StatusCode::BAD_REQUEST, "invalid replay_backtest episode_id"));
        }
    }
    Ok(())
}

pub(super) async fn handle_hot_causal_autonomous_cycle(
    State(state): State<SubscriptionShieldGatewayState>,
    headers: HeaderMap,
    Json(req): Json<AutonomousCycleHttpRequest>,
) -> Response {
    if let Err((status, msg)) = state.verify_operator_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    if let Err((status, msg)) = validate_autonomous_cycle_request(&req) {
        return json_no_store(status, json!({ "error": msg }));
    }
    let pairs: Vec<AzureSecurityCausalPairInput> = req
        .telemetry_pairs
        .into_iter()
        .take(24)
        .map(|p| AzureSecurityCausalPairInput {
            cause_series: p.cause_series.into_domain(),
            effect_series: p.effect_series.into_domain(),
            confounders: p
                .confounders
                .into_iter()
                .take(8)
                .map(WireMetricTimeSeries::into_domain)
                .collect(),
            target_resource_id: p.target_resource_id,
            max_skew_ms: p.max_skew_ms.max(1_000),
            max_lag: p.max_lag.clamp(1, 6),
        })
        .collect();
    let sub_id = req.snapshot.subscription_id.clone();
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
    let (mut cal, mut neg, mut next_tid) = match state.ledger.write() {
        Ok(mut g) => {
            if req.execute_live_probes && !g.check_and_stamp_live_probe_cooldown(&sub_id, now_ms) {
                return json_no_store(
                    StatusCode::TOO_MANY_REQUESTS,
                    json!({
                        "error": "live_probe_cooldown_active",
                        "min_cooldown_ms": MIN_LIVE_PROBE_COOLDOWN_MS
                    }),
                );
            }
            let start_tid = g.reserve_hot_ticket_block(4);
            (
                g.hot_calibration.clone(),
                g.hot_negative_ledger.clone(),
                start_tid,
            )
        }
        Err(_) => {
            return json_no_store(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "error": "shield ledger lock poisoned" }),
            );
        }
    };
    let watched = state.observer_window().await;
    let cycle_req = crate::azure_hot_causal_agent_orchestrator::AutonomousHotCausalCycleRequest {
        snapshot: req.snapshot.clone(),
        guard_states: req.guard_states,
        telemetry_pairs: pairs,
        seed_probe_outcomes: req.seed_probe_outcomes,
        observer_elapsed_seconds: watched.elapsed_secs,
        observer_covered_seconds: watched.covered_secs,
        observer_poll_interval_seconds: watched.poll_secs,
        observer_has_error: watched.has_error,
        observer_lineage_valid: watched.lineage_valid,
        historical_residuals: Vec::new(),
        execute_live_probes: req.execute_live_probes,
        arm_base_override: None,
        allow_loopback_arm: false,
        operator_base_url: std::env::var("FDAI_OPERATOR_URL").ok(),
        operator_sync_token: state.operator_control_token.as_ref().clone(),
        replay_backtest: req.replay_backtest,
    };
    let cycle = crate::azure_hot_causal_agent_orchestrator::run_autonomous_hot_causal_protection_cycle(
        cycle_req,
        &mut cal,
        &mut neg,
        &mut next_tid,
    )
    .await;
    if !cycle.invariants_hold() {
        return json_no_store(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "autonomous_cycle_constitutional_invariant_violation" }),
        );
    }
    if let Ok(mut guard) = state.ledger.write() {
        guard.merge_hot_cycle_ledger_monotonic(cal, neg, next_tid);
        guard.persist_hot_cycle_report_bounded(
            &sub_id,
            cycle.final_report.clone(),
            Some(req.snapshot),
        );
        if let Some(ref cand) = cycle.synthesized_candidate {
            if guard.candidates.len() < MAX_CANDIDATE_RULES
                || guard.candidates.contains_key(&cand.candidate_id)
            {
                guard
                    .candidates
                    .insert(cand.candidate_id.clone(), cand.clone());
            }
        }
    }
    json_no_store(StatusCode::OK, json!(cycle))
}

#[derive(Clone, Debug, serde::Deserialize)]
pub(super) struct AdversarialEvalHttpRequest {
    pub subscription_id: String,
    #[serde(default)]
    pub external_findings:
        Vec<fdai_contracts::azure_resource_hot_causal::ExternalAdversarialFindingInput>,
}

/// Closed-Loop Purple Team evaluation endpoint (`ADV-EVAL-10`):
/// executes the Pure-Rust 6-tool-family adversarial & chaos suite (Garak, PyRIT, evil-mcp,
/// DeepTeam Compliance, Stratus Azure Cloud, Chaos Mesh/Azure Chaos) and ingests external
/// CI/CD findings (Promptfoo/PyRIT/Garak/Stratus/PentestGPT) to feed bypassed patterns into
/// Shadow `Norns -> Mimir -> Var` candidate synthesis (`execution_authority = false`).
pub(super) async fn handle_hot_causal_adversarial_eval(
    State(state): State<SubscriptionShieldGatewayState>,
    headers: HeaderMap,
    Json(req): Json<AdversarialEvalHttpRequest>,
) -> Response {
    if let Err((status, msg)) = state.verify_operator_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    if !is_valid_subscription_id(&req.subscription_id) {
        return json_no_store(
            StatusCode::BAD_REQUEST,
            json!({ "error": "invalid subscription_id" }),
        );
    }
    if req.external_findings.len() > 128 {
        return json_no_store(
            StatusCode::PAYLOAD_TOO_LARGE,
            json!({ "error": "external_findings exceeds 128 bound" }),
        );
    }
    if req.external_findings.iter().any(|f| {
        f.case_id.len() > 128 || f.target_resource_id.len() > 512 || f.detail.len() > 1024
    }) {
        return json_no_store(
            StatusCode::BAD_REQUEST,
            json!({ "error": "external_finding_field_too_long" }),
        );
    }
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
    let (report, research_proof_suite) =
        fdai_domain_core::azure_resource_hot_causal_shield::run_adversarial_tool_suite_matrix_with_research_proofs(
            &req.subscription_id,
            now_ms,
            &req.external_findings,
        );
    if !report.invariants_hold() || !research_proof_suite.all_invariants_hold {
        return json_no_store(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "adversarial_eval_constitutional_invariant_violation" }),
        );
    }
    let mut synthesized_ids: Vec<String> = Vec::new();
    if let Ok(mut guard) = state.ledger.write() {
        for f in req.external_findings.iter().filter(|x| x.bypassed_defense).take(4) {
            let safe_ep: String = f
                .case_id
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
                .take(64)
                .collect();
            if safe_ep.is_empty() {
                continue;
            }
            let cand = crate::ai_mcp_and_rule_evolution::synthesize_unknown_vuln_rule_candidate(
                &safe_ep,
                &["adversarial_eval", "purple_team_feedback"],
                &req.subscription_id,
                12,
                0,
                200,
            );
            if let Ok(rec) = crate::ai_mcp_and_rule_evolution::register_candidate_for_governance_workbench(
                &cand,
                &safe_ep,
                &req.subscription_id,
                now_ms.max(1),
            ) {
                if guard.candidates.len() < MAX_CANDIDATE_RULES
                    || guard.candidates.contains_key(&rec.candidate_id)
                {
                    synthesized_ids.push(rec.candidate_id.clone());
                    guard.candidates.insert(rec.candidate_id.clone(), rec);
                }
            }
        }
    }
    json_no_store(
        StatusCode::OK,
        json!({
            "evaluation": report,
            "research_proof_suite": {
                "total_checks": research_proof_suite.total_checks,
                "passed_checks": research_proof_suite.passed_checks,
                "fail_closed_verified": research_proof_suite.fail_closed_verified,
                "all_invariants_hold": research_proof_suite.all_invariants_hold,
                "passed_all": research_proof_suite.passed_all(),
            },
            "candidates_synthesized": synthesized_ids,
            "autonomy_mode": SHADOW_AUTONOMY_MODE,
            "requires_hil_approval": true
        }),
    )
}

#[derive(serde::Deserialize)]
pub(super) struct McpAuditRequest {
    pub(super) tool_name: String,
    pub(super) description: String,
    pub(super) json_schema: String,
    pub(super) previous_approved_sha256: Option<String>,
    pub(super) oauth_auth_url: Option<String>,
}

#[derive(Clone, Debug, serde::Deserialize)]
pub(super) struct TaintTurnInput {
    #[serde(default)]
    pub(super) untrusted_external: bool,
    pub(super) text: String,
}

#[derive(serde::Deserialize)]
pub(super) struct TaintCheckRequest {
    #[serde(default)]
    pub(super) untrusted_external: bool,
    #[serde(default)]
    pub(super) input_text: String,
    #[serde(default)]
    pub(super) candidate_output: String,
    #[serde(default)]
    pub(super) turns: Vec<TaintTurnInput>,
    #[serde(default)]
    pub(super) subscription_id: Option<String>,
    #[serde(default)]
    pub(super) actor_id: Option<String>,
    #[serde(default)]
    pub(super) accessed_sensitive_resource: Option<String>,
}

#[derive(Clone, Debug, serde::Deserialize)]
pub(super) struct MultiSurfaceIngestRequest {
    pub(super) subscription_id: String,
    #[serde(default)]
    pub(super) observed_at_ms: Option<i64>,
    #[serde(default)]
    pub(super) l7_waf_logs: Option<Value>,
    #[serde(default)]
    pub(super) entra_graph_logs: Option<Value>,
    #[serde(default)]
    pub(super) entra_signin_csv: Option<String>,
    #[serde(default)]
    pub(super) m365_audit_csv: Option<String>,
    #[serde(default)]
    pub(super) defender_xdr_alerts: Option<Value>,
    #[serde(default)]
    pub(super) dataplane_pii_logs: Option<Value>,
    #[serde(default)]
    pub(super) ddos_logs: Option<Value>,
    #[serde(default)]
    pub(super) l7_flood_aggregates: Option<Value>,
    #[serde(default)]
    pub(super) k8s_audit_logs: Option<Value>,
    #[serde(default)]
    pub(super) ai_agent_logs: Option<Value>,
    #[serde(default)]
    pub(super) available_channels: Option<Vec<String>>,
}

fn extract_subscription_id_from_single_event(ev: &Value) -> Option<String> {
    if let Some(sub) = ev
        .pointer("/data/subscriptionId")
        .or_else(|| ev.get("subscriptionId"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| is_valid_subscription_id(s))
    {
        return Some(sub.to_string());
    }
    if let Some(subj) = ev.get("subject").and_then(Value::as_str) {
        let lower = subj.to_ascii_lowercase();
        if let Some(pos) = lower.find("/subscriptions/") {
            let rest = &subj[pos + "/subscriptions/".len()..];
            let sub = rest.split('/').next().unwrap_or("").trim();
            if is_valid_subscription_id(sub) {
                return Some(sub.to_string());
            }
        }
    }
    None
}

pub(super) async fn handle_eventgrid_delta(
    State(state): State<SubscriptionShieldGatewayState>,
    headers: HeaderMap,
    Json(events): Json<Value>,
) -> Response {
    if let Err((status, msg)) = state.verify_operator_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));

    // Group EventGrid batch items per subscription so multi-subscription webhooks evaluate
    // EVERY subscription against its own hydrated topology/exemptions instead of conflating
    // all events into the first subscription.
    let items: Vec<Value> = if let Some(arr) = events.as_array() {
        arr.clone()
    } else {
        vec![events.clone()]
    };
    let mut events_by_sub: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let mut unattributed_events: Vec<Value> = Vec::new();
    for ev in items {
        if let Some(sub_id) = extract_subscription_id_from_single_event(&ev) {
            events_by_sub.entry(sub_id).or_default().push(ev);
        } else {
            unattributed_events.push(ev);
        }
    }

    let mut all_signals: Vec<SecurityActivitySignal> = Vec::new();
    let mut evaluated_subscriptions: Vec<String> = Vec::new();
    let mut alerts_generated = 0_usize;
    let mut invariant_violations_count = 0_usize;
    let mut any_evaluated = false;

    for (sub_id, sub_events) in events_by_sub {
        let sub_val = Value::Array(sub_events);
        let sub_sigs = crate::subscription_shield_collector::parse_eventgrid_delta(&sub_val, now_ms);
        if sub_sigs.is_empty() {
            continue;
        }
        all_signals.extend(sub_sigs.iter().cloned());
        let bounded_sigs: Vec<SecurityActivitySignal> =
            sub_sigs.into_iter().take(MAX_BUNDLE_RESOURCES).collect();
        let (snap, _hydrated) = models_and_ledger::hydrate_delta_snapshot_from_ledger(
            &state,
            &sub_id,
            now_ms,
            bounded_sigs,
        );
        if let Ok(resp) = evaluate_and_record(&state, snap, None) {
            any_evaluated = true;
            let _ = super::dynamic_rules_routes::sync_assessment_to_operator_if_configured(
                &state,
                &resp.assessment,
            )
            .await;
            if let Some(ref ont_sum) = resp.ontology_causal_hot {
                let hot_rep = state
                    .ledger
                    .read()
                    .ok()
                    .and_then(|g| g.hot_causal_reports.get(&sub_id).cloned());
                let _ = super::ontology_causal_hot_bridge::sync_ontology_hot_to_operator_if_configured(
                    &state,
                    &sub_id,
                    ont_sum,
                    hot_rep.as_ref(),
                )
                .await;
            }
            evaluated_subscriptions.push(sub_id);
            alerts_generated = alerts_generated.saturating_add(resp.assessment.notifications.len());
            invariant_violations_count =
                invariant_violations_count.saturating_add(resp.invariant_violations_count);
        }
    }
    if !unattributed_events.is_empty() {
        let extra = crate::subscription_shield_collector::parse_eventgrid_delta(
            &Value::Array(unattributed_events),
            now_ms,
        );
        all_signals.extend(extra);
    }
    if any_evaluated {
        state.persist_checkpoint_if_configured();
    }
    let evaluated_subscription = evaluated_subscriptions.first().cloned();

    json_no_store(
        StatusCode::OK,
        json!({
            "signals_detected": all_signals.len(),
            "signals": all_signals,
            "evaluated_subscription": evaluated_subscription,
            "evaluated_subscriptions": evaluated_subscriptions,
            "alerts_generated": alerts_generated,
            "invariant_violations_count": invariant_violations_count,
            "autonomy_mode": SHADOW_AUTONOMY_MODE,
        }),
    )
}

pub(super) async fn handle_ingest_multi_surface(
    State(state): State<SubscriptionShieldGatewayState>,
    headers: HeaderMap,
    Json(req): Json<MultiSurfaceIngestRequest>,
) -> Response {
    if let Err((status, msg)) = state.verify_operator_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    if !is_valid_subscription_id(&req.subscription_id) {
        return json_no_store(
            StatusCode::BAD_REQUEST,
            json!({ "error": "invalid subscription_id" }),
        );
    }
    let now_ms = req.observed_at_ms.filter(|&t| t > 0).unwrap_or_else(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
    });
    use crate::subscription_shield_collector::{
        MultiSurfaceCollectReceipt, SurfaceObservationStatus,
    };
    let mut signals = Vec::new();
    let mut surfaces_ingested: Vec<&'static str> = Vec::new();
    let mut blind_spots: Vec<String> = Vec::new();
    let l7_st = if let Some(ref l7) = req.l7_waf_logs {
        surfaces_ingested.push("l7_waf_and_app_http");
        signals.extend(
            crate::subscription_shield_collector::parse_l7_web_and_waf_logs(l7, now_ms),
        );
        SurfaceObservationStatus::Observed
    } else {
        blind_spots.push(String::from("l7_waf_and_app_http:SkippedUnconfigured"));
        SurfaceObservationStatus::SkippedUnconfigured
    };
    let entra_st = if req.entra_graph_logs.is_some()
        || req.entra_signin_csv.is_some()
        || req.m365_audit_csv.is_some()
    {
        surfaces_ingested.push("entra_and_graph");
        if let Some(ref entra) = req.entra_graph_logs {
            signals.extend(
                crate::subscription_shield_collector::parse_entra_and_graph_agentic_logs(
                    entra, now_ms,
                ),
            );
        }
        if let Some(ref csv_text) = req.entra_signin_csv {
            signals.extend(
                crate::subscription_shield_collector::parse_entra_signin_csv_logs(csv_text, now_ms),
            );
        }
        if let Some(ref ual_csv) = req.m365_audit_csv {
            signals.extend(
                crate::subscription_shield_collector::parse_m365_audit_csv_logs(ual_csv, now_ms),
            );
        }
        SurfaceObservationStatus::Observed
    } else {
        blind_spots.push(String::from("entra_and_graph:SkippedUnconfigured"));
        SurfaceObservationStatus::SkippedUnconfigured
    };
    let xdr_st = if let Some(ref xdr) = req.defender_xdr_alerts {
        surfaces_ingested.push("defender_xdr_edr_identity");
        signals.extend(
            crate::subscription_shield_collector::parse_defender_xdr_and_edr_alerts(xdr, now_ms),
        );
        SurfaceObservationStatus::Observed
    } else {
        blind_spots.push(String::from("defender_xdr_edr_identity:SkippedUnconfigured"));
        SurfaceObservationStatus::SkippedUnconfigured
    };
    let dp_st = if let Some(ref dp) = req.dataplane_pii_logs {
        surfaces_ingested.push("dataplane_pii_audit");
        signals.extend(
            crate::subscription_shield_collector::extract_dataplane_pii_harvest_signals(dp, now_ms),
        );
        SurfaceObservationStatus::Observed
    } else {
        blind_spots.push(String::from("dataplane_pii_audit:SkippedUnconfigured"));
        SurfaceObservationStatus::SkippedUnconfigured
    };
    let ddos_st = if req.ddos_logs.is_some() || req.l7_flood_aggregates.is_some() {
        surfaces_ingested.push("ddos_l3_l4_and_l7_flood");
        if let Some(ref ddos) = req.ddos_logs {
            signals.extend(
                crate::subscription_shield_collector::parse_azure_ddos_protection_logs(
                    ddos, now_ms,
                ),
            );
        }
        if let Some(ref flood) = req.l7_flood_aggregates {
            signals.extend(
                crate::subscription_shield_collector::parse_l7_http_flood_aggregates(
                    flood, now_ms,
                ),
            );
        }
        SurfaceObservationStatus::Observed
    } else {
        blind_spots.push(String::from("ddos_l3_l4_and_l7_flood:SkippedUnconfigured"));
        SurfaceObservationStatus::SkippedUnconfigured
    };
    if let Some(ref k8s) = req.k8s_audit_logs {
        surfaces_ingested.push("k8s_and_supply_chain");
        signals.extend(
            crate::subscription_shield_collector::parse_k8s_and_supply_chain_logs(k8s, now_ms),
        );
    }
    if let Some(ref ai) = req.ai_agent_logs {
        surfaces_ingested.push("ai_llm_and_mcp");
        signals.extend(
            crate::subscription_shield_collector::parse_ai_llm_and_mcp_logs(ai, now_ms),
        );
    }
    signals.truncate(MAX_BUNDLE_RESOURCES);
    let signals_collected = signals.len();
    let coverage_receipt = MultiSurfaceCollectReceipt {
        entra_graph_status: entra_st,
        entra_la_status: entra_st,
        l7_waf_status: l7_st,
        ddos_status: ddos_st,
        defender_xdr_status: xdr_st,
        dataplane_pii_status: dp_st,
        discovered_workspaces: Vec::new(),
        signals_collected,
        blind_spots: blind_spots.clone(),
        complete_coverage: blind_spots.is_empty(),
    };
    let (snap, inventory_hydrated) = models_and_ledger::hydrate_delta_snapshot_from_ledger(
        &state,
        &req.subscription_id,
        now_ms,
        signals,
    );
    match evaluate_and_record(&state, snap, req.available_channels.as_deref()) {
        Ok(resp) => {
            models_and_ledger::record_multi_surface_coverage(
                &state,
                &req.subscription_id,
                coverage_receipt.clone(),
            );
            state.persist_checkpoint_if_configured();
            let _ = super::dynamic_rules_routes::sync_assessment_to_operator_if_configured(
                &state,
                &resp.assessment,
            )
            .await;
            let operator_sync_pushed =
                super::dynamic_rules_routes::sync_multi_surface_coverage_to_operator_if_configured(
                    &state,
                    &req.subscription_id,
                    &coverage_receipt,
                )
                .await;
            let hot_report_clone = state
                .ledger
                .read()
                .ok()
                .and_then(|g| g.hot_causal_reports.get(&req.subscription_id).cloned());
            let ontology_hot_synced = if let Some(ref ont_sum) = resp.ontology_causal_hot {
                super::ontology_causal_hot_bridge::sync_ontology_hot_to_operator_if_configured(
                    &state,
                    &req.subscription_id,
                    ont_sum,
                    hot_report_clone.as_ref(),
                )
                .await
            } else {
                false
            };
            let mut val = json!(resp);
            if let Some(obj) = val.as_object_mut() {
                obj.insert(
                    String::from("multi_surface_coverage"),
                    json!({
                        "surfaces_ingested": surfaces_ingested,
                        "blind_spots": blind_spots,
                        "complete_coverage": blind_spots.is_empty(),
                        "inventory_hydrated": inventory_hydrated,
                        "operator_sync_pushed": operator_sync_pushed,
                        "ontology_hot_synced": ontology_hot_synced,
                    }),
                );
            }
            json_no_store(StatusCode::OK, val)
        }
        Err(msg) => json_no_store(StatusCode::BAD_REQUEST, json!({ "error": msg })),
    }
}

pub(super) const MAX_TAINT_TEXT_BYTES: usize = 65_536;
pub(super) const MAX_TAINT_TURNS: usize = 32;

pub(super) async fn handle_mcp_audit(
    State(state): State<SubscriptionShieldGatewayState>,
    headers: HeaderMap,
    Json(req): Json<McpAuditRequest>,
) -> Response {
    if let Err((status, msg)) = state.verify_operator_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    if req.tool_name.len() > 512
        || req.description.len() > MAX_TAINT_TEXT_BYTES
        || req.json_schema.len() > MAX_TAINT_TEXT_BYTES
    {
        return json_no_store(
            StatusCode::PAYLOAD_TOO_LARGE,
            json!({ "error": "mcp_audit_payload_too_large" }),
        );
    }
    let v = crate::ai_mcp_and_rule_evolution::mcp_tool_pin_sha256(
        &req.tool_name,
        &req.description,
        &req.json_schema,
        req.previous_approved_sha256.as_deref(),
        req.oauth_auth_url.as_deref(),
    );
    let canonical_hits = fdai_domain_core::subscription_security_shield::evaluate_threat_text(
        fdai_domain_core::subscription_security_shield::ThreatSurface::AiLlmMcp,
        &format!("{} {} {}", req.tool_name, req.description, req.json_schema),
    );
    let canonical_rule_ids: Vec<&'static str> = canonical_hits.iter().map(|m| m.rule.id).collect();
    let approval_invalidated = v.approval_invalidated || !canonical_rule_ids.is_empty();
    json_no_store(
        StatusCode::OK,
        json!({
            "tool_name": v.tool_name,
            "pinned_sha256": v.pinned_sha256,
            "rug_pull_detected": v.rug_pull_detected,
            "approval_invalidated": approval_invalidated,
            "poisoning_indicators": v.poisoning_indicators,
            "canonical_threat_rules": canonical_rule_ids,
            "oauth_url_safe": v.oauth_url_safe,
        }),
    )
}

#[cfg(test)]
mod multi_surface_fusion_tests {
    use super::*;

    #[tokio::test]
    async fn delta_and_multi_surface_ingestion_preserve_inventory_attack_paths_and_report_coverage() {
        let state = SubscriptionShieldGatewayState::new(Some(String::from("tok-fusion")));
        let sub_id = "00000000-0000-0000-0000-000000000303";
        let now = 1_760_000_000_000_i64;

        let mut inv_snap = SubscriptionSecuritySnapshot::new(sub_id, now);
        inv_snap.nodes.push(SecurityNode {
            node_id: String::from("kv-crown-01"),
            kind: SecurityNodeKind::KeyVault,
            resource_type: String::from("microsoft.keyvault/vaults"),
            resource_group: String::from("rg-prod"),
            name: String::from("kv-crown-01"),
            is_internet_exposed: true,
            is_azure_cloud_exposed: false,
            is_crown_jewel: true,
            is_evidence_store: false,
            public_network_access_enabled: true,
            local_auth_enabled: true,
            purge_protection_enabled: false,
            resource_lock_can_not_delete: false,
            worm_locked: false,
            trusted_launch_enabled: false,
            defender_enabled: true,
            azure_policy_guardrail_enabled: true,
            daily_log_quota_capped: false,
            location: String::from("eastus"),
            sku_tier: String::from("standard"),
            estimated_hourly_cost_cents: 0,
            tenant_id: String::from("00000000-0000-0000-0000-000000000000"),
            tags: BTreeMap::new(),
        });
        let base_resp = evaluate_and_record(&state, inv_snap, None).expect("seed inventory");
        assert!(base_resp.invariant_violations_count >= 1);

        let l7 = json!({
            "value": [{
                "TimeGenerated": "2026-12-08T05:20:00.000Z",
                "clientIp": "198.51.100.88",
                "userAgent": "artex-enrich/1.0",
                "requestUri": "/.well-known/canary",
                "statusCode": 200,
                "resourceId": "app-01"
            }]
        });
        let sigs = crate::subscription_shield_collector::parse_l7_web_and_waf_logs(&l7, now + 10_000);
        let (hydrated_snap, was_hydrated) = models_and_ledger::hydrate_delta_snapshot_from_ledger(
            &state,
            sub_id,
            now + 10_000,
            sigs,
        );
        assert!(was_hydrated, "inventory topology must hydrate into delta snapshot");
        assert_eq!(hydrated_snap.nodes.len(), 1);
        assert_eq!(hydrated_snap.nodes[0].node_id, "kv-crown-01");

        let fused_resp = evaluate_and_record(&state, hydrated_snap, None).expect("fused eval");
        assert!(
            fused_resp.invariant_violations_count >= 1,
            "INV-01 inventory violation must remain intact after delta ingestion"
        );
        assert!(
            fused_resp
                .assessment
                .notifications
                .iter()
                .any(|n| n.should_deliver_now
                    && (n.title_en.to_ascii_lowercase().contains("canary")
                        || n.body_en.to_ascii_lowercase().contains("canary")
                        || n.body_en.to_ascii_lowercase().contains("honeytoken"))),
            "Canary deception touch must fire alongside preserved inventory"
        );

        // 3. Record coverage receipt and verify GET /summary & GET /assessments/{id} expose blind spots
        let receipt = crate::subscription_shield_collector::MultiSurfaceCollectReceipt {
            entra_graph_status: crate::subscription_shield_collector::SurfaceObservationStatus::Observed,
            entra_la_status: crate::subscription_shield_collector::SurfaceObservationStatus::SkippedUnconfigured,
            l7_waf_status: crate::subscription_shield_collector::SurfaceObservationStatus::Observed,
            ddos_status: crate::subscription_shield_collector::SurfaceObservationStatus::Observed,
            defender_xdr_status: crate::subscription_shield_collector::SurfaceObservationStatus::SkippedUnconfigured,
            dataplane_pii_status: crate::subscription_shield_collector::SurfaceObservationStatus::Observed,
            discovered_workspaces: Vec::new(),
            signals_collected: 1,
            blind_spots: vec![
                String::from("entra_and_graph_log_analytics:SkippedUnconfigured"),
                String::from("defender_xdr_edr_identity:SkippedUnconfigured"),
            ],
            complete_coverage: false,
        };
        models_and_ledger::record_multi_surface_coverage(&state, sub_id, receipt);

        let mut hdrs = HeaderMap::new();
        hdrs.insert(
            HEADER_OPERATOR_TOKEN,
            fdai_http_runtime::axum::http::HeaderValue::from_static("tok-fusion"),
        );
        let sum_resp = handle_summary(State(state.clone()), hdrs.clone()).await;
        let sum_bytes = fdai_http_runtime::http_body_util::BodyExt::collect(sum_resp.into_body())
            .await
            .expect("summary body")
            .to_bytes();
        let sum_json: Value = fdai_http_runtime::serde_json::from_slice(&sum_bytes).expect("summary json");
        assert_eq!(sum_json["multi_surface_observed_subscriptions"], json!(1));
        assert_eq!(sum_json["subscriptions_with_blind_spots"], json!(1));
        assert_eq!(sum_json["blind_spot_count"], json!(2));

        let ass_resp = handle_get_assessment(State(state), hdrs, Path(sub_id.to_string())).await;
        let ass_bytes = fdai_http_runtime::http_body_util::BodyExt::collect(ass_resp.into_body())
            .await
            .expect("assessment body")
            .to_bytes();
        let ass_json: Value = fdai_http_runtime::serde_json::from_slice(&ass_bytes).expect("assessment json");
        assert_eq!(ass_json["multi_surface_coverage"]["complete_coverage"], json!(false));
        assert_eq!(ass_json["multi_surface_coverage"]["blind_spots"].as_array().map(Vec::len), Some(2));
    }

    #[tokio::test]
    async fn eventgrid_batch_evaluates_multiple_subscriptions_and_syncs_assessments_to_operator() {
        let synced_subs: Arc<std::sync::Mutex<Vec<String>>> =
            Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = Arc::clone(&synced_subs);
        let op_app = Router::new().route(
            "/api/v1/operator/security/subscription-shield/sync",
            post(move |Json(body): Json<Value>| {
                let s = Arc::clone(&sink);
                async move {
                    if let Some(sub) = body.get("subscription_id").and_then(Value::as_str) {
                        if let Ok(mut g) = s.lock() {
                            g.push(sub.to_string());
                        }
                    }
                    Json(json!({ "status": "synced" }))
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind mock operator");
        let addr = listener.local_addr().expect("mock addr");
        let server = tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(listener, op_app).await;
        });

        let state = SubscriptionShieldGatewayState::new(Some(String::from("tok-multi-eg")))
            .with_operator_sync_base_url(format!("http://{addr}"));
        let now = 1_796_000_000_000_i64;
        for (sub_id, node_id) in [("sub-eg-alpha", "kv-alpha"), ("sub-eg-beta", "kv-beta")] {
            let mut inv = SubscriptionSecuritySnapshot::new(sub_id, now);
            inv.nodes.push(SecurityNode::hardened_default(
                node_id,
                SecurityNodeKind::KeyVault,
                "Microsoft.KeyVault/vaults",
                "rg-prod",
                node_id,
            ));
            evaluate_and_record(&state, inv, None).expect("seed sub");
        }

        let batch = json!([
            {
                "id": "eg-1",
                "eventType": "Microsoft.Resources.ResourceWriteSuccess",
                "subject": "/subscriptions/sub-eg-alpha/resourceGroups/rg-prod/providers/Microsoft.Authorization/roleAssignments/ra-1",
                "data": {
                    "subscriptionId": "sub-eg-alpha",
                    "operationName": "Microsoft.Authorization/roleAssignments/write",
                    "authorization": { "action": "Microsoft.Authorization/roleAssignments/write" },
                    "claims": { "http://schemas.xmlsoap.org/ws/2005/05/identity/claims/upn": "attacker-a@example.com" }
                }
            },
            {
                "id": "eg-2",
                "eventType": "Microsoft.Resources.ResourceDeleteSuccess",
                "subject": "/subscriptions/sub-eg-beta/resourceGroups/rg-prod/providers/Microsoft.KeyVault/vaults/kv-beta",
                "data": {
                    "subscriptionId": "sub-eg-beta",
                    "operationName": "Microsoft.KeyVault/vaults/delete",
                    "authorization": { "action": "Microsoft.KeyVault/vaults/delete" },
                    "claims": { "http://schemas.xmlsoap.org/ws/2005/05/identity/claims/upn": "attacker-b@example.com" }
                }
            }
        ]);

        let mut hdrs = HeaderMap::new();
        hdrs.insert(
            HEADER_OPERATOR_TOKEN,
            fdai_http_runtime::axum::http::HeaderValue::from_static("tok-multi-eg"),
        );
        let resp = handle_eventgrid_delta(State(state), hdrs, Json(batch)).await;
        server.abort();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = fdai_http_runtime::http_body_util::BodyExt::collect(resp.into_body())
            .await
            .expect("eg body")
            .to_bytes();
        let body: Value = fdai_http_runtime::serde_json::from_slice(&bytes).expect("eg json");
        let eval_subs: Vec<String> = body["evaluated_subscriptions"]
            .as_array()
            .expect("evaluated_subscriptions array")
            .iter()
            .filter_map(Value::as_str)
            .map(String::from)
            .collect();
        assert!(eval_subs.contains(&String::from("sub-eg-alpha")));
        assert!(eval_subs.contains(&String::from("sub-eg-beta")));

        let pushed = synced_subs.lock().expect("synced lock");
        assert!(pushed.contains(&String::from("sub-eg-alpha")));
        assert!(pushed.contains(&String::from("sub-eg-beta")));
    }
}
