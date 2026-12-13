//! Read-Only Operator Projection Gateway for Subscription-Wide Security Shield (`operator-service`).
//!
//! Serves Console (`console-inbox`, Governance Choke Point cards) and ChatOps (`Bragi`)
//! with strict read-only projection semantics and honest `not-measured` fallback whenever
//! no subscription assessment has been synced yet. Never claims execution authority.
#![deny(clippy::all)]

use fdai_contracts::azure_resource_hot_causal::AzureResourceHotCausalReportContract;
use fdai_contracts::subscription_security::{
    AttackPathSeverity, ChokePointRecommendation, SecurityAlertNotification,
    SubscriptionDefenseAssessment,
};
use fdai_domain_core::subscription_security_shield::SHADOW_AUTONOMY_MODE;
use fdai_http_runtime::axum::{
    extract::{DefaultBodyLimit, Path, State},
    http::{header, HeaderMap, StatusCode},
    response::Response,
    routing::{get, post},
    Json, Router,
};
use fdai_http_runtime::hub_security::constant_time_eq_str;
use fdai_http_runtime::serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};

pub const HEADER_OPERATOR_TOKEN: &str = "x-fdai-operator-token";
pub const MAX_PROJECTION_BODY_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_PROJECTED_SUBSCRIPTIONS: usize = 256;

#[derive(Default)]
struct ProjectionStore {
    assessments: BTreeMap<String, SubscriptionDefenseAssessment>,
    hot_causal_reports: BTreeMap<String, AzureResourceHotCausalReportContract>,
    multi_surface_coverages: BTreeMap<String, Value>,
    ontology_causal_hot_summaries: BTreeMap<String, Value>,
    threat_intel_dynamic_rules: Option<Value>,
}

#[derive(Clone, Default)]
pub struct SubscriptionShieldProjectionState {
    store: Arc<RwLock<ProjectionStore>>,
    sync_token: Arc<Option<String>>,
    slack_notifier: Option<crate::slack_bidirectional_gateway::SlackBidirectionalState>,
}

impl SubscriptionShieldProjectionState {
    #[must_use]
    pub fn from_env() -> Self {
        let token = std::env::var("FDAI_OPERATOR_CONTROL_TOKEN")
            .ok()
            .filter(|v| !v.trim().is_empty());
        Self::new(token)
    }

    #[must_use]
    pub fn new(sync_token: Option<String>) -> Self {
        Self {
            store: Arc::new(RwLock::new(ProjectionStore::default())),
            sync_token: Arc::new(sync_token),
            slack_notifier: None,
        }
    }

    #[must_use]
    pub fn with_slack_notifier(
        mut self,
        slack: crate::slack_bidirectional_gateway::SlackBidirectionalState,
    ) -> Self {
        self.slack_notifier = Some(slack);
        self
    }

    fn verify_sync_token(&self, headers: &HeaderMap) -> Result<(), (StatusCode, &'static str)> {
        let Some(expected) = self.sync_token.as_deref() else {
            return Err((
                StatusCode::SERVICE_UNAVAILABLE,
                "projection sync token not configured (fail-closed)",
            ));
        };
        let Some(provided) = headers
            .get(HEADER_OPERATOR_TOKEN)
            .and_then(|v| v.to_str().ok())
        else {
            return Err((StatusCode::UNAUTHORIZED, "missing sync token"));
        };
        if !constant_time_eq_str(provided, expected) {
            return Err((StatusCode::FORBIDDEN, "invalid sync token"));
        }
        Ok(())
    }

    /// Red-team hardened (`RT-SEC-02`): fail-closed authentication for read-only projection routes.
    /// Accepts either (a) constant-time matched `x-fdai-operator-token`, or (b) a real verified
    /// `Authorization: Bearer` identity validated by `OperatorAuthenticator` (Reader+).
    /// Arbitrary unverified Bearer strings are strictly rejected fail-closed.
    async fn verify_read_or_sync_auth(
        &self,
        headers: &HeaderMap,
    ) -> Result<(), (StatusCode, &'static str)> {
        if let Some(expected) = self.sync_token.as_deref() {
            if let Some(provided) = headers
                .get(HEADER_OPERATOR_TOKEN)
                .and_then(|v| v.to_str().ok())
            {
                if constant_time_eq_str(provided, expected) {
                    return Ok(());
                }
                return Err((StatusCode::FORBIDDEN, "invalid operator control token"));
            }
        }
        if let Some(auth_hdr) = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
        {
            let Ok(auth) = fdai_http_runtime::OperatorAuthenticator::from_env() else {
                return Err((
                    StatusCode::SERVICE_UNAVAILABLE,
                    "operator authenticator not configured (fail-closed)",
                ));
            };
            return match auth
                .require_any(Some(auth_hdr), fdai_http_runtime::READER_ROLES.as_slice())
                .await
            {
                Ok(_) => Ok(()),
                Err(fdai_http_runtime::AuthError::Unauthenticated(_)) => Err((
                    StatusCode::UNAUTHORIZED,
                    "invalid or unverified bearer authorization token",
                )),
                Err(fdai_http_runtime::AuthError::Forbidden(_)) => Err((
                    StatusCode::FORBIDDEN,
                    "insufficient role to read subscription security projections",
                )),
            };
        }
        if self.sync_token.is_some() {
            return Err((
                StatusCode::UNAUTHORIZED,
                "authentication required to read subscription security projections",
            ));
        }
        Err((
            StatusCode::SERVICE_UNAVAILABLE,
            "operator projection auth not configured (fail-closed)",
        ))
    }

