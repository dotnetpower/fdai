//! Unified Ontology Distillation × Pearl Rung-3 Causal Inference × Higher-Order Thought (HOT)
//! Metacognition Bridge for `subscription_shield_gateway`.
//!
//! Ensures EVERY subscription evaluation path (`/evaluate`, `/project-azure`, `/collect-live`,
//! `/eventgrid-delta`, `/ingest-multi-surface` [ARTEX INV-12..15], `/collect-pool` [20-UAMI
//! Open-World INV-07..11]) automatically:
//! 1. Distills Shadow-AI, Cost/Stealth (`INV-07..11`), and Agentic Kill-Chain (`INV-12..15`)
//!    evidence into canonical ontology entities (`ShadowAiDeployment`, `LlmUsageBurst`,
//!    `CloudZeroDayAnomaly`, `AgenticKillchainEvent`).
//! 2. Evaluates Pearl Rung-3 `do()` counterfactual interventions over the distilled causal DAG.
//! 3. Binds second-order HOT metacognition (`higher_order_monitor`) + updates the subscription's
//!    `AzureResourceHotCausalReportContract` in `ShieldLedger` (`hot_causal_reports`).
//! 4. Pushes `ontology_causal_hot` + `hot_causal_report` to `operator-service` via bounded
//!    SSRF-guarded async HTTP sync after releasing all ledger locks.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_contracts::azure_resource_hot_causal::AzureResourceHotCausalReportContract;
use fdai_contracts::subscription_security::SubscriptionSecuritySnapshot;
use fdai_contracts::vuln_proof_contract::TraversalBudget;
use fdai_domain_core::azure_resource_hot_causal_shield::{
    evaluate_azure_resource_hot_causal_shield, AzureResourceHotCausalInput,
};
use fdai_domain_core::higher_order_monitor::{
    HotDomainCalibrationState, NegativeConformanceLedger,
};
use fdai_domain_core::subscription_security_shield::InvariantViolationRecord;
use fdai_domain_core::unified_vuln_ontology_causality::{
    distill_multilayer_vuln_to_ontology, evaluate_multilayer_distilled_causal_rung3,
    evaluate_multilayer_ontology_causal_with_hot, UnifiedVulnLayerEvidence,
};
use fdai_http_runtime::serde::{Deserialize, Serialize};
use fdai_http_runtime::serde_json::json;

