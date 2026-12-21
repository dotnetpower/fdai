//! Hub 20-UAMI Sharded ARG Delta Collection & Shadow-AI AP-15 Ontology Gateway Routes.
//!
//! Wires `collect_live_arg_pool_changes`, `fetch_aoai_usage_metrics_live`,
//! `build_chunked_unnest_upsert_batches`, `evaluate_and_record` (AP-15 alerting), and
//! `distill_multilayer_vuln_to_ontology` (Pearl Rung-3 counterfactuals) into fail-closed
//! operator-authenticated HTTP routes without bloating `models_and_ledger.rs` or `handlers_core.rs`.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_contracts::subscription_security::{
    ActivitySignalKind, ArgUamiPoolConfig, SecurityActivitySignal, SecurityNode, SecurityNodeKind,
    MAX_ARG_RESOURCES_PER_REQUEST, MAX_ARG_UAMI_POOL_SIZE, SAFE_ARG_REQUESTS_PER_5S_PER_UAMI,
};
use fdai_contracts::vuln_proof_contract::TraversalBudget;
use fdai_domain_core::unified_vuln_ontology_causality::{
    distill_multilayer_vuln_to_ontology, evaluate_multilayer_distilled_causal_rung3,
    ShadowAiAgentAbuseHint, UnifiedVulnLayerEvidence,
};
use fdai_http_runtime::axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    response::Response,
    Json,
};
use fdai_http_runtime::serde::Deserialize;
use fdai_http_runtime::serde_json::{json, Value};

use super::{
    evaluate_and_record, is_valid_subscription_id, json_no_store, SubscriptionShieldGatewayState,
    SHADOW_AUTONOMY_MODE,
};

#[derive(Clone, Debug, Deserialize)]
pub(super) struct CollectArgPoolHttpRequest {
    pub(super) pool: ArgUamiPoolConfig,
    #[serde(default)]
    pub(super) max_pages_per_worker: Option<usize>,
    #[serde(default)]
    pub(super) aoai_metric_resource_ids: Vec<String>,
    #[serde(default)]
    pub(super) actor_id_hint: Option<String>,
    #[serde(default)]
    pub(super) arm_base_override: Option<String>,
    #[serde(default)]
    pub(super) imds_override: Option<String>,
    #[serde(default)]
    pub(super) allow_loopback_test: bool,
    #[serde(default)]
    pub(super) allowed_regions: Vec<String>,
    #[serde(default)]
    pub(super) activity_log_events: Vec<Value>,
    #[serde(default)]
    pub(super) existing_gpu_resource_ids: Vec<String>,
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
}

pub(super) async fn handle_uami_pool_status(
    State(state): State<SubscriptionShieldGatewayState>,
    headers: HeaderMap,
) -> Response {
    if let Err((status, msg)) = state.verify_operator_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    let hub_sub_configured = std::env::var("FDAI_ARG_HUB_SUBSCRIPTION_ID")
        .ok()
        .is_some_and(|v| !v.trim().is_empty());
    let configured_uamis = std::env::var("FDAI_ARG_UAMI_CLIENT_IDS")
        .ok()
        .map(|raw| {
            raw.split(',')
                .filter(|s| !s.trim().is_empty())
                .count()
                .min(MAX_ARG_UAMI_POOL_SIZE)
        })
        .unwrap_or(0);
    let theoretical_resources_per_5s =
        MAX_ARG_UAMI_POOL_SIZE * SAFE_ARG_REQUESTS_PER_5S_PER_UAMI as usize * MAX_ARG_RESOURCES_PER_REQUEST;
    json_no_store(
        StatusCode::OK,
        json!({
            "max_uami_pool_size": MAX_ARG_UAMI_POOL_SIZE,
            "safe_requests_per_5s_per_uami": SAFE_ARG_REQUESTS_PER_5S_PER_UAMI,
            "max_resources_per_request": MAX_ARG_RESOURCES_PER_REQUEST,
            "theoretical_resources_per_5s": theoretical_resources_per_5s,
            "conservative_target_changes_per_60s": 50_000,
            "hub_subscription_configured": hub_sub_configured,
            "configured_uami_count": configured_uamis,
            "autonomy_mode": SHADOW_AUTONOMY_MODE,
            "requires_hil_approval": true,
            "measurement_status": if configured_uamis > 0 { "configured" } else { "not-measured" },
            "scheduler": super::uami_pool_persistence_and_scheduler::current_arg_pool_scheduler_telemetry(),
        }),
    )
}

pub(super) async fn handle_collect_arg_uami_pool(
    State(state): State<SubscriptionShieldGatewayState>,
    headers: HeaderMap,
    Json(req): Json<CollectArgPoolHttpRequest>,
) -> Response {
    if let Err((status, msg)) = state.verify_operator_token(&headers) {
        return json_no_store(status, json!({ "error": msg }));
    }
    if let Err(msg) = req.pool.validate() {
        return json_no_store(StatusCode::BAD_REQUEST, json!({ "error": msg }));
    }
    if !req
        .pool
        .target_subscriptions
        .iter()
        .all(|s| is_valid_subscription_id(s))
    {
        return json_no_store(
            StatusCode::BAD_REQUEST,
            json!({ "error": "invalid subscription_id in target_subscriptions" }),
        );
    }

    match execute_arg_uami_pool_collection(&state, &req).await {
        Ok(payload) => json_no_store(StatusCode::OK, payload),
        Err(err) => json_no_store(
            StatusCode::BAD_GATEWAY,
            json!({ "error": format!("arg_uami_pool_collect_failed: {err}") }),
        ),
    }
}