    pub fn upsert_projection(
        &self,
        assessment: SubscriptionDefenseAssessment,
    ) -> Result<(), &'static str> {
        if !is_valid_sub_id(&assessment.subscription_id) {
            return Err("invalid subscription_id");
        }
        let Ok(mut guard) = self.store.write() else {
            return Err("projection store lock poisoned");
        };
        if guard.assessments.len() >= MAX_PROJECTED_SUBSCRIPTIONS
            && !guard.assessments.contains_key(&assessment.subscription_id)
        {
            if let Some(oldest) = guard.assessments.keys().next().cloned() {
                guard.assessments.remove(&oldest);
                guard.multi_surface_coverages.remove(&oldest);
                guard.ontology_causal_hot_summaries.remove(&oldest);
            }
        }
        guard
            .assessments
            .insert(assessment.subscription_id.clone(), assessment);
        Ok(())
    }

    pub fn upsert_multi_surface_coverage(
        &self,
        subscription_id: &str,
        coverage: Value,
    ) -> Result<(), &'static str> {
        if !is_valid_sub_id(subscription_id) {
            return Err("invalid subscription_id");
        }
        if !coverage.is_object() {
            return Err("multi_surface_coverage must be a JSON object");
        }
        let Ok(mut guard) = self.store.write() else {
            return Err("projection store lock poisoned");
        };
        if guard.multi_surface_coverages.len() >= MAX_PROJECTED_SUBSCRIPTIONS
            && !guard.multi_surface_coverages.contains_key(subscription_id)
        {
            if let Some(oldest) = guard.multi_surface_coverages.keys().next().cloned() {
                guard.multi_surface_coverages.remove(&oldest);
            }
        }
        guard
            .multi_surface_coverages
            .insert(subscription_id.to_string(), coverage);
        Ok(())
    }

    pub fn upsert_ontology_causal_hot(
        &self,
        subscription_id: &str,
        summary: Value,
    ) -> Result<(), &'static str> {
        if !is_valid_sub_id(subscription_id) {
            return Err("invalid subscription_id");
        }
        if !summary.is_object() {
            return Err("ontology_causal_hot must be a JSON object");
        }
        if summary.get("execution_authority").and_then(Value::as_bool) != Some(false)
            || summary
                .get("phenomenal_consciousness_proven")
                .and_then(Value::as_bool)
                != Some(false)
        {
            return Err("ontology_causal_hot constitutional invariants violated");
        }
        let Ok(mut guard) = self.store.write() else {
            return Err("projection store lock poisoned");
        };
        if guard.ontology_causal_hot_summaries.len() >= MAX_PROJECTED_SUBSCRIPTIONS
            && !guard
                .ontology_causal_hot_summaries
                .contains_key(subscription_id)
        {
            if let Some(oldest) = guard.ontology_causal_hot_summaries.keys().next().cloned() {
                guard.ontology_causal_hot_summaries.remove(&oldest);
            }
        }
        guard
            .ontology_causal_hot_summaries
            .insert(subscription_id.to_string(), summary);
        Ok(())
    }

    pub fn upsert_hot_causal_report(
        &self,
        report: AzureResourceHotCausalReportContract,
    ) -> Result<(), &'static str> {
        if !is_valid_sub_id(&report.subscription_id) {
            return Err("invalid subscription_id");
        }
        if !report.invariants_hold() {
            return Err("hot_causal_constitutional_invariants_violated");
        }
        let Ok(mut guard) = self.store.write() else {
            return Err("projection store lock poisoned");
        };
        if guard.hot_causal_reports.len() >= MAX_PROJECTED_SUBSCRIPTIONS
            && !guard.hot_causal_reports.contains_key(&report.subscription_id)
        {
            if let Some(oldest) = guard.hot_causal_reports.keys().next().cloned() {
                guard.hot_causal_reports.remove(&oldest);
            }
        }
        guard
            .hot_causal_reports
            .insert(report.subscription_id.clone(), report);
        Ok(())
    }
}

fn is_valid_sub_id(sub_id: &str) -> bool {
    !sub_id.is_empty()
        && sub_id.len() <= 128
        && !sub_id.contains("..")
        && sub_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

fn json_no_store(status: StatusCode, payload: Value) -> Response {
    fdai_http_runtime::json_no_store(status, payload)
}

async fn handle_sync(
    State(state): State<SubscriptionShieldProjectionState>,
    headers: HeaderMap,
    Json(assessment): Json<SubscriptionDefenseAssessment>,
) -> Response {
    if let Err((status, msg)) = state.verify_sync_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    let sub_id = assessment.subscription_id.clone();
    let alerts_snapshot = assessment.notifications.clone();
    match state.upsert_projection(assessment) {
        Ok(()) => {
            let (alerts_queued_for_slack, alerts_suppressed_or_unconfigured) = state
                .slack_notifier
                .as_ref()
                .map_or((0, alerts_snapshot.len()), |slack| {
                    slack.dispatch_security_alerts(&sub_id, &alerts_snapshot)
                });
            json_no_store(
                StatusCode::OK,
                json!({
                    "status": "synced",
                    "read_only_projection": true,
                    "autonomy_mode": SHADOW_AUTONOMY_MODE,
                    "alerts_queued_for_slack": alerts_queued_for_slack,
                    "alerts_suppressed_or_unconfigured": alerts_suppressed_or_unconfigured
                }),
            )
        }
        Err(msg) => json_no_store(StatusCode::BAD_REQUEST, json!({ "error": msg })),
    }
}

async fn handle_overview(
    State(state): State<SubscriptionShieldProjectionState>,
    headers: HeaderMap,
) -> Response {
    if let Err((status, msg)) = state.verify_read_or_sync_auth(&headers).await {
        return json_no_store(status, json!({ "error": msg }));
    }
    let Ok(guard) = state.store.read() else {
        return json_no_store(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "projection store lock poisoned" }),
        );
    };
    let ontology_hot_observed = guard.ontology_causal_hot_summaries.len();
    let hot_ignited_subs = guard
        .ontology_causal_hot_summaries
        .values()
        .filter(|s| s.get("hot_awareness_ignited").and_then(Value::as_bool).unwrap_or(false))
        .count();
    let total_distilled_entities: u64 = guard
        .ontology_causal_hot_summaries
        .values()
        .filter_map(|s| s.get("entities_count").and_then(Value::as_u64))
        .sum();
    if guard.assessments.is_empty() {
        return json_no_store(
            StatusCode::OK,
            json!({
                "measurement_status": "not-measured",
                "reason": "no subscription security assessments synced yet",
                "subscriptions": [],
                "ontology_hot_observed_subscriptions": ontology_hot_observed,
                "hot_ignited_subscriptions": hot_ignited_subs,
                "total_distilled_ontology_entities": total_distilled_entities,
                "ontology_causal_hot_summaries": guard.ontology_causal_hot_summaries,
                "autonomy_mode": SHADOW_AUTONOMY_MODE,
                "requires_hil_approval": true
            }),
        );
    }
    let subscriptions: Vec<Value> = guard
        .assessments
        .values()
        .map(|a| {
            let cov = guard.multi_surface_coverages.get(&a.subscription_id);
            let ont_hot = guard.ontology_causal_hot_summaries.get(&a.subscription_id);
            json!({
                "subscription_id": a.subscription_id,
                "observed_at_ms": a.observed_at_ms,
                "evaluated_resources": a.evaluated_resources,
                "attack_path_count": a.attack_paths.len(),
                "critical_count": a.attack_paths.iter().filter(|f| f.severity == AttackPathSeverity::Critical).count(),
                "choke_point_count": a.choke_points.len(),
                "defense_score_100": a.defense_score_100,
                "posture_grade": a.posture_grade,
                "stale_evidence_abstained": a.stale_evidence_abstained,
                "multi_surface_coverage": cov,
                "ontology_causal_hot": ont_hot,
            })
        })
        .collect();
    let multi_surface_observed = guard.multi_surface_coverages.len();
    let complete_multi_surface = guard
        .multi_surface_coverages
        .values()
        .filter(|c| c.get("complete_coverage").and_then(Value::as_bool).unwrap_or(false))
        .count();
    let subscriptions_with_blind_spots = guard
        .multi_surface_coverages
        .values()
        .filter(|c| {
            c.get("blind_spots")
                .and_then(Value::as_array)
                .is_some_and(|arr| !arr.is_empty())
        })
        .count();
    let blind_spot_count: usize = guard
        .multi_surface_coverages
        .values()
        .map(|c| {
            c.get("blind_spots")
                .and_then(Value::as_array)
                .map_or(0, Vec::len)
        })
        .sum();
    json_no_store(
        StatusCode::OK,
        json!({
            "measurement_status": "measured",
            "subscription_count": subscriptions.len(),
            "multi_surface_observed_subscriptions": multi_surface_observed,
            "complete_multi_surface_subscriptions": complete_multi_surface,
            "subscriptions_with_blind_spots": subscriptions_with_blind_spots,
            "blind_spot_count": blind_spot_count,
            "ontology_hot_observed_subscriptions": ontology_hot_observed,
            "hot_ignited_subscriptions": hot_ignited_subs,
            "total_distilled_ontology_entities": total_distilled_entities,
            "subscriptions": subscriptions,
            "threat_signature_catalog": fdai_domain_core::subscription_security_shield::threat_catalog_summary_json(),
            "autonomy_mode": SHADOW_AUTONOMY_MODE,
            "requires_hil_approval": true
        }),
    )
}