use super::SubscriptionShieldGatewayState;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DistilledCausalInterventionSummary {
    pub target_node: String,
    pub layer: String,
    pub action_kind: String,
    pub risk_reduction_pct_x100: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubscriptionOntologyCausalHotSummary {
    pub subscription_id: String,
    pub entities_count: usize,
    pub entity_kinds: Vec<String>,
    pub causal_edges_count: usize,
    pub layers_present: Vec<String>,
    pub rung3_baseline_risk_x1000: u64,
    pub rung3_top_interventions: Vec<DistilledCausalInterventionSummary>,
    pub hot_awareness_ignited: bool,
    pub hot_misrepresentation_blocked: bool,
    pub hot_tot_active: bool,
    pub hot_s1_confidence_x1000: u64,
    pub hot_calibrated_confidence_x1000: u64,
    pub hot_convergence_x1000: u64,
    pub hot_adjusted_verdict: String,
    pub hot_receipt_digest: String,
    pub hot_shield_predictions_count: usize,
    pub hot_shield_ignited_count: usize,
    pub execution_authority: bool,
    pub self_reward_zero: bool,
    pub phenomenal_consciousness_proven: bool,
}

#[inline]
fn to_milli_u64(v: f64) -> u64 {
    if !v.is_finite() || v <= 0.0 {
        0
    } else {
        (v * 1000.0).round() as u64
    }
}

#[inline]
fn to_centi_u64(v: f64) -> u64 {
    if !v.is_finite() || v <= 0.0 {
        0
    } else {
        (v * 100.0).round() as u64
    }
}

/// Pure-Rust evaluation of Ontology Distillation -> Pearl Rung-3 -> HOT Metacognition +
/// Azure Resource HOT Causal Shield over a subscription snapshot & its `INV-01..15` records.
#[must_use]
pub(super) fn evaluate_snapshot_ontology_causal_and_hot(
    snapshot: &SubscriptionSecuritySnapshot,
    invariants: &[InvariantViolationRecord],
    calibration: &mut HotDomainCalibrationState,
    negative_ledger: &NegativeConformanceLedger,
    h2_seq: u64,
) -> (
    SubscriptionOntologyCausalHotSummary,
    Option<AzureResourceHotCausalReportContract>,
) {
    let ev = UnifiedVulnLayerEvidence::from_snapshot_and_invariants(
        snapshot,
        invariants,
        format!("cj::sub::{}", snapshot.subscription_id),
    );
    let distilled = distill_multilayer_vuln_to_ontology(&ev, TraversalBudget::new(8, 64, 32));
    let rung3 = evaluate_multilayer_distilled_causal_rung3(&distilled);
    let brier_ema = calibration.rolling_brier_ema;
    let hot = evaluate_multilayer_ontology_causal_with_hot(&distilled, &rung3, brier_ema, h2_seq);

    let now_u64 = u64::try_from(snapshot.observed_at_ms.max(0)).unwrap_or(0);
    let hot_input = AzureResourceHotCausalInput::from_snapshot(snapshot.clone(), now_u64);
    let hot_report = evaluate_azure_resource_hot_causal_shield(&hot_input, calibration, negative_ledger);
    let valid_hot_report = if hot_report.invariants_hold() {
        Some(hot_report)
    } else {
        None
    };

    let mut entity_kinds: Vec<String> = distilled
        .entities
        .iter()
        .map(|e| e.entity_kind.clone())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    entity_kinds.sort();

    let top_interventions = rung3
        .ranked_interventions
        .iter()
        .take(5)
        .map(|r| DistilledCausalInterventionSummary {
            target_node: r.target_node.clone(),
            layer: r.layer.clone(),
            action_kind: r.action_kind.clone(),
            risk_reduction_pct_x100: to_centi_u64(r.risk_reduction_pct),
        })
        .collect();

    let summary = SubscriptionOntologyCausalHotSummary {
        subscription_id: snapshot.subscription_id.clone(),
        entities_count: distilled.entities.len(),
        entity_kinds,
        causal_edges_count: distilled.causal_edges.len(),
        layers_present: distilled.layers_present,
        rung3_baseline_risk_x1000: to_milli_u64(rung3.baseline_risk),
        rung3_top_interventions: top_interventions,
        hot_awareness_ignited: hot.hot_binding.awareness_ignited,
        hot_misrepresentation_blocked: hot.hot_binding.misrepresentation_blocked,
        hot_tot_active: hot.pre_reasoning.tot_active,
        hot_s1_confidence_x1000: to_milli_u64(hot.hot_binding.s1_claimed_confidence),
        hot_calibrated_confidence_x1000: to_milli_u64(hot.hot_binding.calibrated_confidence),
        hot_convergence_x1000: to_milli_u64(hot.hot_binding.recurrent_convergence),
        hot_adjusted_verdict: hot.adjusted_verdict,
        hot_receipt_digest: hot.hot_binding.receipt_digest,
        hot_shield_predictions_count: valid_hot_report
            .as_ref()
            .map_or(0, |r| r.predictions.len()),
        hot_shield_ignited_count: valid_hot_report
            .as_ref()
            .map_or(0, |r| r.ignited_predictions_count),
        execution_authority: false,
        self_reward_zero: hot.self_reward == 0.0,
        phenomenal_consciousness_proven: false,
    };

    (summary, valid_hot_report)
}

/// Best-effort bounded (3s timeout) Core -> Operator push sync for `ontology_causal_hot` summary
/// and optional `AzureResourceHotCausalReportContract`. Must be invoked ONLY after releasing
/// write locks on `state.ledger`.
pub(super) async fn sync_ontology_hot_to_operator_if_configured(
    state: &SubscriptionShieldGatewayState,
    subscription_id: &str,
    summary: &SubscriptionOntologyCausalHotSummary,
    hot_report: Option<&AzureResourceHotCausalReportContract>,
) -> bool {
    let Some(base_url) = state.operator_sync_base_url.as_deref() else {
        return false;
    };
    if !super::dynamic_rules_routes::is_safe_operator_sync_base_url(base_url)
        || !super::models_and_ledger::is_valid_subscription_id(subscription_id)
    {
        return false;
    }
    let Some(token) = state.operator_control_token.as_deref() else {
        return false;
    };
    let https = fdai_http_runtime::hyper_rustls::HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_or_http()
        .enable_http1()
        .build();
    let client: fdai_http_runtime::hyper_util::client::legacy::Client<
        _,
        fdai_http_runtime::http_body_util::Full<fdai_http_runtime::hyper::body::Bytes>,
    > = fdai_http_runtime::hyper_util::client::legacy::Client::builder(
        fdai_http_runtime::hyper_util::rt::TokioExecutor::new(),
    )
    .build(https);

    let base = base_url.trim_end_matches('/');
    let mut synced_any = false;

    let ont_payload = json!({
        "subscription_id": subscription_id,
        "ontology_causal_hot": summary,
    });
    if let Ok(req) = fdai_http_runtime::hyper::Request::builder()
        .method(fdai_http_runtime::hyper::Method::POST)
        .uri(format!(
            "{base}/api/v1/operator/security/subscription-shield/ontology-hot/sync"
        ))
        .header(super::HEADER_OPERATOR_TOKEN, token)
        .header("content-type", "application/json")
        .body(fdai_http_runtime::http_body_util::Full::new(
            fdai_http_runtime::hyper::body::Bytes::from(ont_payload.to_string()),
        ))
    {
        if let Ok(Ok(resp)) =
            tokio::time::timeout(std::time::Duration::from_secs(3), client.request(req)).await
        {
            if resp.status().is_success() {
                synced_any = true;
            }
        }
    }

    if let Some(rep) = hot_report {
        if let Ok(rep_body) = fdai_http_runtime::serde_json::to_string(rep) {
            if let Ok(req) = fdai_http_runtime::hyper::Request::builder()
                .method(fdai_http_runtime::hyper::Method::POST)
                .uri(format!(
                    "{base}/api/v1/operator/security/subscription-shield/hot-causal/sync"
                ))
                .header(super::HEADER_OPERATOR_TOKEN, token)
                .header("content-type", "application/json")
                .body(fdai_http_runtime::http_body_util::Full::new(
                    fdai_http_runtime::hyper::body::Bytes::from(rep_body),
                ))
            {
                if let Ok(Ok(resp)) =
                    tokio::time::timeout(std::time::Duration::from_secs(3), client.request(req))
                        .await
                {
                    if resp.status().is_success() {
                        synced_any = true;
                    }
                }
            }
        }
    }

    if persist_shield_ontology_to_pg_if_configured(subscription_id, summary).await {
        synced_any = true;
    }

    synced_any
}

async fn persist_shield_ontology_to_pg_if_configured(
    subscription_id: &str,
    summary: &SubscriptionOntologyCausalHotSummary,
) -> bool {
    let Ok(dsn) = std::env::var("FDAI_DATABASE_URL").or_else(|_| std::env::var("FDAI_STATE_STORE_DSN")) else {
        return false;
    };
    let Ok(cfg) = fdai_http_runtime::pg_adapter::PgConnectionConfig::from_dsn(dsn.trim()) else {
        return false;
    };
    let Ok(mut client) = fdai_http_runtime::pg_adapter::PgWireClient::connect(&cfg).await else {
        return false;
    };
    let now_iso = fdai_http_runtime::format_utc_rfc3339_now();
    let posture_id = format!("shield:posture:{subscription_id}");
    let props = json!({
        "name": format!("Subscription Shield Posture ({subscription_id})"),
        "subscription_id": subscription_id,
        "entities_count": summary.entities_count,
        "entity_kinds": summary.entity_kinds,
        "causal_edges_count": summary.causal_edges_count,
        "layers_present": summary.layers_present,
        "rung3_baseline_risk_x1000": summary.rung3_baseline_risk_x1000,
        "hot_adjusted_verdict": summary.hot_adjusted_verdict,
        "hot_awareness_ignited": summary.hot_awareness_ignited,
        "hot_misrepresentation_blocked": summary.hot_misrepresentation_blocked,
        "hot_receipt_digest": summary.hot_receipt_digest,
        "observed_at": now_iso,
        "execution_authority": false,
        "self_reward": 0.0,
    });
    let pid_q = fdai_http_runtime::pg_adapter::pg_quote_literal(&posture_id);
    let props_q = fdai_http_runtime::pg_adapter::pg_quote_literal(&props.to_string());
    let sub_q = fdai_http_runtime::pg_adapter::pg_quote_literal(subscription_id);
    let sql = format!(
        "INSERT INTO ontology_resource (id, object_type, properties, created_at, updated_at) \
         VALUES ({pid_q}, 'SecurityPosture', {props_q}::jsonb, NOW(), NOW()) \
         ON CONFLICT (id) DO UPDATE SET properties = EXCLUDED.properties, updated_at = NOW(); \
         INSERT INTO ontology_link (link_type, from_id, to_id, properties) \
         SELECT 'protects_scope', {pid_q}, r.id, '{{}}'::jsonb \
         FROM ontology_resource r \
         WHERE r.object_type = 'Resource' \
           AND (COALESCE(r.properties->'properties'->>'subscriptionId', '') = {sub_q} OR r.id LIKE 'scope-%') \
         ORDER BY CASE WHEN COALESCE(r.properties->'properties'->>'subscriptionId', '') = {sub_q} THEN 0 ELSE 1 END, r.updated_at DESC \
         LIMIT 1 \
         ON CONFLICT (from_id, link_type, to_id) DO NOTHING;"
    );
    let mut ok = client.simple_query(&sql).await.is_ok();
    for inter in summary.rung3_top_interventions.iter().take(5) {
        let edge_rec = fdai_http_runtime::pg_adapter::temporal_causal_pg::BitemporalTopologyEdgeRecord {
            subscription_id: subscription_id.to_string(),
            source_ref: posture_id.clone(),
            relation_type: String::from("shield_intervention_targets"),
            target_ref: inter.target_node.clone(),
            weight: ((inter.risk_reduction_pct_x100 as f64) / 10_000.0).clamp(0.05, 1.0),
            unless_inhibitors_json: json!([inter.action_kind]).to_string(),
            graph_generation: 1,
            valid_from_iso: now_iso.clone(),
        };
        if let Ok(esql) = fdai_http_runtime::pg_adapter::temporal_causal_pg::build_insert_bitemporal_topology_edge_sql(&edge_rec) {
            if client.simple_query(&esql).await.is_ok() {
                ok = true;
            }
        }
    }
    if summary.hot_awareness_ignited || summary.rung3_baseline_risk_x1000 >= 500 {
        let _ = crate::operational_alert_dispatcher::dispatch_operational_alert(
            Some(&mut client),
            crate::operational_alert_dispatcher::OperationalAlertEvent {
                source: String::from("subscription_shield_gateway"),
                alert_kind: String::from("shield_attack_path"),
                severity: if summary.rung3_baseline_risk_x1000 >= 800 || summary.hot_misrepresentation_blocked {
                    crate::operational_alert_dispatcher::AlertSeverity::Critical
                } else {
                    crate::operational_alert_dispatcher::AlertSeverity::High
                },
                subscription_id: subscription_id.to_string(),
                resource_id: posture_id,
                title: format!(
                    "Subscription Shield Risk ({:.1}% baseline, {} entities)",
                    (summary.rung3_baseline_risk_x1000 as f64) / 10.0,
                    summary.entities_count
                ),
                summary: format!(
                    "verdict={} layers={:?} hot_ignited={} misrep_blocked={}",
                    summary.hot_adjusted_verdict,
                    summary.layers_present,
                    summary.hot_awareness_ignited,
                    summary.hot_misrepresentation_blocked
                ),
                recommended_guard: summary.rung3_top_interventions.first().map(|i| i.action_kind.clone()),
                evidence_digest: summary.hot_receipt_digest.clone(),
                observed_at: now_iso,
            },
        )
        .await;
    }
    let _ = client.terminate().await;
    ok
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::subscription_shield_gateway::evaluate_and_record;
    use fdai_contracts::subscription_security::{
        ActivitySignalKind, SecurityActivitySignal, SecurityNode, SecurityNodeKind,
    };

    #[test]
    fn evaluate_and_record_distills_artex_and_cost_invariants_into_ontology_rung3_and_hot()
    -> Result<(), String> {
        let state = SubscriptionShieldGatewayState::new(Some(String::from("tok-ont-hot")));
        let sub = "00000000-0000-0000-0000-000000000808";
        let mut snap = SubscriptionSecuritySnapshot::new(sub, 1_750_000_000_000);
        let mut gpu = SecurityNode::hardened_default(
            "vm-gpu-rogue-1",
            SecurityNodeKind::ComputeWorkload,
            "Microsoft.Compute/virtualMachines",
            "rg-ai-rogue",
            "vm-gpu-rogue-1",
        );
        gpu.sku_tier = String::from("Standard_ND96isr_H100_v5");
        gpu.estimated_hourly_cost_cents = 980_000;
        gpu.location = String::from("brazilsouth");
        snap.allowed_regions = vec![String::from("koreacentral")];
        snap.nodes.push(gpu);
        snap.activity_signals.push(SecurityActivitySignal {
            signal_id: String::from("sig-artex-xpia-1"),
            event_time_ms: 1_750_000_000_000,
            actor_id: String::from("spn-artex-rogue"),
            target_node_id: String::from("vm-gpu-rogue-1"),
            kind: ActivitySignalKind::TaintedIndirectExfilAttempt,
            anomaly_score_x100: 550,
            detail: String::from("artex 2-hop XPIA exfil + H100 cost spike"),
        });

        let resp = evaluate_and_record(&state, snap, None)?;
        let ont = resp
            .ontology_causal_hot
            .as_ref()
            .ok_or_else(|| String::from("ontology_causal_hot must be populated"))?;
        assert!(ont.entities_count >= 2);
        assert!(ont.entity_kinds.iter().any(|k| k == "CloudZeroDayAnomaly"));
        assert!(ont.entity_kinds.iter().any(|k| k == "AgenticKillchainEvent"));
        assert!(ont.rung3_baseline_risk_x1000 > 0);
        assert!(!ont.rung3_top_interventions.is_empty());
        assert!(ont.hot_awareness_ignited);
        assert!(!ont.hot_misrepresentation_blocked);
        assert!(!ont.execution_authority);
        assert!(ont.self_reward_zero);
        assert!(!ont.phenomenal_consciousness_proven);

        // Verify HOT report & ontology summary survive checkpoint export/import across restart
        {
            let guard = state.ledger.read().map_err(|_| String::from("poisoned"))?;
            assert!(guard.hot_causal_reports.contains_key(sub));
            assert!(guard.ontology_causal_hot_summaries.contains_key(sub));
        }
        let cp_json = state.export_ledger_checkpoint_json()?;
        let restored = SubscriptionShieldGatewayState::new(Some(String::from("tok-ont-hot")));
        let restored_count = restored.import_ledger_checkpoint_json(&cp_json)?;
        assert!(restored_count >= 1);
        let r_guard = restored.ledger.read().map_err(|_| String::from("poisoned"))?;
        assert!(r_guard.hot_causal_reports.contains_key(sub));
        let r_ont = r_guard
            .ontology_causal_hot_summaries
            .get(sub)
            .ok_or_else(|| String::from("ontology summary lost across restart"))?;
        assert!(r_ont.hot_awareness_ignited);
        assert_eq!(r_ont.entities_count, ont.entities_count);
        Ok(())
    }
}