pub(super) async fn execute_arg_uami_pool_collection(
    state: &SubscriptionShieldGatewayState,
    req: &CollectArgPoolHttpRequest,
) -> Result<Value, String> {
    let allow_loopback = cfg!(test) && req.allow_loopback_test;
    let max_pages = req
        .max_pages_per_worker
        .unwrap_or(2)
        .clamp(1, SAFE_ARG_REQUESTS_PER_5S_PER_UAMI as usize);

    let (records, mut signals, per_uami_counts, screened_priority_targets) =
        crate::subscription_shield_collector::collect_live_arg_pool_changes_open_world_with_targets(
            &req.pool,
            &req.allowed_regions,
            req.arm_base_override.as_deref(),
            req.imds_override.as_deref(),
            allow_loopback,
            max_pages,
        )
        .await?;

    let compat_records: Vec<crate::subscription_shield_collector::ArgResourceChangeRecord> = records
        .iter()
        .map(|r| crate::subscription_shield_collector::ArgResourceChangeRecord {
            subscription_id: r.subscription_id.clone(),
            resource_id: r.resource_id.clone(),
            resource_type: r.resource_type.clone(),
            change_type: r.change_type.clone(),
            change_timestamp_iso: r.change_timestamp_iso.clone(),
        })
        .collect();
    let unnest_batches =
        crate::subscription_shield_collector::build_chunked_unnest_upsert_batches(&compat_records, 1000);

    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
    let pg_unnest_receipt =
        super::uami_pool_persistence_and_scheduler::persist_arg_unnest_batches_if_configured(
            &unnest_batches,
            now_ms,
        )
        .await;
    let actor_hint = req
        .actor_id_hint
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("spn-observed-agent");

    if !req.activity_log_events.is_empty() {
        let _ = crate::subscription_shield_collector::correlate_activity_log_callers(
            &mut signals,
            &req.activity_log_events,
        );
    }

    let mut fanout_targets: Vec<crate::subscription_shield_collector::MonitorFanoutTarget> = Vec::new();
    let mut seen_target_ids: BTreeSet<String> = BTreeSet::new();
    for rid in req.aoai_metric_resource_ids.iter().take(10) {
        if seen_target_ids.insert(rid.to_ascii_lowercase()) {
            fanout_targets.push(crate::subscription_shield_collector::MonitorFanoutTarget {
                resource_id: rid.clone(),
                resource_type: String::from("microsoft.cognitiveservices/accounts"),
                actor_id: String::from(actor_hint),
                priority_score: 98,
            });
        }
    }
    for rid in req.existing_gpu_resource_ids.iter().take(10) {
        if seen_target_ids.insert(rid.to_ascii_lowercase()) {
            let inferred = crate::subscription_shield_collector::infer_resource_type_from_arm_id(rid)
                .unwrap_or_else(|| String::from("microsoft.compute/virtualmachines"));
            fanout_targets.push(crate::subscription_shield_collector::MonitorFanoutTarget {
                resource_id: rid.clone(),
                resource_type: inferred,
                actor_id: String::from("existing-gpu-periodic-monitor"),
                priority_score: 95,
            });
        }
    }
    // Preserve priority-sorted Tier-1 screened targets (already excluding Delete & retaining true changed_by)
    for target in screened_priority_targets {
        if fanout_targets.len() >= crate::subscription_shield_collector::DEFAULT_MAX_TIER2_FANOUT_TARGETS {
            break;
        }
        if !target.resource_id.trim().is_empty()
            && seen_target_ids.insert(target.resource_id.to_ascii_lowercase())
        {
            fanout_targets.push(target);
        }
    }
    for rec in &records {
        if fanout_targets.len() >= crate::subscription_shield_collector::DEFAULT_MAX_TIER2_FANOUT_TARGETS {
            break;
        }
        if rec.change_type.eq_ignore_ascii_case("Delete") {
            continue;
        }
        let low = rec.resource_type.to_ascii_lowercase();
        if !rec.resource_id.trim().is_empty()
            && crate::subscription_shield_collector::metrics_spec_for_resource_type(&low).is_some()
            && seen_target_ids.insert(rec.resource_id.to_ascii_lowercase())
        {
            fanout_targets.push(crate::subscription_shield_collector::MonitorFanoutTarget {
                resource_id: rec.resource_id.clone(),
                resource_type: low,
                actor_id: if rec.changed_by.trim().is_empty() {
                    String::from(actor_hint)
                } else {
                    rec.changed_by.clone()
                },
                priority_score: 88,
            });
        }
    }

    let arm_base = req
        .arm_base_override
        .as_deref()
        .unwrap_or(crate::subscription_shield_collector::AZURE_ARM_BASE_URL);
    let tier2_summary = crate::subscription_shield_collector::run_parallel_tier2_monitor_fanout(
        &req.pool.identities,
        &fanout_targets,
        arm_base,
        req.imds_override.as_deref(),
        now_ms,
        allow_loopback,
    )
    .await;
    let aoai_targets_count = fanout_targets.len();
    let aoai_metrics_uamis_used = tier2_summary.uamis_used;
    let mut tier2_sigs = tier2_summary.signals;
    signals.append(&mut tier2_sigs);

    let mut signals_by_sub: BTreeMap<String, Vec<SecurityActivitySignal>> = BTreeMap::new();
    for sub in &req.pool.target_subscriptions {
        signals_by_sub.insert(sub.clone(), Vec::new());
    }
    let mut extra_ms_signals: Vec<SecurityActivitySignal> = Vec::new();
    if let Some(ref l7) = req.l7_waf_logs {
        extra_ms_signals.extend(
            crate::subscription_shield_collector::parse_l7_web_and_waf_logs(l7, now_ms),
        );
    }
    if let Some(ref entra) = req.entra_graph_logs {
        extra_ms_signals.extend(
            crate::subscription_shield_collector::parse_entra_and_graph_agentic_logs(entra, now_ms),
        );
    }
    if let Some(ref csv_text) = req.entra_signin_csv {
        extra_ms_signals.extend(
            crate::subscription_shield_collector::parse_entra_signin_csv_logs(csv_text, now_ms),
        );
    }
    if let Some(ref ual_csv) = req.m365_audit_csv {
        extra_ms_signals.extend(
            crate::subscription_shield_collector::parse_m365_audit_csv_logs(ual_csv, now_ms),
        );
    }
    if let Some(ref xdr) = req.defender_xdr_alerts {
        extra_ms_signals.extend(
            crate::subscription_shield_collector::parse_defender_xdr_and_edr_alerts(xdr, now_ms),
        );
    }
    if let Some(ref dp) = req.dataplane_pii_logs {
        extra_ms_signals.extend(
            crate::subscription_shield_collector::extract_dataplane_pii_harvest_signals(dp, now_ms),
        );
    }
    if let Some(ref ddos) = req.ddos_logs {
        extra_ms_signals.extend(
            crate::subscription_shield_collector::parse_azure_ddos_protection_logs(ddos, now_ms),
        );
    }
    if let Some(ref flood) = req.l7_flood_aggregates {
        extra_ms_signals.extend(
            crate::subscription_shield_collector::parse_l7_http_flood_aggregates(flood, now_ms),
        );
    }
    if let Some(ref k8s) = req.k8s_audit_logs {
        extra_ms_signals.extend(
            crate::subscription_shield_collector::parse_k8s_and_supply_chain_logs(k8s, now_ms),
        );
    }
    if let Some(ref ai) = req.ai_agent_logs {
        extra_ms_signals.extend(
            crate::subscription_shield_collector::parse_ai_llm_and_mcp_logs(ai, now_ms),
        );
    }
    let multi_surface_signals_fused = extra_ms_signals.len();
    let has_entra_batch = req.entra_graph_logs.is_some()
        || req.entra_signin_csv.is_some()
        || req.m365_audit_csv.is_some();
    let has_ddos_batch = req.ddos_logs.is_some() || req.l7_flood_aggregates.is_some();
    let any_ms_batch = req.l7_waf_logs.is_some()
        || has_entra_batch
        || req.defender_xdr_alerts.is_some()
        || req.dataplane_pii_logs.is_some()
        || has_ddos_batch
        || req.k8s_audit_logs.is_some()
        || req.ai_agent_logs.is_some();
    if any_ms_batch {
        use crate::subscription_shield_collector::{
            MultiSurfaceCollectReceipt, SurfaceObservationStatus,
        };
        let mut blind_spots = Vec::new();
        let l7_st = if req.l7_waf_logs.is_some() {
            SurfaceObservationStatus::Observed
        } else {
            blind_spots.push(String::from("l7_waf_and_app_http:SkippedUnconfigured"));
            SurfaceObservationStatus::SkippedUnconfigured
        };
        let entra_st = if has_entra_batch {
            SurfaceObservationStatus::Observed
        } else {
            blind_spots.push(String::from("entra_and_graph:SkippedUnconfigured"));
            SurfaceObservationStatus::SkippedUnconfigured
        };
        let xdr_st = if req.defender_xdr_alerts.is_some() {
            SurfaceObservationStatus::Observed
        } else {
            blind_spots.push(String::from("defender_xdr_edr_identity:SkippedUnconfigured"));
            SurfaceObservationStatus::SkippedUnconfigured
        };
        let dp_st = if req.dataplane_pii_logs.is_some() {
            SurfaceObservationStatus::Observed
        } else {
            blind_spots.push(String::from("dataplane_pii_audit:SkippedUnconfigured"));
            SurfaceObservationStatus::SkippedUnconfigured
        };
        let ddos_st = if has_ddos_batch {
            SurfaceObservationStatus::Observed
        } else {
            blind_spots.push(String::from("ddos_l3_l4_and_l7_flood:SkippedUnconfigured"));
            SurfaceObservationStatus::SkippedUnconfigured
        };
        let pool_receipt = MultiSurfaceCollectReceipt {
            entra_graph_status: entra_st,
            entra_la_status: entra_st,
            l7_waf_status: l7_st,
            ddos_status: ddos_st,
            defender_xdr_status: xdr_st,
            dataplane_pii_status: dp_st,
            discovered_workspaces: Vec::new(),
            signals_collected: multi_surface_signals_fused,
            complete_coverage: blind_spots.is_empty(),
            blind_spots,
        };
        let mut operator_coverage_synced_count = 0_usize;
        for sub_id in &req.pool.target_subscriptions {
            super::models_and_ledger::record_multi_surface_coverage(
                state,
                sub_id,
                pool_receipt.clone(),
            );
        }
        state.persist_checkpoint_if_configured();
        for sub_id in req
            .pool
            .target_subscriptions
            .iter()
            .take(super::MAX_TRACKED_SUBSCRIPTIONS)
        {
            // Fail-fast circuit breaker: if Operator is unreachable/unconfigured on the first
            // push, abort the batch immediately rather than accumulating repeated timeouts.
            if !super::dynamic_rules_routes::sync_multi_surface_coverage_to_operator_if_configured(
                state,
                sub_id,
                &pool_receipt,
            )
            .await
            {
                break;
            }
            operator_coverage_synced_count += 1;
        }
        let _ = operator_coverage_synced_count;
    }
    signals.extend(extra_ms_signals);

    for sig in &signals {
        let matched_sub = req
            .pool
            .target_subscriptions
            .iter()
            .find(|sub| {
                sig.target_node_id
                    .to_ascii_lowercase()
                    .contains(&sub.to_ascii_lowercase())
            })
            .or_else(|| req.pool.target_subscriptions.first());
        if let Some(sub) = matched_sub {
            signals_by_sub.entry(sub.clone()).or_default().push(sig.clone());
        }
    }

    let mut evaluations: Vec<Value> = Vec::new();
    let mut ap15_findings_total = 0_usize;
    let mut ap15_alerts_delivered = 0_usize;
    let mut shadow_ai_hints: Vec<ShadowAiAgentAbuseHint> = Vec::new();
    let mut cloud_anomaly_hints: Vec<fdai_domain_core::unified_vuln_ontology_causality::CloudAnomalyAbuseHint> = Vec::new();

    for (sub_id, sub_sigs) in signals_by_sub {
        let prov_count = sub_sigs
            .iter()
            .filter(|s| {
                matches!(
                    s.kind,
                    ActivitySignalKind::UnapprovedAiResourceCreated
                        | ActivitySignalKind::UnauthorizedModelDeploymentBurst
                )
            })
            .count();
        let spike_max_z = sub_sigs
            .iter()
            .filter(|s| s.kind == ActivitySignalKind::AiEndpointUsageSpike)
            .map(|s| f64::from(s.anomaly_score_x100) / 100.0)
            .fold(0.0_f64, f64::max);

        if prov_count > 0 || spike_max_z >= 3.0 {
            let account_id = sub_sigs
                .iter()
                .map(|s| s.target_node_id.clone())
                .next()
                .unwrap_or_else(|| format!("aoai-{sub_id}"));
            let actor = sub_sigs
                .iter()
                .find(|s| s.kind == ActivitySignalKind::AiEndpointUsageSpike)
                .or_else(|| sub_sigs.first())
                .map(|s| s.actor_id.clone())
                .unwrap_or_else(|| String::from(actor_hint));
            shadow_ai_hints.push(ShadowAiAgentAbuseHint {
                account_id,
                actor_id: actor,
                model_deployments_count: prov_count.max(1),
                usage_z_score: if spike_max_z > 0.0 { spike_max_z } else { 3.5 },
                is_malicious_pattern: prov_count > 0 && spike_max_z >= 3.0,
                local_auth_enabled: true,
                public_exposed: true,
            });
        }

        // Hydrate from existing ledger topology (`nodes`, `edges`, policies) so periodic 5s
        // ARG pool cycles NEVER wipe out discovered RBAC/NSG/attack-path edges.
        let (mut snap, _hydrated) = super::models_and_ledger::hydrate_delta_snapshot_from_ledger(
            state,
            &sub_id,
            now_ms,
            sub_sigs,
        );
        if !req.allowed_regions.is_empty() {
            snap.allowed_regions = req.allowed_regions.clone();
        }
        snap.active_incident_coalesce_seconds =
            fdai_contracts::subscription_security::DEFAULT_ACTIVE_INCIDENT_COALESCE_SECONDS;
        for rec in records
            .iter()
            .filter(|r| r.subscription_id.eq_ignore_ascii_case(&sub_id))
            .take(64)
        {
            if let Some(existing) = snap
                .nodes
                .iter_mut()
                .find(|n| n.node_id.eq_ignore_ascii_case(&rec.resource_id))
            {
                if !rec.location.is_empty() {
                    existing.location = rec.location.clone();
                }
                if !rec.sku_name.is_empty() {
                    existing.sku_tier = rec.sku_name.clone();
                }
                if rec.estimated_hourly_cost_cents > 0 {
                    existing.estimated_hourly_cost_cents = rec.estimated_hourly_cost_cents;
                }
                continue;
            }
            let kind = if rec.resource_type.contains("cognitiveservices") {
                SecurityNodeKind::AiEndpoint
            } else if rec.resource_type.contains("containerservice") {
                SecurityNodeKind::ContainerCluster
            } else if rec.resource_type.contains("documentdb") {
                SecurityNodeKind::Database
            } else if rec.resource_type.contains("storage") {
                SecurityNodeKind::StorageAccount
            } else {
                SecurityNodeKind::ComputeWorkload
            };
            let name = rec
                .resource_id
                .rsplit('/')
                .next()
                .unwrap_or(&rec.resource_id);
            let mut node = SecurityNode::hardened_default(
                rec.resource_id.clone(),
                kind,
                rec.resource_type.clone(),
                "rg-arg-pool",
                name,
            );
            node.location = rec.location.clone();
            node.sku_tier = rec.sku_name.clone();
            node.estimated_hourly_cost_cents = rec.estimated_hourly_cost_cents;
            snap.nodes.push(node);
        }
        if snap.nodes.is_empty() {
            snap.nodes.push(SecurityNode::hardened_default(
                format!("sub-node-{sub_id}"),
                SecurityNodeKind::AiEndpoint,
                "Microsoft.CognitiveServices/accounts",
                "rg-arg-pool",
                format!("sub-{sub_id}"),
            ));
        }

        let inv_dsl = fdai_domain_core::subscription_security_shield::SecurityInvariantDsl::default();
        let sub_invs = fdai_domain_core::subscription_security_shield::evaluate_security_invariants(&inv_dsl, &snap);
        let mut sub_ca_hints = super::invariant_alert_bridge::build_cloud_anomaly_hints(&snap, &sub_invs);
        cloud_anomaly_hints.append(&mut sub_ca_hints);

        if let Ok(eval_resp) = evaluate_and_record(state, snap, None) {
            let ap15_cnt = eval_resp
                .assessment
                .attack_paths
                .iter()
                .filter(|p| p.signature_id == "AP-15")
                .count();
            let ap15_deliv = eval_resp
                .assessment
                .notifications
                .iter()
                .filter(|n| n.title_en.contains("[AP-15]") && n.should_deliver_now)
                .count();
            let ext_ap_cnt = eval_resp
                .assessment
                .attack_paths
                .iter()
                .filter(|p| {
                    p.signature_id
                        .strip_prefix("AP-")
                        .and_then(|n| n.parse::<u16>().ok())
                        .is_some_and(|n| (17..=30).contains(&n))
                })
                .count();
            let inv_deliv = eval_resp
                .assessment
                .notifications
                .iter()
                .filter(|n| n.dedup_key.starts_with("inv:") && n.should_deliver_now)
                .count();
            ap15_findings_total += ap15_cnt;
            ap15_alerts_delivered += ap15_deliv;
            evaluations.push(json!({
                "subscription_id": sub_id,
                "ap15_findings": ap15_cnt,
                "ap15_alerts_delivered": ap15_deliv,
                "extended_ap_findings": ext_ap_cnt,
                "invariant_alerts_delivered": inv_deliv,
                "invariant_violations_count": eval_resp.invariant_violations_count,
                "total_attack_paths": eval_resp.assessment.attack_paths.len(),
                "receipts": eval_resp.dispatch_receipts.len(),
            }));
        }
    }
    state.persist_checkpoint_if_configured();

    let mut operator_assessments_synced_count = 0_usize;
    for sub_id in req
        .pool
        .target_subscriptions
        .iter()
        .take(super::MAX_TRACKED_SUBSCRIPTIONS)
    {
        let maybe_assessment = state
            .ledger
            .read()
            .ok()
            .and_then(|g| g.assessments.get(sub_id).cloned());
        if let Some(assessment) = maybe_assessment {
            if !super::dynamic_rules_routes::sync_assessment_to_operator_if_configured(
                state,
                &assessment,
            )
            .await
            {
                break;
            }
            operator_assessments_synced_count += 1;
        }
    }
    let _ = operator_assessments_synced_count;

    let ontology_ev = UnifiedVulnLayerEvidence {
        shadow_ai_hints,
        cloud_anomaly_hints,
        crown_jewel_node: String::from("cj::tenant_budget_and_data"),
        ..UnifiedVulnLayerEvidence::default()
    };
    let distilled = distill_multilayer_vuln_to_ontology(&ontology_ev, TraversalBudget::new(8, 64, 32));
    let rung3 = evaluate_multilayer_distilled_causal_rung3(&distilled);
    let (pool_brier_ema, pool_h2_seq) = state
        .ledger
        .write()
        .map(|mut g| (g.hot_calibration.rolling_brier_ema, g.reserve_hot_ticket_block(1)))
        .unwrap_or((0.15, 1));
    let pool_hot =
        fdai_domain_core::unified_vuln_ontology_causality::evaluate_multilayer_ontology_causal_with_hot(
            &distilled,
            &rung3,
            pool_brier_ema,
            pool_h2_seq,
        );
    let mut operator_ontology_synced_count = 0_usize;
    for sub_id in req
        .pool
        .target_subscriptions
        .iter()
        .take(super::MAX_TRACKED_SUBSCRIPTIONS)
    {
        let pair = state.ledger.read().ok().and_then(|g| {
            g.ontology_causal_hot_summaries
                .get(sub_id)
                .cloned()
                .map(|s| (s, g.hot_causal_reports.get(sub_id).cloned()))
        });
        if let Some((ont_sum, hot_rep)) = pair {
            if !super::ontology_causal_hot_bridge::sync_ontology_hot_to_operator_if_configured(
                state,
                sub_id,
                &ont_sum,
                hot_rep.as_ref(),
            )
            .await
            {
                break;
            }
            operator_ontology_synced_count += 1;
        }
    }
    let top_interventions: Vec<Value> = rung3
        .ranked_interventions
        .iter()
        .take(5)
        .map(|r| {
            json!({
                "action_kind": r.action_kind,
                "risk_reduction_pct": r.risk_reduction_pct,
                "counterfactual_risk": r.counterfactual_risk,
            })
        })
        .collect();

    Ok(json!({
        "uami_workers_used": req.pool.identities.len(),
        "per_uami_record_counts": per_uami_counts,
        "total_change_records": records.len(),
        "total_activity_signals": signals.len(),
        "unnest_batches_count": unnest_batches.len(),
        "pg_unnest_persistence": pg_unnest_receipt,
        "operator_ontology_synced_count": operator_ontology_synced_count,
        "aoai_metrics_probed": aoai_targets_count,
        "aoai_metrics_uamis_used": aoai_metrics_uamis_used.len(),
        "ap15_findings_total": ap15_findings_total,
        "ap15_alerts_delivered": ap15_alerts_delivered,
        "multi_surface_signals_fused": multi_surface_signals_fused,
        "evaluations": evaluations,
        "ontology_distillation": {
            "entities_count": distilled.entities.len(),
            "edges_count": distilled.causal_edges.len(),
            "baseline_risk": rung3.baseline_risk,
            "ranked_interventions": top_interventions,
        },
        "hot_metacognition": {
            "awareness_ignited": pool_hot.hot_binding.awareness_ignited,
            "misrepresentation_blocked": pool_hot.hot_binding.misrepresentation_blocked,
            "tot_active": pool_hot.pre_reasoning.tot_active,
            "calibrated_confidence": pool_hot.hot_binding.calibrated_confidence,
            "adjusted_verdict": pool_hot.adjusted_verdict,
            "receipt_digest": pool_hot.hot_binding.receipt_digest,
            "invariants_hold": pool_hot.invariants_hold(),
        },
        "autonomy_mode": SHADOW_AUTONOMY_MODE,
        "requires_hil_approval": true,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::subscription_shield_gateway::build_subscription_shield_routes;
    use fdai_contracts::subscription_security::{
        ArgUamiIdentitySpec, SubscriptionSecuritySnapshot,
    };
    use fdai_http_runtime::axum::{
        extract::Query,
        response::IntoResponse,
        routing::{get, post},
        Router,
    };
    use fdai_http_runtime::http_body_util::{BodyExt, Full};
    use fdai_http_runtime::hyper::{body::Bytes, Method, Request};
    use fdai_http_runtime::hyper_util::{client::legacy::Client, rt::TokioExecutor};

    #[tokio::test]
    async fn live_http_gateway_collect_pool_triggers_ap15_alert_and_rung3_counterfactual()
    -> Result<(), String> {
        let sub = "00000000-0000-0000-0000-000000000099";
        let rid = format!(
            "/subscriptions/{sub}/resourceGroups/rg-shadow/providers/Microsoft.CognitiveServices/accounts/aoai-rogue"
        );
        let rid_dep = format!("{rid}/deployments/gpt-rogue-1");

        let mock_azure = Router::new()
            .route(
                "/imds/token",
                get(|Query(q): Query<BTreeMap<String, String>>| async move {
                    let cid = q.get("client_id").cloned().unwrap_or_default();
                    Json(json!({ "access_token": format!("tok-{cid}"), "expires_in": "3600" }))
                }),
            )
            .route(
                "/providers/Microsoft.ResourceGraph/resources",
                post({
                    let rid = rid.clone();
                    let rid_dep = rid_dep.clone();
                    move || {
                        let rid = rid.clone();
                        let rid_dep = rid_dep.clone();
                        async move {
                            Json(json!({
                                "data": [
                                    {
                                        "targetId": rid,
                                        "targetType": "microsoft.cognitiveservices/accounts",
                                        "changeType": "Create",
                                        "changeTime": "2026-12-07T02:00:00Z",
                                        "subscriptionId": sub
                                    },
                                    {
                                        "targetId": rid_dep,
                                        "targetType": "microsoft.cognitiveservices/accounts/deployments",
                                        "changeType": "Create",
                                        "changeTime": "2026-12-07T02:00:01Z",
                                        "subscriptionId": sub
                                    }
                                ]
                            }))
                            .into_response()
                        }
                    }
                }),
            )
            .route(
                "/subscriptions/{sub}/resourceGroups/{rg}/providers/Microsoft.CognitiveServices/accounts/{name}/providers/Microsoft.Insights/metrics",
                get(|| async {
                    Json(json!({
                        "value": [{
                            "name": { "value": "ProcessedPromptTokens" },
                            "timeseries": [{
                                "data": [
                                    {"total": 100.0},
                                    {"total": 110.0},
                                    {"total": 105.0},
                                    {"total": 98.0},
                                    {"total": 104.0},
                                    {"total": 120000.0}
                                ]
                            }]
                        }]
                    }))
                    .into_response()
                }),
            );

        let az_listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| e.to_string())?;
        let az_addr = az_listener.local_addr().map_err(|e| e.to_string())?;
        let az_srv = tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(az_listener, mock_azure).await;
        });

        let state = SubscriptionShieldGatewayState::new(Some(String::from("tok-pool-e2e")));
        let gw_app = build_subscription_shield_routes(state);
        let gw_listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| e.to_string())?;
        let gw_addr = gw_listener.local_addr().map_err(|e| e.to_string())?;
        let gw_srv = tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(gw_listener, gw_app).await;
        });

        let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build_http();

        // 1) Fail-closed without operator token
        let unauth = client
            .request(
                Request::builder()
                    .method(Method::GET)
                    .uri(format!(
                        "http://{gw_addr}/api/v1/security/subscription-shield/uami-pool-status"
                    ))
                    .body(Full::new(Bytes::new()))
                    .map_err(|e| e.to_string())?,
            )
            .await
            .map_err(|e| e.to_string())?;
        assert!(matches!(
            unauth.status(),
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN
        ));

        // 2) Authenticated status endpoint
        let st_resp = client
            .request(
                Request::builder()
                    .method(Method::GET)
                    .uri(format!(
                        "http://{gw_addr}/api/v1/security/subscription-shield/uami-pool-status"
                    ))
                    .header("x-fdai-operator-token", "tok-pool-e2e")
                    .body(Full::new(Bytes::new()))
                    .map_err(|e| e.to_string())?,
            )
            .await
            .map_err(|e| e.to_string())?;
        assert_eq!(st_resp.status(), StatusCode::OK);

        // 3) Full end-to-end collect-pool -> ARG + Metrics -> AP-15 Critical Alert + Rung-3
        let az_base = format!("http://{az_addr}");
        let body = json!({
            "pool": {
                "hub_subscription_id": "00000000-0000-0000-0000-000000000001",
                "identities": [
                    ArgUamiIdentitySpec {
                        name: String::from("uami-arg-00"),
                        client_id: String::from("11111111-1111-1111-1111-111111111100"),
                        hub_subscription_id: String::from("00000000-0000-0000-0000-000000000001"),
                    }
                ],
                "target_subscriptions": [sub],
                "delta_poll_interval_secs": 5,
                "max_requests_per_5s_per_uami": 14
            },
            "max_pages_per_worker": 1,
            "actor_id_hint": "spn-rogue-agent",
            "arm_base_override": az_base,
            "imds_override": format!("{az_base}/imds/token"),
            "allow_loopback_test": true
        });
        let resp = client
            .request(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!(
                        "http://{gw_addr}/api/v1/security/subscription-shield/collect-pool"
                    ))
                    .header("content-type", "application/json")
                    .header("x-fdai-operator-token", "tok-pool-e2e")
                    .body(Full::new(Bytes::from(body.to_string())))
                    .map_err(|e| e.to_string())?,
            )
            .await
            .map_err(|e| e.to_string())?;
        assert_eq!(resp.status(), StatusCode::OK);
        let raw = resp
            .into_body()
            .collect()
            .await
            .map_err(|e| e.to_string())?
            .to_bytes();
        let parsed: Value =
            fdai_http_runtime::serde_json::from_slice(&raw).map_err(|e| e.to_string())?;

        az_srv.abort();
        gw_srv.abort();

        assert_eq!(parsed["total_change_records"].as_u64(), Some(2));
        assert_eq!(parsed["unnest_batches_count"].as_u64(), Some(1));
        assert_eq!(parsed["aoai_metrics_probed"].as_u64(), Some(1));
        assert!(parsed["ap15_findings_total"].as_u64().unwrap_or(0) >= 1);
        assert!(parsed["ap15_alerts_delivered"].as_u64().unwrap_or(0) >= 1);
        assert!(parsed["ontology_distillation"]["entities_count"]
            .as_u64()
            .unwrap_or(0) >= 2);
        let interventions = parsed["ontology_distillation"]["ranked_interventions"]
            .as_array()
            .ok_or_else(|| String::from("missing ranked_interventions"))?;
        assert!(interventions
            .iter()
            .any(|v| v["action_kind"].as_str() == Some("do(revoke_agent_principal)")));
        Ok(())
    }

    #[tokio::test]
    async fn parallel_aoai_metrics_fanout_distributes_across_uamis_and_beats_sequential_latency()
    -> Result<(), String> {
        use fdai_http_runtime::axum::extract::Path as AxumPath;
        use std::sync::{Arc, Mutex};
        use std::time::{Duration, Instant};

        let sub = "00000000-0000-0000-0000-000000000088";
        let seen_metric_tokens: Arc<Mutex<BTreeSet<String>>> = Arc::new(Mutex::new(BTreeSet::new()));
        let seen_cl = seen_metric_tokens.clone();

        let mock_azure = Router::new()
            .route(
                "/imds/token",
                get(|Query(q): Query<BTreeMap<String, String>>| async move {
                    let cid = q.get("client_id").cloned().unwrap_or_default();
                    Json(json!({ "access_token": format!("tok-{cid}"), "expires_in": "3600" }))
                }),
            )
            .route(
                "/providers/Microsoft.ResourceGraph/resources",
                post(move || async move { Json(json!({ "data": [] })).into_response() }),
            )
            .route(
                "/subscriptions/{sub}/resourceGroups/{rg}/providers/Microsoft.CognitiveServices/accounts/{name}/providers/Microsoft.Insights/metrics",
                get(move |headers: HeaderMap, AxumPath((_sub, _rg, name)): AxumPath<(String, String, String)>| {
                    let seen_cl = seen_cl.clone();
                    async move {
                        if let Some(auth) = headers.get("authorization").and_then(|v| v.to_str().ok()) {
                            if let Ok(mut g) = seen_cl.lock() {
                                g.insert(auth.to_string());
                            }
                        }
                        tokio::time::sleep(Duration::from_millis(120)).await;
                        if name == "aoai-fail-5" {
                            return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error":"boom"})))
                                .into_response();
                        }
                        Json(json!({
                            "value": [{
                                "name": { "value": "AzureOpenAIRequests" },
                                "timeseries": [{
                                    "data": [
                                        {"total": 20.0},
                                        {"total": 22.0},
                                        {"total": 19.0},
                                        {"total": 21.0},
                                        {"total": 20.0},
                                        {"total": 40000.0}
                                    ]
                                }]
                            }]
                        }))
                        .into_response()
                    }
                }),
            );

        let az_listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| e.to_string())?;
        let az_addr = az_listener.local_addr().map_err(|e| e.to_string())?;
        let az_srv = tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(az_listener, mock_azure).await;
        });

        let state = SubscriptionShieldGatewayState::new(Some(String::from("tok-par-e2e")));
        let gw_app = build_subscription_shield_routes(state);
        let gw_listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| e.to_string())?;
        let gw_addr = gw_listener.local_addr().map_err(|e| e.to_string())?;
        let gw_srv = tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(gw_listener, gw_app).await;
        });

        let rids: Vec<String> = [
            "aoai-0", "aoai-1", "aoai-2", "aoai-3", "aoai-4", "aoai-fail-5",
        ]
        .iter()
        .map(|n| {
            format!(
                "/subscriptions/{sub}/resourceGroups/rg-ai/providers/Microsoft.CognitiveServices/accounts/{n}"
            )
        })
        .collect();
        let identities: Vec<ArgUamiIdentitySpec> = (0..3)
            .map(|i| ArgUamiIdentitySpec {
                name: format!("uami-par-{i}"),
                client_id: format!("11111111-1111-1111-1111-11111111110{i}"),
                hub_subscription_id: String::from("00000000-0000-0000-0000-000000000001"),
            })
            .collect();

        let az_base = format!("http://{az_addr}");
        let body = json!({
            "pool": {
                "hub_subscription_id": "00000000-0000-0000-0000-000000000001",
                "identities": identities,
                "target_subscriptions": [sub],
                "delta_poll_interval_secs": 5,
                "max_requests_per_5s_per_uami": 14
            },
            "max_pages_per_worker": 1,
            "aoai_metric_resource_ids": rids,
            "actor_id_hint": "spn-parallel-agent",
            "arm_base_override": az_base,
            "imds_override": format!("{az_base}/imds/token"),
            "allow_loopback_test": true
        });

        let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build_http();
        let t0 = Instant::now();
        let resp = client
            .request(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!(
                        "http://{gw_addr}/api/v1/security/subscription-shield/collect-pool"
                    ))
                    .header("content-type", "application/json")
                    .header("x-fdai-operator-token", "tok-par-e2e")
                    .body(Full::new(Bytes::from(body.to_string())))
                    .map_err(|e| e.to_string())?,
            )
            .await
            .map_err(|e| e.to_string())?;
        let elapsed = t0.elapsed();
        assert_eq!(resp.status(), StatusCode::OK);
        let raw = resp
            .into_body()
            .collect()
            .await
            .map_err(|e| e.to_string())?
            .to_bytes();
        let parsed: Value =
            fdai_http_runtime::serde_json::from_slice(&raw).map_err(|e| e.to_string())?;

        az_srv.abort();
        gw_srv.abort();

        assert!(
            elapsed < Duration::from_millis(600),
            "parallel JoinSet AOAI metrics fanout must beat sequential 720ms: took {:?}",
            elapsed
        );
        assert_eq!(parsed["aoai_metrics_probed"].as_u64(), Some(6));
        assert_eq!(
            parsed["total_activity_signals"].as_u64(),
            Some(5),
            "5 healthy AOAI endpoints must succeed even when 1 endpoint returns HTTP 500"
        );
        let distinct_tokens = seen_metric_tokens.lock().map_err(|e| e.to_string())?.len();
        assert_eq!(
            distinct_tokens, 3,
            "AOAI metric requests must round-robin across all 3 UAMI identities"
        );
        Ok(())
    }

    #[tokio::test]
    async fn pantheon_agents_and_shield_gateway_concurrent_parallel_stress_no_deadlock_or_crosstalk()
    -> Result<(), String> {
        use crate::conversation_tools::{
            AgentConversationToolRegistry, AgentToolStatus, TOOL_ANALYZE_VULN_CAUSALITY,
        };
        use crate::pantheon_control_loop::{
            assert_can_publish, PantheonAgent, PantheonEnvelope, PantheonEventBus,
            TOPIC_OBJECT_AUDIT, TOPIC_OBJECT_CHANGE, TOPIC_OBJECT_VERDICT,
        };

        let bus = PantheonEventBus::from_env();
        assert!(assert_can_publish(PantheonAgent::Huginn, TOPIC_OBJECT_CHANGE).is_ok());
        assert!(assert_can_publish(PantheonAgent::Forseti, TOPIC_OBJECT_CHANGE).is_err());
        assert!(assert_can_publish(PantheonAgent::Forseti, TOPIC_OBJECT_VERDICT).is_ok());
        assert!(assert_can_publish(PantheonAgent::Saga, TOPIC_OBJECT_AUDIT).is_ok());
        assert!(assert_can_publish(PantheonAgent::Huginn, TOPIC_OBJECT_AUDIT).is_err());

        let mut rx_verdict_a = bus.subscribe_verdicts();
        let mut rx_verdict_b = bus.subscribe_verdicts();
        for i in 0..4_u32 {
            let env = PantheonEnvelope {
                event_id: format!("ev-par-{i}"),
                correlation_id: format!("corr-{i}"),
                idempotency_key: format!("idem-{i}"),
                topic: String::from(TOPIC_OBJECT_VERDICT),
                publisher: String::from(PantheonAgent::Forseti.as_str()),
                emitted_at: String::from("2026-12-07T02:00:00Z"),
                payload: json!({ "idx": i, "tier": "t0", "gate_route": "shadow" }),
            };
            bus.publish(PantheonAgent::Forseti, TOPIC_OBJECT_VERDICT, env)?;
        }
        for i in 0..4_u32 {
            let a = rx_verdict_a.recv().await.map_err(|e| e.to_string())?;
            let b = rx_verdict_b.recv().await.map_err(|e| e.to_string())?;
            assert_eq!(a.event_id, format!("ev-par-{i}"));
            assert_eq!(b.event_id, format!("ev-par-{i}"));
        }

        let shared_state = SubscriptionShieldGatewayState::new(Some(String::from("tok-stress")));
        let registry = AgentConversationToolRegistry { initialized: true };
        let mut set = tokio::task::JoinSet::new();

        let agents = ["heimdall", "mimir", "odin", "tyr", "forseti", "bragi"];
        for (idx, ag) in agents.iter().enumerate() {
            let reg = registry.clone();
            let ag_name = (*ag).to_string();
            set.spawn(async move {
                let res = reg
                    .invoke(
                        ag_name.clone(),
                        String::from(TOOL_ANALYZE_VULN_CAUSALITY),
                        format!("cwe-89-sql-injection-worker-{idx}"),
                        format!("trace-par-{idx}"),
                    )
                    .await;
                if res.status != AgentToolStatus::Ok {
                    return Err(format!("agent {ag_name} failed"));
                }
                if res.facts.get("execution_authority").map(String::as_str) != Some("false") {
                    return Err(format!("agent {ag_name} violated read-only invariant"));
                }
                if res
                    .facts
                    .get("ontology_entities_distilled")
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(0)
                    == 0
                {
                    return Err(format!("agent {ag_name} returned 0 ontology entities"));
                }
                Ok::<(), String>(())
            });
        }

        for idx in 0..6_usize {
            let st = shared_state.clone();
            set.spawn(async move {
                let sub = format!("00000000-0000-0000-0000-00000000010{idx}");
                let mut snap = SubscriptionSecuritySnapshot::new(sub.clone(), 1_750_000_000_000);
                snap.nodes.push(SecurityNode::hardened_default(
                    format!("aoai-{idx}"),
                    SecurityNodeKind::AiEndpoint,
                    "Microsoft.CognitiveServices/accounts",
                    "rg-stress",
                    format!("aoai-{idx}"),
                ));
                snap.activity_signals.push(SecurityActivitySignal {
                    signal_id: format!("sig-prov-{idx}"),
                    event_time_ms: 1_750_000_000_000,
                    actor_id: format!("spn-agent-{idx}"),
                    target_node_id: format!("aoai-{idx}"),
                    kind: ActivitySignalKind::UnauthorizedModelDeploymentBurst,
                    anomaly_score_x100: 450,
                    detail: String::from("3 unauthorized llm models"),
                });
                snap.activity_signals.push(SecurityActivitySignal {
                    signal_id: format!("sig-spike-{idx}"),
                    event_time_ms: 1_750_000_001_000,
                    actor_id: format!("spn-agent-{idx}"),
                    target_node_id: format!("aoai-{idx}"),
                    kind: ActivitySignalKind::AiEndpointUsageSpike,
                    anomaly_score_x100: 510,
                    detail: String::from("z=5.10 token surge"),
                });
                let eval = evaluate_and_record(&st, snap, None)?;
                if eval.assessment.subscription_id != sub {
                    return Err(String::from("cross-subscription crosstalk detected"));
                }
                if !eval
                    .assessment
                    .attack_paths
                    .iter()
                    .any(|p| p.signature_id == "AP-15")
                {
                    return Err(format!("AP-15 missing under concurrent load for {sub}"));
                }
                Ok(())
            });
        }

        let mut completed = 0_usize;
        while let Some(res) = set.join_next().await {
            res.map_err(|e| e.to_string())??;
            completed += 1;
        }
        assert_eq!(completed, 12, "all 12 parallel tasks must complete without deadlock");
        Ok(())
    }

    #[tokio::test]
    async fn collect_pool_evaluates_40_subscriptions_across_20_uamis_and_detects_aoai_creations()
    -> Result<(), String> {
        let mock_azure = Router::new()
            .route(
                "/imds/token",
                get(|Query(q): Query<BTreeMap<String, String>>| async move {
                    let cid = q.get("client_id").cloned().unwrap_or_default();
                    Json(json!({ "access_token": format!("tok-{cid}"), "expires_in": "3600" }))
                }),
            )
            .route(
                "/providers/Microsoft.ResourceGraph/resources",
                post(|Json(body): Json<Value>| async move {
                    let subs = body
                        .get("subscriptions")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default();
                    let mut rows = Vec::new();
                    for sub_val in subs {
                        let sub = sub_val.as_str().unwrap_or_default();
                        let acct = format!(
                            "/subscriptions/{sub}/resourceGroups/rg-ai/providers/Microsoft.CognitiveServices/accounts/aoai-{sub}"
                        );
                        let dep = format!("{acct}/deployments/gpt-4o-mini");
                        rows.push(json!({
                            "targetId": acct,
                            "targetType": "microsoft.cognitiveservices/accounts",
                            "changeType": "Create",
                            "changeTime": "2026-12-08T10:00:00Z",
                            "subscriptionId": sub,
                            "changedBy": "spn-40sub-test"
                        }));
                        rows.push(json!({
                            "targetId": dep,
                            "targetType": "microsoft.cognitiveservices/accounts/deployments",
                            "changeType": "Create",
                            "changeTime": "2026-12-08T10:00:02Z",
                            "subscriptionId": sub,
                            "changedBy": "spn-40sub-test"
                        }));
                    }
                    Json(json!({ "data": rows }))
                }),
            );
        let mock_listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| e.to_string())?;
        let mock_addr = mock_listener.local_addr().map_err(|e| e.to_string())?;
        let mock_srv = tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(mock_listener, mock_azure).await;
        });

        let state = SubscriptionShieldGatewayState::new(Some(String::from("test-op-40sub")));
        let app = build_subscription_shield_routes(state.clone());
        let gw_listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| e.to_string())?;
        let gw_addr = gw_listener.local_addr().map_err(|e| e.to_string())?;
        let gw_srv = tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(gw_listener, app).await;
        });

        let identities: Vec<ArgUamiIdentitySpec> = (1..=20)
            .map(|i| ArgUamiIdentitySpec {
                name: format!("fdai-arg-reader-{i:02}"),
                client_id: format!("11111111-1111-1111-1111-{i:012}"),
                hub_subscription_id: String::from("00000000-0000-0000-0000-000000000001"),
            })
            .collect();
        let target_subscriptions: Vec<String> = (1..=40)
            .map(|i| format!("22222222-2222-2222-2222-{i:012}"))
            .collect();

        let body = json!({
            "pool": {
                "hub_subscription_id": "00000000-0000-0000-0000-000000000001",
                "identities": identities,
                "target_subscriptions": target_subscriptions,
                "delta_poll_interval_secs": 5,
                "max_requests_per_5s_per_uami": 14
            },
            "arm_base_override": format!("http://{mock_addr}"),
            "imds_override": format!("http://{mock_addr}/imds/token"),
            "allow_loopback_test": true
        });

        let client = Client::builder(TokioExecutor::new()).build_http::<Full<Bytes>>();
        let req = Request::builder()
            .method(Method::POST)
            .uri(format!(
                "http://{gw_addr}/api/v1/security/subscription-shield/collect-pool"
            ))
            .header("content-type", "application/json")
            .header(super::super::HEADER_OPERATOR_TOKEN, "test-op-40sub")
            .body(Full::new(Bytes::from(
                fdai_http_runtime::serde_json::to_vec(&body).map_err(|e| e.to_string())?,
            )))
            .map_err(|e| e.to_string())?;
        let resp = client.request(req).await.map_err(|e| e.to_string())?;
        assert_eq!(resp.status(), StatusCode::OK);
        let raw = resp
            .into_body()
            .collect()
            .await
            .map_err(|e| e.to_string())?
            .to_bytes();
        let parsed: Value =
            fdai_http_runtime::serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
        assert_eq!(parsed["uami_workers_used"], 20);
        assert_eq!(parsed["total_change_records"], 80);
        assert_eq!(
            parsed["evaluations"].as_array().map(Vec::len),
            Some(40),
            "all 40 subscriptions must be evaluated"
        );
        assert!(parsed["pg_unnest_persistence"]["status"].is_string());

        let st_req = Request::builder()
            .method(Method::GET)
            .uri(format!(
                "http://{gw_addr}/api/v1/security/subscription-shield/uami-pool-status"
            ))
            .header(super::super::HEADER_OPERATOR_TOKEN, "test-op-40sub")
            .body(Full::new(Bytes::new()))
            .map_err(|e| e.to_string())?;
        let st_resp = client.request(st_req).await.map_err(|e| e.to_string())?;
        assert_eq!(st_resp.status(), StatusCode::OK);
        let st_raw = st_resp
            .into_body()
            .collect()
            .await
            .map_err(|e| e.to_string())?
            .to_bytes();
        let st_json: Value =
            fdai_http_runtime::serde_json::from_slice(&st_raw).map_err(|e| e.to_string())?;
        assert!(st_json["scheduler"].is_object());

        gw_srv.abort();
        mock_srv.abort();
        Ok(())
    }
}