async fn handle_subscription_detail(
    State(state): State<SubscriptionShieldProjectionState>,
    headers: HeaderMap,
    Path(subscription_id): Path<String>,
) -> Response {
    if let Err((status, msg)) = state.verify_read_or_sync_auth(&headers).await {
        return json_no_store(status, json!({ "error": msg }));
    }
    if !is_valid_sub_id(&subscription_id) {
        return json_no_store(StatusCode::BAD_REQUEST, json!({ "error": "invalid subscription_id" }));
    }
    let Ok(guard) = state.store.read() else {
        return json_no_store(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "projection store lock poisoned" }),
        );
    };
    let coverage = guard.multi_surface_coverages.get(&subscription_id);
    let ont_hot = guard.ontology_causal_hot_summaries.get(&subscription_id);
    match guard.assessments.get(&subscription_id) {
        Some(a) => json_no_store(
            StatusCode::OK,
            json!({
                "measurement_status": "measured",
                "assessment": a,
                "multi_surface_coverage": coverage,
                "ontology_causal_hot": ont_hot,
            }),
        ),
        None => json_no_store(
            StatusCode::OK,
            json!({
                "measurement_status": "not-measured",
                "subscription_id": subscription_id,
                "multi_surface_coverage": coverage,
                "ontology_causal_hot": ont_hot,
            }),
        ),
    }
}

async fn handle_choke_points(
    State(state): State<SubscriptionShieldProjectionState>,
    headers: HeaderMap,
) -> Response {
    if let Err((status, msg)) = state.verify_read_or_sync_auth(&headers).await {
        return json_no_store(status, json!({ "error": msg }));
    }
    let Ok(guard) = state.store.read() else {
        return json_no_store(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "projection store lock poisoned" }),
        );
    };
    if guard.assessments.is_empty() {
        return json_no_store(
            StatusCode::OK,
            json!({
                "measurement_status": "not-measured",
                "choke_points": []
            }),
        );
    }
    let mut all: Vec<(&str, &ChokePointRecommendation)> = Vec::new();
    for (sub_id, a) in &guard.assessments {
        for cp in &a.choke_points {
            all.push((sub_id.as_str(), cp));
        }
    }
    all.sort_by(|(_, a), (_, b)| {
        b.critical_paths_severed
            .cmp(&a.critical_paths_severed)
            .then_with(|| b.paths_severed.cmp(&a.paths_severed))
    });
    let items: Vec<Value> = all
        .into_iter()
        .take(50)
        .map(|(sub_id, cp)| {
            json!({
                "subscription_id": sub_id,
                "choke_point": cp,
                "requires_hil_approval": true,
                "autonomy_mode": SHADOW_AUTONOMY_MODE
            })
        })
        .collect();
    json_no_store(
        StatusCode::OK,
        json!({
            "measurement_status": "measured",
            "count": items.len(),
            "choke_points": items
        }),
    )
}

async fn handle_inbox_alerts(
    State(state): State<SubscriptionShieldProjectionState>,
    headers: HeaderMap,
) -> Response {
    if let Err((status, msg)) = state.verify_read_or_sync_auth(&headers).await {
        return json_no_store(status, json!({ "error": msg }));
    }
    let Ok(guard) = state.store.read() else {
        return json_no_store(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "projection store lock poisoned" }),
        );
    };
    if guard.assessments.is_empty() {
        return json_no_store(
            StatusCode::OK,
            json!({
                "measurement_status": "not-measured",
                "alerts": []
            }),
        );
    }
    let mut alerts: Vec<(&str, &SecurityAlertNotification)> = Vec::new();
    for (sub_id, a) in &guard.assessments {
        for n in &a.notifications {
            if n.should_deliver_now {
                alerts.push((sub_id.as_str(), n));
            }
        }
    }
    alerts.sort_by_key(|(_, a)| a.severity);
    let items: Vec<Value> = alerts
        .into_iter()
        .take(100)
        .map(|(sub_id, n)| {
            json!({
                "subscription_id": sub_id,
                "alert": n
            })
        })
        .collect();
    json_no_store(
        StatusCode::OK,
        json!({
            "measurement_status": "measured",
            "count": items.len(),
            "alerts": items
        }),
    )
}

async fn handle_rule_outcomes(
    State(state): State<SubscriptionShieldProjectionState>,
    headers: HeaderMap,
) -> Response {
    if let Err((status, msg)) = state.verify_read_or_sync_auth(&headers).await {
        return json_no_store(status, json!({ "error": msg }));
    }
    let Ok(guard) = state.store.read() else {
        return json_no_store(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "projection store lock poisoned" }),
        );
    };
    if guard.assessments.is_empty() {
        return json_no_store(
            StatusCode::OK,
            json!({
                "measurement_status": "not-measured",
                "evaluated": false,
                "outcomes_by_signature": {},
                "subscription_count": 0
            }),
        );
    }

    let mut total_resources: usize = 0;
    let mut fresh_resources: usize = 0;
    let mut abstained_resources: usize = 0;
    let mut clean_subscription_count: usize = 0;
    let mut latest_observed_at_ms: i64 = 0;
    let mut any_stale = false;
    let mut violated_by_sig: BTreeMap<String, (usize, Vec<String>)> = BTreeMap::new();

    for assessment in guard.assessments.values() {
        total_resources = total_resources.saturating_add(assessment.evaluated_resources);
        if assessment.observed_at_ms > latest_observed_at_ms {
            latest_observed_at_ms = assessment.observed_at_ms;
        }
        if assessment.stale_evidence_abstained {
            any_stale = true;
            abstained_resources = abstained_resources.saturating_add(assessment.evaluated_resources);
            continue;
        }
        fresh_resources = fresh_resources.saturating_add(assessment.evaluated_resources);
        if assessment.attack_paths.is_empty() {
            clean_subscription_count = clean_subscription_count.saturating_add(1);
        }
        for finding in &assessment.attack_paths {
            let entry = violated_by_sig
                .entry(finding.signature_id.clone())
                .or_insert_with(|| (0, Vec::new()));
            entry.0 = entry.0.saturating_add(1);
            if entry.1.len() < 5 {
                let sample = finding
                    .hop_node_ids
                    .last()
                    .cloned()
                    .unwrap_or_else(|| finding.finding_id.clone());
                if !entry.1.contains(&sample) {
                    entry.1.push(sample);
                }
            }
        }
    }

    let mut outcomes_by_signature = fdai_http_runtime::serde_json::Map::new();
    for (sig_id, (violated, samples)) in violated_by_sig {
        let compliant = fresh_resources.saturating_sub(violated);
        outcomes_by_signature.insert(
            sig_id,
            json!({
                "evaluated": true,
                "violated": violated,
                "compliant": compliant,
                "abstained": abstained_resources,
                "total_evaluated": total_resources,
                "sample_violated_resources": samples,
                "observed_at_ms": latest_observed_at_ms
            }),
        );
    }

    json_no_store(
        StatusCode::OK,
        json!({
            "measurement_status": "measured",
            "evaluated": true,
            "subscription_count": guard.assessments.len(),
            "clean_subscription_count": clean_subscription_count,
            "total_evaluated_resources": total_resources,
            "fresh_evaluated_resources": fresh_resources,
            "abstained_resources": abstained_resources,
            "stale_evidence_abstained": any_stale,
            "observed_at_ms": latest_observed_at_ms,
            "outcomes_by_signature": outcomes_by_signature
        }),
    )
}

async fn handle_hot_causal_sync(
    State(state): State<SubscriptionShieldProjectionState>,
    headers: HeaderMap,
    Json(report): Json<AzureResourceHotCausalReportContract>,
) -> Response {
    if let Err((status, msg)) = state.verify_sync_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    match state.upsert_hot_causal_report(report) {
        Ok(()) => json_no_store(
            StatusCode::OK,
            json!({
                "status": "synced",
                "read_only_projection": true,
                "execution_authority": false,
                "autonomy_mode": SHADOW_AUTONOMY_MODE
            }),
        ),
        Err(msg) => json_no_store(StatusCode::BAD_REQUEST, json!({ "error": msg })),
    }
}

async fn handle_hot_causal_overview(
    State(state): State<SubscriptionShieldProjectionState>,
    headers: HeaderMap,
) -> Response {
    if let Err((status, msg)) = state.verify_read_or_sync_auth(&headers).await {
        return json_no_store(status, json!({ "error": msg }));
    }
    let Ok(guard) = state.store.read() else {
        return json_no_store(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "projection store lock poisoned" }),
        );
    };
    if guard.hot_causal_reports.is_empty() {
        return json_no_store(
            StatusCode::OK,
            json!({
                "measurement_status": "not-measured",
                "reason": "no HOT x Causality Azure subscription reports synced yet",
                "reports": [],
                "execution_authority": false,
                "self_reward": 0.0,
                "autonomy_mode": SHADOW_AUTONOMY_MODE,
                "requires_hil_approval": true
            }),
        );
    }
    let reports: Vec<&AzureResourceHotCausalReportContract> =
        guard.hot_causal_reports.values().collect();
    let total_predictions: usize = reports.iter().map(|r| r.predictions.len()).sum();
    let total_probes_planned: usize = reports.iter().map(|r| r.probe_plans.len()).sum();
    let total_probe_confirmed: usize = reports.iter().map(|r| r.probe_confirmed_count).sum();
    let total_probe_falsified: usize = reports.iter().map(|r| r.probe_falsified_count).sum();
    let total_pii_exfiltration_findings: usize = reports
        .iter()
        .map(|r| r.pii_exfiltration_findings_count)
        .sum();
    let pii_exfiltration_patterns_total: usize = reports
        .iter()
        .map(|r| r.pii_exfiltration_patterns_total)
        .max()
        .unwrap_or(56);
    let pii_exfiltration_covered_count: usize = reports
        .iter()
        .map(|r| r.pii_exfiltration_covered_count)
        .max()
        .unwrap_or(56);
    let avg_coverage_pct = if reports.is_empty() {
        0.0
    } else {
        reports
            .iter()
            .map(|r| r.predicted_coverage_ratio_pct)
            .sum::<f64>()
            / (reports.len() as f64)
    };
    // Hardened (`AZHC-RT-10`): return compact per-subscription summary to avoid Response Amplification DoS
    let compact_subscriptions: Vec<Value> = reports
        .iter()
        .map(|r| {
            json!({
                "subscription_id": r.subscription_id,
                "as_of_ms": r.as_of_ms,
                "epistemic_empty_status": r.epistemic_empty_status,
                "evaluated_resources_count": r.evaluated_resources_count,
                "predictions_count": r.predictions.len(),
                "probe_plans_count": r.probe_plans.len(),
                "probe_confirmed_count": r.probe_confirmed_count,
                "probe_falsified_count": r.probe_falsified_count,
                "pii_exfiltration_findings_count": r.pii_exfiltration_findings_count,
                "predicted_coverage_ratio_pct": r.predicted_coverage_ratio_pct,
                "rolling_brier_ema": r.rolling_brier_ema,
                "receipt_digest": r.receipt_digest
            })
        })
        .collect();
    json_no_store(
        StatusCode::OK,
        json!({
            "measurement_status": "measured",
            "subscription_count": reports.len(),
            "total_predictions": total_predictions,
            "total_probes_planned": total_probes_planned,
            "total_probe_confirmed": total_probe_confirmed,
            "total_probe_falsified": total_probe_falsified,
            "total_pii_exfiltration_findings": total_pii_exfiltration_findings,
            "pii_exfiltration_patterns_total": pii_exfiltration_patterns_total,
            "pii_exfiltration_covered_count": pii_exfiltration_covered_count,
            "average_predicted_coverage_pct": avg_coverage_pct,
            "subscriptions": compact_subscriptions,
            "execution_authority": false,
            "self_reward": 0.0,
            "phenomenal_consciousness_proven": false,
            "autonomy_mode": SHADOW_AUTONOMY_MODE,
            "requires_hil_approval": true
        }),
    )
}

async fn handle_hot_causal_subscription_detail(
    State(state): State<SubscriptionShieldProjectionState>,
    headers: HeaderMap,
    Path(subscription_id): Path<String>,
) -> Response {
    if let Err((status, msg)) = state.verify_read_or_sync_auth(&headers).await {
        return json_no_store(status, json!({ "error": msg }));
    }
    if !is_valid_sub_id(&subscription_id) {
        return json_no_store(
            StatusCode::BAD_REQUEST,
            json!({ "error": "invalid subscription_id" }),
        );
    }
    let Ok(guard) = state.store.read() else {
        return json_no_store(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "projection store lock poisoned" }),
        );
    };
    match guard.hot_causal_reports.get(&subscription_id) {
        Some(report) => json_no_store(
            StatusCode::OK,
            json!({
                "measurement_status": "measured",
                "report": report,
                "execution_authority": false,
                "self_reward": 0.0
            }),
        ),
        None => json_no_store(
            StatusCode::NOT_FOUND,
            json!({
                "measurement_status": "not-measured",
                "error": "hot_causal_report_not_found_for_subscription"
            }),
        ),
    }
}

async fn handle_threat_intel_sync(
    State(state): State<SubscriptionShieldProjectionState>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> Response {
    if let Err((status, msg)) = state.verify_sync_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    let Some(rules_arr) = payload.get("rules").and_then(Value::as_array) else {
        return json_no_store(
            StatusCode::BAD_REQUEST,
            json!({ "error": "threat_intel sync payload requires rules array" }),
        );
    };
    if rules_arr.len() > 64 {
        return json_no_store(
            StatusCode::BAD_REQUEST,
            json!({ "error": "threat_intel dynamic rules exceed max ceiling 64" }),
        );
    }
    let all_have_pattern_id = rules_arr.iter().all(|item| {
        item.get("pattern_id")
            .and_then(Value::as_str)
            .map(str::trim)
            .is_some_and(|s| !s.is_empty() && s.len() <= 128)
    });
    if !all_have_pattern_id {
        return json_no_store(
            StatusCode::BAD_REQUEST,
            json!({ "error": "each threat_intel rule entry must have non-empty pattern_id" }),
        );
    }
    let Ok(mut guard) = state.store.write() else {
        return json_no_store(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "projection store lock poisoned" }),
        );
    };
    let rule_count = rules_arr.len();
    guard.threat_intel_dynamic_rules = Some(payload);
    json_no_store(
        StatusCode::OK,
        json!({
            "status": "synced",
            "rule_count": rule_count,
            "read_only_projection": true,
            "autonomy_mode": SHADOW_AUTONOMY_MODE
        }),
    )
}

async fn handle_threat_intel_dynamic_rules(
    State(state): State<SubscriptionShieldProjectionState>,
    headers: HeaderMap,
) -> Response {
    if let Err((status, msg)) = state.verify_read_or_sync_auth(&headers).await {
        return json_no_store(status, json!({ "error": msg }));
    }
    let Ok(guard) = state.store.read() else {
        return json_no_store(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "projection store lock poisoned" }),
        );
    };
    match guard.threat_intel_dynamic_rules.as_ref() {
        Some(snapshot) => {
            let rules = snapshot
                .get("rules")
                .cloned()
                .unwrap_or_else(|| json!([]));
            let active_hot_cves = snapshot
                .get("active_hot_cves")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let count = rules.as_array().map_or(0, Vec::len);
            json_no_store(
                StatusCode::OK,
                json!({
                    "measurement_status": "measured",
                    "count": count,
                    "rules": rules,
                    "active_hot_cves": active_hot_cves,
                    "autonomy_mode": SHADOW_AUTONOMY_MODE,
                    "requires_hil_approval": true
                }),
            )
        }
        None => json_no_store(
            StatusCode::OK,
            json!({
                "measurement_status": "not-measured",
                "reason": "no threat-intel dynamic rules synced yet",
                "count": 0,
                "rules": [],
                "active_hot_cves": {},
                "autonomy_mode": SHADOW_AUTONOMY_MODE,
                "requires_hil_approval": true
            }),
        ),
    }
}

async fn handle_multi_surface_sync(
    State(state): State<SubscriptionShieldProjectionState>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> Response {
    if let Err((status, msg)) = state.verify_sync_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    let Some(sub_id) = payload
        .get("subscription_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| is_valid_sub_id(s))
    else {
        return json_no_store(
            StatusCode::BAD_REQUEST,
            json!({ "error": "invalid or missing subscription_id" }),
        );
    };
    let Some(cov) = payload.get("multi_surface_coverage").cloned() else {
        return json_no_store(
            StatusCode::BAD_REQUEST,
            json!({ "error": "missing multi_surface_coverage object" }),
        );
    };
    match state.upsert_multi_surface_coverage(sub_id, cov) {
        Ok(()) => json_no_store(
            StatusCode::OK,
            json!({
                "status": "synced",
                "subscription_id": sub_id,
                "read_only_projection": true,
                "autonomy_mode": SHADOW_AUTONOMY_MODE,
            }),
        ),
        Err(msg) => json_no_store(StatusCode::BAD_REQUEST, json!({ "error": msg })),
    }
}

async fn handle_ontology_hot_sync(
    State(state): State<SubscriptionShieldProjectionState>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> Response {
    if let Err((status, msg)) = state.verify_sync_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    let Some(sub_id) = payload
        .get("subscription_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| is_valid_sub_id(s))
    else {
        return json_no_store(
            StatusCode::BAD_REQUEST,
            json!({ "error": "invalid or missing subscription_id" }),
        );
    };
    let Some(ont_hot) = payload.get("ontology_causal_hot").cloned() else {
        return json_no_store(
            StatusCode::BAD_REQUEST,
            json!({ "error": "missing ontology_causal_hot object" }),
        );
    };
    match state.upsert_ontology_causal_hot(sub_id, ont_hot) {
        Ok(()) => json_no_store(
            StatusCode::OK,
            json!({
                "status": "synced",
                "subscription_id": sub_id,
                "read_only_projection": true,
                "autonomy_mode": SHADOW_AUTONOMY_MODE,
            }),
        ),
        Err(msg) => json_no_store(StatusCode::BAD_REQUEST, json!({ "error": msg })),
    }
}

pub fn build_subscription_shield_projection_routes(
    state: SubscriptionShieldProjectionState,
) -> Router {
    Router::new()
        .route(
            "/api/v1/operator/security/subscription-shield/overview",
            get(handle_overview),
        )
        .route(
            "/api/v1/operator/security/subscription-shield/subscriptions/{subscription_id}",
            get(handle_subscription_detail),
        )
        .route(
            "/api/v1/operator/security/subscription-shield/choke-points",
            get(handle_choke_points),
        )
        .route(
            "/api/v1/operator/security/subscription-shield/inbox-alerts",
            get(handle_inbox_alerts),
        )
        .route(
            "/api/v1/operator/security/subscription-shield/rule-outcomes",
            get(handle_rule_outcomes),
        )
        .route(
            "/api/v1/operator/security/subscription-shield/hot-causal",
            get(handle_hot_causal_overview),
        )
        .route(
            "/api/v1/operator/security/subscription-shield/hot-causal/{subscription_id}",
            get(handle_hot_causal_subscription_detail),
        )
        .route(
            "/api/v1/operator/security/subscription-shield/hot-causal/sync",
            post(handle_hot_causal_sync),
        )
        .route(
            "/api/v1/operator/security/subscription-shield/sync",
            post(handle_sync),
        )
        .route(
            "/api/v1/operator/security/subscription-shield/multi-surface/sync",
            post(handle_multi_surface_sync),
        )
        .route(
            "/api/v1/operator/security/subscription-shield/ontology-hot/sync",
            post(handle_ontology_hot_sync),
        )
        .route(
            "/api/v1/operator/security/subscription-shield/threat-intel/sync",
            post(handle_threat_intel_sync),
        )
        .route(
            "/api/v1/operator/security/subscription-shield/threat-intel/dynamic-rules",
            get(handle_threat_intel_dynamic_rules),
        )
        .layer(DefaultBodyLimit::max(MAX_PROJECTION_BODY_BYTES))
        .with_state(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_contracts::subscription_security::{
        SecurityNode, SecurityNodeKind, SubscriptionSecuritySnapshot,
    };
    use fdai_domain_core::subscription_security_shield::evaluate_subscription_defense;

    #[tokio::test]
    async fn threat_intel_projection_returns_not_measured_before_sync_and_measured_after_auth_sync(
    ) -> Result<(), String> {
        use fdai_http_runtime::http_body_util::{BodyExt, Full};
        use fdai_http_runtime::hyper::{body::Bytes, Method, Request};
        use fdai_http_runtime::hyper_util::{client::legacy::Client, rt::TokioExecutor};

        let state = SubscriptionShieldProjectionState::new(Some(String::from("op-ti-secret")));
        let app = build_subscription_shield_projection_routes(state);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| e.to_string())?;
        let addr = listener.local_addr().map_err(|e| e.to_string())?;
        tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(listener, app).await;
        });

        let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build_http();

        // 1. Unauthenticated read fails closed (401)
        let unauth = Request::builder()
            .method(Method::GET)
            .uri(format!(
                "http://{addr}/api/v1/operator/security/subscription-shield/threat-intel/dynamic-rules"
            ))
            .body(Full::new(Bytes::new()))
            .map_err(|e| e.to_string())?;
        let unauth_resp = client.request(unauth).await.map_err(|e| e.to_string())?;
        assert_eq!(unauth_resp.status(), StatusCode::UNAUTHORIZED);

        // 2. Authenticated read before sync returns honest not-measured
        let pre = Request::builder()
            .method(Method::GET)
            .uri(format!(
                "http://{addr}/api/v1/operator/security/subscription-shield/threat-intel/dynamic-rules"
            ))
            .header(HEADER_OPERATOR_TOKEN, "op-ti-secret")
            .body(Full::new(Bytes::new()))
            .map_err(|e| e.to_string())?;
        let pre_resp = client.request(pre).await.map_err(|e| e.to_string())?;
        assert_eq!(pre_resp.status(), StatusCode::OK);
        let pre_bytes = pre_resp
            .into_body()
            .collect()
            .await
            .map_err(|e| e.to_string())?
            .to_bytes();
        let pre_json: Value =
            fdai_http_runtime::serde_json::from_slice(&pre_bytes).map_err(|e| e.to_string())?;
        assert_eq!(pre_json["measurement_status"], "not-measured");

        // 3. Authenticated sync + read returns measured payload
        let sync_req = Request::builder()
            .method(Method::POST)
            .uri(format!(
                "http://{addr}/api/v1/operator/security/subscription-shield/threat-intel/sync"
            ))
            .header(HEADER_OPERATOR_TOKEN, "op-ti-secret")
            .header("content-type", "application/json")
            .body(Full::new(Bytes::from(
                json!({
                    "rules": [{ "pattern_id": "ti-cve-2026-77101", "status": "active" }],
                    "active_hot_cves": { "CVE-2026-77101": 1_900_000_000_000_i64 }
                })
                .to_string(),
            )))
            .map_err(|e| e.to_string())?;
        let sync_resp = client.request(sync_req).await.map_err(|e| e.to_string())?;
        assert_eq!(sync_resp.status(), StatusCode::OK);

        let post = Request::builder()
            .method(Method::GET)
            .uri(format!(
                "http://{addr}/api/v1/operator/security/subscription-shield/threat-intel/dynamic-rules"
            ))
            .header(HEADER_OPERATOR_TOKEN, "op-ti-secret")
            .body(Full::new(Bytes::new()))
            .map_err(|e| e.to_string())?;
        let post_resp = client.request(post).await.map_err(|e| e.to_string())?;
        assert_eq!(post_resp.status(), StatusCode::OK);
        let post_bytes = post_resp
            .into_body()
            .collect()
            .await
            .map_err(|e| e.to_string())?
            .to_bytes();
        let post_json: Value =
            fdai_http_runtime::serde_json::from_slice(&post_bytes).map_err(|e| e.to_string())?;
        assert_eq!(post_json["measurement_status"], "measured");
        assert_eq!(post_json["count"], 1);
        assert_eq!(post_json["rules"][0]["pattern_id"], "ti-cve-2026-77101");

        // 4. Reject malformed rules without pattern_id (400)
        let bad_sync = Request::builder()
            .method(Method::POST)
            .uri(format!(
                "http://{addr}/api/v1/operator/security/subscription-shield/threat-intel/sync"
            ))
            .header(HEADER_OPERATOR_TOKEN, "op-ti-secret")
            .header("content-type", "application/json")
            .body(Full::new(Bytes::from(
                json!({ "rules": [{ "status": "active" }] }).to_string(),
            )))
            .map_err(|e| e.to_string())?;
        let bad_resp = client.request(bad_sync).await.map_err(|e| e.to_string())?;
        assert_eq!(bad_resp.status(), StatusCode::BAD_REQUEST);
        Ok(())
    }

    #[tokio::test]
    async fn projection_store_fails_closed_on_sync_auth_and_tracks_choke_points() -> Result<(), String> {
        let state = SubscriptionShieldProjectionState::new(Some(String::from("sync-secret")));
        let empty_headers = HeaderMap::new();
        assert!(matches!(
            state.verify_sync_token(&empty_headers),
            Err((StatusCode::UNAUTHORIZED, _))
        ));
        assert!(matches!(
            state.verify_read_or_sync_auth(&empty_headers).await,
            Err((StatusCode::UNAUTHORIZED, _))
        ));
        let mut forged_bearer = HeaderMap::new();
        forged_bearer.insert(
            header::AUTHORIZATION,
            "Bearer aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".parse().expect("header"),
        );
        assert!(
            state.verify_read_or_sync_auth(&forged_bearer).await.is_err(),
            "arbitrary unverified 16+ char Bearer string MUST be rejected fail-closed"
        );

        let mut snap = SubscriptionSecuritySnapshot::new("sub-op-01", 1_750_000_200_000);
        let mut kv = SecurityNode::hardened_default(
            "kv-1",
            SecurityNodeKind::KeyVault,
            "Microsoft.KeyVault/vaults",
            "rg-1",
            "kv-prod-1",
        );
        kv.is_crown_jewel = true;
        kv.public_network_access_enabled = true;
        kv.purge_protection_enabled = false;
        snap.nodes.push(kv);

        let assessment = evaluate_subscription_defense(&snap);
        state
            .upsert_projection(assessment)
            .map_err(String::from)?;

        let guard = state
            .store
            .read()
            .map_err(|_| String::from("lock failed"))?;
        let stored = guard
            .assessments
            .get("sub-op-01")
            .ok_or_else(|| String::from("missing projection"))?;
        assert!(!stored.choke_points.is_empty());
        assert!(!stored.notifications.is_empty());
        Ok(())
    }

    #[test]
    fn hot_causal_projection_rejects_tampered_invariants_and_stores_valid_report(
    ) -> Result<(), String> {
        let state = SubscriptionShieldProjectionState::new(Some(String::from("sync-secret")));
        let mut bad = AzureResourceHotCausalReportContract {
            schema_version: String::from("1.0.0"),
            subscription_id: String::from("sub-hot-01"),
            epistemic_empty_status: String::from("verified_empty"),
            execution_authority: true,
            ..Default::default()
        };
        assert!(state.upsert_hot_causal_report(bad.clone()).is_err());

        bad.execution_authority = false;
        bad.self_reward = 0.25;
        assert!(state.upsert_hot_causal_report(bad.clone()).is_err());

        bad.self_reward = 0.0;
        state
            .upsert_hot_causal_report(bad)
            .map_err(String::from)?;
        let guard = state
            .store
            .read()
            .map_err(|_| String::from("lock failed"))?;
        assert!(guard.hot_causal_reports.contains_key("sub-hot-01"));

        let resp = json_no_store(StatusCode::OK, json!({ "ok": true }));
        assert_eq!(
            resp.headers().get(header::X_FRAME_OPTIONS).and_then(|v| v.to_str().ok()),
            Some("DENY")
        );
        assert_eq!(
            resp.headers()
                .get(header::CONTENT_SECURITY_POLICY)
                .and_then(|v| v.to_str().ok()),
            Some("default-src 'none'; frame-ancestors 'none'")
        );
        Ok(())
    }

    #[tokio::test]
    async fn multi_surface_coverage_sync_projects_to_overview_and_subscription_detail_with_fail_closed_auth(
    ) -> Result<(), String> {
        use fdai_http_runtime::http_body_util::{BodyExt, Full};
        use fdai_http_runtime::hyper::{body::Bytes, Method, Request};
        use fdai_http_runtime::hyper_util::{client::legacy::Client, rt::TokioExecutor};

        let state = SubscriptionShieldProjectionState::new(Some(String::from("op-ms-secret")));
        let snap = SubscriptionSecuritySnapshot::new("sub-ms-01", 1_760_000_000_000);
        state
            .upsert_projection(evaluate_subscription_defense(&snap))
            .map_err(String::from)?;

        let app = build_subscription_shield_projection_routes(state);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| e.to_string())?;
        let addr = listener.local_addr().map_err(|e| e.to_string())?;
        let srv = tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(listener, app).await;
        });

        let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build_http();

        // Unauthenticated sync rejected fail-closed (401)
        let unauth_req = Request::builder()
            .method(Method::POST)
            .uri(format!("http://{addr}/api/v1/operator/security/subscription-shield/multi-surface/sync"))
            .header("content-type", "application/json")
            .body(Full::new(Bytes::from(json!({"subscription_id": "sub-ms-01", "multi_surface_coverage": {}}).to_string())))
            .map_err(|e| e.to_string())?;
        assert_eq!(client.request(unauth_req).await.map_err(|e| e.to_string())?.status(), StatusCode::UNAUTHORIZED);

        // Authenticated sync stores coverage + blind spots
        let sync_req = Request::builder()
            .method(Method::POST)
            .uri(format!("http://{addr}/api/v1/operator/security/subscription-shield/multi-surface/sync"))
            .header(HEADER_OPERATOR_TOKEN, "op-ms-secret")
            .header("content-type", "application/json")
            .body(Full::new(Bytes::from(
                json!({
                    "subscription_id": "sub-ms-01",
                    "multi_surface_coverage": {
                        "complete_coverage": false,
                        "blind_spots": ["defender_xdr_edr_identity:SkippedUnconfigured"],
                        "discovered_workspaces": ["00000000-0000-0000-0000-000000000777"]
                    }
                })
                .to_string(),
            )))
            .map_err(|e| e.to_string())?;
        assert_eq!(client.request(sync_req).await.map_err(|e| e.to_string())?.status(), StatusCode::OK);

        // Overview exposes blind_spot_count & per-subscription multi_surface_coverage for Console v4
        let ov_req = Request::builder()
            .method(Method::GET)
            .uri(format!("http://{addr}/api/v1/operator/security/subscription-shield/overview"))
            .header(HEADER_OPERATOR_TOKEN, "op-ms-secret")
            .body(Full::new(Bytes::new()))
            .map_err(|e| e.to_string())?;
        let ov_resp = client.request(ov_req).await.map_err(|e| e.to_string())?;
        assert_eq!(ov_resp.status(), StatusCode::OK);
        let ov_bytes = ov_resp.into_body().collect().await.map_err(|e| e.to_string())?.to_bytes();
        let ov_json: Value = fdai_http_runtime::serde_json::from_slice(&ov_bytes).map_err(|e| e.to_string())?;
        assert_eq!(ov_json["multi_surface_observed_subscriptions"], json!(1));
        assert_eq!(ov_json["subscriptions_with_blind_spots"], json!(1));
        assert_eq!(ov_json["blind_spot_count"], json!(1));
        assert_eq!(ov_json["subscriptions"][0]["multi_surface_coverage"]["complete_coverage"], json!(false));

        // Subscription detail exposes multi_surface_coverage
        let det_req = Request::builder()
            .method(Method::GET)
            .uri(format!("http://{addr}/api/v1/operator/security/subscription-shield/subscriptions/sub-ms-01"))
            .header(HEADER_OPERATOR_TOKEN, "op-ms-secret")
            .body(Full::new(Bytes::new()))
            .map_err(|e| e.to_string())?;
        let det_resp = client.request(det_req).await.map_err(|e| e.to_string())?;
        assert_eq!(det_resp.status(), StatusCode::OK);
        let det_bytes = det_resp.into_body().collect().await.map_err(|e| e.to_string())?.to_bytes();
        let det_json: Value = fdai_http_runtime::serde_json::from_slice(&det_bytes).map_err(|e| e.to_string())?;
        assert_eq!(det_json["multi_surface_coverage"]["discovered_workspaces"][0], json!("00000000-0000-0000-0000-000000000777"));

        // Ontology + Pearl Rung-3 + HOT sync rejects tampered execution_authority=true (400)
        let bad_ont = Request::builder()
            .method(Method::POST)
            .uri(format!("http://{addr}/api/v1/operator/security/subscription-shield/ontology-hot/sync"))
            .header(HEADER_OPERATOR_TOKEN, "op-ms-secret")
            .header("content-type", "application/json")
            .body(Full::new(Bytes::from(
                json!({
                    "subscription_id": "sub-ms-01",
                    "ontology_causal_hot": {
                        "entities_count": 3,
                        "hot_awareness_ignited": true,
                        "execution_authority": true,
                        "phenomenal_consciousness_proven": false
                    }
                })
                .to_string(),
            )))
            .map_err(|e| e.to_string())?;
        assert_eq!(client.request(bad_ont).await.map_err(|e| e.to_string())?.status(), StatusCode::BAD_REQUEST);

        // Valid ontology_causal_hot sync projects to overview and subscription detail
        let good_ont = Request::builder()
            .method(Method::POST)
            .uri(format!("http://{addr}/api/v1/operator/security/subscription-shield/ontology-hot/sync"))
            .header(HEADER_OPERATOR_TOKEN, "op-ms-secret")
            .header("content-type", "application/json")
            .body(Full::new(Bytes::from(
                json!({
                    "subscription_id": "sub-ms-01",
                    "ontology_causal_hot": {
                        "subscription_id": "sub-ms-01",
                        "entities_count": 3,
                        "entity_kinds": ["AgenticKillchainEvent", "CloudZeroDayAnomaly"],
                        "hot_awareness_ignited": true,
                        "hot_adjusted_verdict": "hil",
                        "execution_authority": false,
                        "phenomenal_consciousness_proven": false
                    }
                })
                .to_string(),
            )))
            .map_err(|e| e.to_string())?;
        assert_eq!(client.request(good_ont).await.map_err(|e| e.to_string())?.status(), StatusCode::OK);

        let det2_req = Request::builder()
            .method(Method::GET)
            .uri(format!("http://{addr}/api/v1/operator/security/subscription-shield/subscriptions/sub-ms-01"))
            .header(HEADER_OPERATOR_TOKEN, "op-ms-secret")
            .body(Full::new(Bytes::new()))
            .map_err(|e| e.to_string())?;
        let det2_resp = client.request(det2_req).await.map_err(|e| e.to_string())?;
        let det2_bytes = det2_resp.into_body().collect().await.map_err(|e| e.to_string())?.to_bytes();
        let det2_json: Value = fdai_http_runtime::serde_json::from_slice(&det2_bytes).map_err(|e| e.to_string())?;
        assert_eq!(det2_json["ontology_causal_hot"]["hot_awareness_ignited"], json!(true));
        assert_eq!(det2_json["ontology_causal_hot"]["entities_count"], json!(3));

        srv.abort();
        Ok(())
    }
}
