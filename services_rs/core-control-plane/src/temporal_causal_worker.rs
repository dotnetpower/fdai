// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust Temporal-Causal Inference, Two-Layer RCA, Horizontal Preventive Gap Abduction,
//! and HOT Two-Phase Forecast Pre-Registration -> External Settlement Closed-Loop Worker.
//!
//! Strictly read-only & non-executing (`execution_authority = false`, `self_reward = 0.0`,
//! `phenomenal_consciousness_proven = false`):
//! 1. Compares the telemetry of the last day (`temporal_causal_pairs`) and replaces the stored
//!    evidence with the results (`temporal_causal_hypothesis_links`).
//! 2. Diagnoses the largest current symptom with `diagnose_azure_incident_two_layer`. The result is
//!    shown to the operator. It is a statistical hint, so it raises no alert.
//! 3. Runs `abduce_horizontal_preventive_gaps` over the observed inventory and persists gaps into
//!    `preventive_guard_gaps`.
//! 4. Settles open Higher-Order Thought (HOT) forecast tickets against independent external
//!    observations (`settle_post_step` -> `hot_domain_calibration_state`).

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use crate::temporal_causal_pairs as pairs;
use fdai_domain_core::assurance_twin_core::{
    build_twin_preregistration_ticket, TwinBranchOutcome,
};
use fdai_domain_core::causal_ontology::ConformalInterval;
use fdai_domain_core::higher_order_monitor::{
    ExternalSettlementMeasurement, HotDomainCalibrationState,
};
use fdai_domain_core::temporal_causal::{
    abduce_horizontal_preventive_gaps, build_azure_failure_ontology_graph,
    diagnose_azure_incident_two_layer, AzureFailureClass, AzureResourceInventoryItem,
};
use fdai_http_runtime::axum::{
    extract::State,
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use fdai_http_runtime::format_utc_rfc3339_now;
use fdai_http_runtime::pg_adapter::temporal_causal_pg::{
    build_fetch_hot_calibration_state_sql, build_insert_hot_forecast_ticket_sql,
    build_settle_hot_forecast_ticket_sql,
    build_upsert_hot_calibration_state_sql, build_upsert_preventive_guard_gap_sql,
    HotCalibrationStateRecord, HotForecastTicketRecord,
    PreventiveGuardGapRecord,
};
use fdai_http_runtime::pg_adapter::{PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde::Serialize;
use fdai_http_runtime::serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::RwLock;

const DEFAULT_CAUSAL_WORKER_INTERVAL_SECS: u64 = 300;
const MIN_CAUSAL_WORKER_INTERVAL_SECS: u64 = 60;
const LATEST_RCA: &str = "temporal-causal:latest-rca";

#[derive(Clone, Debug, Serialize, Default)]
pub struct TemporalCausalWorkerSnapshot {
    pub enabled: bool,
    pub running: bool,
    pub execution_authority: bool,
    pub self_reward: f64,
    pub phenomenal_consciousness_proven: bool,
    pub interval_secs: u64,
    pub last_run_at: Option<String>,
    pub total_cycles: u64,
    pub causal_edges_evaluated: usize,
    pub causal_edges_persisted: usize,
    pub causal_hypotheses_distilled: usize,
    /// Measured series and pairs beyond the limits of one pass.
    pub series_omitted: usize,
    pub pairs_omitted: usize,
    pub preventive_gaps_persisted: usize,
    pub tickets_settled: usize,
    pub last_two_layer_rca_abstained: bool,
    pub last_error: Option<String>,
}

#[derive(Clone)]
pub struct TemporalCausalWorkerState {
    enabled: bool,
    database_url: Option<String>,
    interval_secs: u64,
    in_flight: Arc<AtomicBool>,
    snapshot: Arc<RwLock<TemporalCausalWorkerSnapshot>>,
}

struct WorkerFlagGuard<'a>(&'a AtomicBool);
impl Drop for WorkerFlagGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

fn current_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

fn restore_hot_calibration_from_row(
    cal: &mut HotDomainCalibrationState,
    row: &[Option<String>],
) {
    if let Some(b) = row
        .get(1)
        .and_then(|c| c.as_deref())
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|v| v.is_finite() && (0.0..=1.0).contains(v))
    {
        cal.rolling_brier_ema = b;
    }
    if let Some(drift) = row
        .get(2)
        .and_then(|c| c.as_deref())
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|v| v.is_finite() && (0.0..=1.0).contains(v))
    {
        cal.last_calibration_drift = drift;
    }
    cal.total_settlements = row
        .get(3)
        .and_then(|c| c.as_deref())
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    cal.total_hot_vetoes = row
        .get(4)
        .and_then(|c| c.as_deref())
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    cal.zero_gain_streak = row
        .get(5)
        .and_then(|c| c.as_deref())
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(0);
    cal.blind_repeat_streak = row
        .get(6)
        .and_then(|c| c.as_deref())
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(0);
}

impl TemporalCausalWorkerState {
    #[must_use]
    pub fn from_env() -> Self {
        let enabled = fdai_contracts::runtime_settings::var("FDAI_CAUSAL_WORKER_ENABLED")
            .ok()
            .map(|v| !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "false" | "off" | "no"))
            .unwrap_or(true);
        let database_url = std::env::var("FDAI_DATABASE_URL")
            .ok()
            .or_else(|| std::env::var("FDAI_STATE_STORE_DSN").ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let interval_secs = fdai_contracts::runtime_settings::var("FDAI_CAUSAL_WORKER_INTERVAL_SECS")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .unwrap_or(DEFAULT_CAUSAL_WORKER_INTERVAL_SECS)
            .max(MIN_CAUSAL_WORKER_INTERVAL_SECS);
        let snap = TemporalCausalWorkerSnapshot {
            enabled: enabled && database_url.is_some(),
            running: false,
            execution_authority: false,
            self_reward: 0.0,
            phenomenal_consciousness_proven: false,
            interval_secs,
            ..TemporalCausalWorkerSnapshot::default()
        };
        Self {
            enabled,
            database_url,
            interval_secs,
            in_flight: Arc::new(AtomicBool::new(false)),
            snapshot: Arc::new(RwLock::new(snap)),
        }
    }

    pub fn spawn_background_loop(&self) {
        if !self.enabled
            || self.database_url.is_none()
            || tokio::runtime::Handle::try_current().is_err()
        {
            return;
        }
        let st = self.clone();
        let interval = Duration::from_secs(self.interval_secs);
        crate::keep_running::keep_running("temporal-causal-worker", move || {
            let st = st.clone();
            async move {
            tokio::time::sleep(Duration::from_secs(20)).await;
            let _ = st.run_cycle_once().await;
            let mut ticker = tokio::time::interval(interval);
            ticker.tick().await;
            loop {
                ticker.tick().await;
                let _ = st.run_cycle_once().await;
            }
        }
        });
    }

    pub async fn run_cycle_once(&self) -> TemporalCausalWorkerSnapshot {
        if self
            .in_flight
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return self.snapshot.read().await.clone();
        }
        let _guard = WorkerFlagGuard(&self.in_flight);
        {
            let mut s = self.snapshot.write().await;
            s.running = true;
        }
        let Some(dsn) = self.database_url.as_deref() else {
            let mut s = self.snapshot.write().await;
            s.running = false;
            return s.clone();
        };
        let now_iso = format_utc_rfc3339_now();
        let now_ms = current_unix_ms();

        let pass = match PgConnectionConfig::from_dsn(dsn) {
            Ok(cfg) => run_worker_pass(&cfg, &now_iso, now_ms).await,
            Err(err) => WorkerPassStats {
                rca_abstained: true,
                err_opt: Some(err),
                ..WorkerPassStats::default()
            },
        };

        eprintln!(
            "[temporal-causal-worker] pairs={} evidence={} hypotheses={} omitted_series={} omitted_pairs={} error={}",
            pass.evaluated,
            pass.persisted_edges,
            pass.hypotheses_distilled,
            pass.series_omitted,
            pass.pairs_omitted,
            pass.err_opt.as_deref().unwrap_or("none").replace(['\n', '\r'], " "),
        );
        let mut s = self.snapshot.write().await;
        s.running = false;
        s.execution_authority = false;
        s.self_reward = 0.0;
        s.phenomenal_consciousness_proven = false;
        s.last_run_at = Some(now_iso);
        s.total_cycles = s.total_cycles.saturating_add(1);
        s.causal_edges_evaluated = pass.evaluated;
        s.causal_edges_persisted = pass.persisted_edges;
        s.causal_hypotheses_distilled = pass.hypotheses_distilled;
        s.series_omitted = pass.series_omitted;
        s.pairs_omitted = pass.pairs_omitted;
        s.preventive_gaps_persisted = pass.persisted_gaps;
        s.tickets_settled = pass.settled_tickets;
        s.last_two_layer_rca_abstained = pass.rca_abstained;
        s.last_error = pass.err_opt;
        s.clone()
    }
}

#[derive(Default)]
pub(crate) struct WorkerPassStats {
    pub(crate) evaluated: usize,
    pub(crate) persisted_edges: usize,
    pub(crate) hypotheses_distilled: usize,
    pub(crate) series_omitted: usize,
    pub(crate) pairs_omitted: usize,
    pub(crate) persisted_gaps: usize,
    pub(crate) settled_tickets: usize,
    pub(crate) rca_abstained: bool,
    pub(crate) err_opt: Option<String>,
}

pub(crate) async fn run_worker_pass(
    cfg: &PgConnectionConfig,
    now_iso: &str,
    now_ms: u64,
) -> WorkerPassStats {
    let mut client = match PgWireClient::connect(cfg).await {
        Ok(c) => c,
        Err(err) => {
            return WorkerPassStats {
                rca_abstained: true,
                err_opt: Some(err),
                ..WorkerPassStats::default()
            }
        }
    };

    let mut stats = WorkerPassStats { rca_abstained: true, ..WorkerPassStats::default() };
    if let Err(err) = compare_telemetry(&mut client, now_iso, now_ms, &mut stats).await {
        stats.err_opt = Some(err);
    }

    // Horizontal preventive gap abduction from the settings of the inventory.
    let mut persisted_gaps = 0usize;
    // Older versions also stored a gap when nobody could read the guard. The confirmed ones come back
    // below with another reason.
    let withdrawn = client
        .simple_query(
            "UPDATE preventive_guard_gaps SET resolved_at = NOW() \
             WHERE resolved_at IS NULL AND reason LIKE 'resource shares failure_class=%'",
        )
        .await;
    if let Err(err) = withdrawn {
        eprintln!("[temporal-causal-worker] old preventive gaps not withdrawn: {err}");
    }
    let types: Vec<String> = crate::telemetry_concept_map::guarded_resource_types()
        .map(fdai_http_runtime::pg_adapter::pg_quote_literal)
        .collect();
    let inv_sql = format!("SELECT id, COALESCE(properties->>'type', ''), \
                          COALESCE(properties->'properties'->>'subscriptionId', 'default'), \
                          COALESCE(properties::text, '{{}}') \
                   FROM ontology_resource \
                   WHERE object_type = 'Resource' AND properties->>'type' IN ({}) \
                   ORDER BY updated_at DESC LIMIT 1000", types.join(", "));
    if let Ok(qr) = client.simple_query(&inv_sql).await {
        let mut inv_items: Vec<AzureResourceInventoryItem> = Vec::new();
        for row in &qr.rows {
            let rid = row.first().and_then(|c| c.as_deref()).unwrap_or("").trim();
            let rtype = row.get(1).and_then(|c| c.as_deref()).unwrap_or("").trim();
            let sub = row.get(2).and_then(|c| c.as_deref()).unwrap_or("default").trim();
            let props_raw = row.get(3).and_then(|c| c.as_deref()).unwrap_or("{}");
            if rid.is_empty() || rtype.is_empty() {
                continue;
            }
            let props_val: Value = fdai_http_runtime::serde_json::from_str(props_raw).unwrap_or_else(|_| json!({}));
            let states = crate::telemetry_concept_map::preventive_guard_states(rtype, &props_val);
            let in_state = |wanted: bool| -> Vec<String> {
                states.iter().filter(|(_, on)| **on == Some(wanted)).map(|(guard, _)| guard.clone()).collect()
            };
            let guards = in_state(true);
            // Auto-resolve previously open `preventive_guard_gaps` once the guard is verified active on this resource!
            if !guards.is_empty() {
                let rid_q = fdai_http_runtime::pg_adapter::pg_quote_literal(rid);
                let in_guards: String = guards
                    .iter()
                    .map(|g| fdai_http_runtime::pg_adapter::pg_quote_literal(g))
                    .collect::<Vec<_>>()
                    .join(", ");
                let resolve_sql = format!(
                    "UPDATE preventive_guard_gaps SET resolved_at = NOW() \
                     WHERE resource_id = {rid_q} AND missing_guard IN ({in_guards}) AND resolved_at IS NULL;"
                );
                let _ = client.simple_query(&resolve_sql).await;
            }
            let fc = crate::telemetry_concept_map::failure_class_for_resource_type(rtype);
            inv_items.push(AzureResourceInventoryItem {
                subscription_id: if sub.is_empty() { String::from("default") } else { sub.to_string() },
                resource_id: rid.to_string(),
                resource_type: rtype.to_string(),
                failure_class: fc,
                active_guards: guards,
                missing_guards: in_state(false),
            });
        }
        for target_class in [
            AzureFailureClass::ComputeLivenessFailure,
            AzureFailureClass::CapacityExhaustionFailure,
            AzureFailureClass::CredentialOrCertExpiryFailure,
            AzureFailureClass::ControlPlaneDriftFailure,
            AzureFailureClass::ObservabilityBlindspot,
        ] {
            for gap in abduce_horizontal_preventive_gaps(target_class, &inv_items).into_iter().take(24) {
                let rec = PreventiveGuardGapRecord {
                    subscription_id: gap.subscription_id,
                    resource_id: gap.resource_id,
                    resource_type: gap.resource_type,
                    failure_class: String::from(gap.failure_class.slug()),
                    missing_guard: gap.missing_guard,
                    reason: gap.reason,
                };
                if let Ok(sql) = build_upsert_preventive_guard_gap_sql(&rec) {
                    if client.simple_query(&sql).await.is_ok() {
                        persisted_gaps += 1;
                    }
                }
            }
        }
    }

    let settled_tickets = settle_open_tickets_from_pg(&mut client, now_ms).await;

    let _ = client.terminate().await;
    WorkerPassStats { persisted_gaps, settled_tickets, ..stats }
}

/// Compares the telemetry of the last day and replaces the stored evidence. A failed read changes
/// nothing.
async fn compare_telemetry(
    client: &mut PgWireClient,
    now_iso: &str,
    now_ms: u64,
    stats: &mut WorkerPassStats,
) -> Result<(), String> {
    let cutoff_ms = i64::try_from(now_ms).unwrap_or(i64::MAX);
    let telemetry = pairs::read_telemetry(client, cutoff_ms).await?;
    let dependencies = pairs::read_dependencies(client).await?;
    let (found, omitted) = pairs::pairs(&telemetry, &dependencies, &build_azure_failure_ontology_graph());
    stats.series_omitted = telemetry.omitted_series;
    stats.pairs_omitted = omitted;
    stats.evaluated = found.len();
    // The comparison is pure computation and may take seconds.
    let judged = tokio::task::spawn_blocking(move || pairs::judge(found, cutoff_ms))
        .await
        .map_err(|e| e.to_string())?;
    let stored = crate::temporal_causal_hypothesis_links::store_results(client, &judged, now_iso).await?;
    stats.persisted_edges = stored.edges;
    stats.hypotheses_distilled = stored.hypotheses;
    stats.rca_abstained = diagnose(client, &telemetry, now_iso, cutoff_ms).await?;
    Ok(())
}

/// Telemetry steps are five minutes long, so a symptom cannot be noticed faster than that.
const DETECTION_BUDGET_MS: u64 = 900_000;

/// Explains the largest current symptom from the other series of its resource, or removes the last
/// explanation. Returns whether no explanation was found.
async fn diagnose(
    client: &mut PgWireClient,
    telemetry: &pairs::Telemetry,
    now_iso: &str,
    now_ms: i64,
) -> Result<bool, String> {
    let quote = fdai_http_runtime::pg_adapter::pg_quote_literal;
    let explained = match pairs::current_symptom(telemetry, now_ms) {
        Some(symptom) => {
            let (subscription, resource) = symptom.resource;
            let series = &telemetry.resources[symptom.resource];
            let known = client
                .simple_query(&format!(
                    "SELECT (SELECT value::text FROM state_kv WHERE key = '{LATEST_RCA}'), \
                            (SELECT properties::text FROM ontology_resource \
                             WHERE object_type = 'Resource' AND lower(id) = lower({}) LIMIT 1)",
                    quote(resource)
                ))
                .await?;
            let read = |column: usize| -> Value {
                let cell = known.rows.first().and_then(|row| row.get(column)).and_then(|cell| cell.as_deref());
                cell.and_then(|text| fdai_http_runtime::serde_json::from_str(text).ok()).unwrap_or(Value::Null)
            };
            let (last, properties) = (read(0), read(1));
            // An earlier pass may have noticed the same symptom.
            let same = last["resource_id"] == json!(resource)
                && last["symptom_concept"] == json!(symptom.concept)
                && last["symptom_started_ms"] == json!(symptom.started_ms);
            let detected_ms = last["detected_ms"].as_i64().filter(|_| same).unwrap_or(now_ms);
            let kind = properties["type"].as_str().unwrap_or("");
            let guards = crate::telemetry_concept_map::preventive_guard_states(kind, &properties);
            let candidates: Vec<_> = series
                .iter()
                .filter(|(concept, _)| **concept != symptom.concept)
                .map(|(concept, points)| pairs::series(concept, points))
                .collect();
            let unsigned = |ms: i64| u64::try_from(ms).unwrap_or(0);
            let rca = diagnose_azure_incident_two_layer(
                resource,
                &pairs::series(symptom.concept, &series[symptom.concept]),
                &candidates,
                &build_azure_failure_ontology_graph(),
                now_ms,
                unsigned(symptom.started_ms),
                unsigned(detected_ms),
                DETECTION_BUDGET_MS,
                &guards,
            );
            (!rca.abstained).then(|| {
                json!({
                    "subscription_id": subscription,
                    "resource_id": resource,
                    "symptom_concept": rca.symptom_concept,
                    "symptom_started_ms": symptom.started_ms,
                    "detected_ms": detected_ms,
                    "physical_root_cause": rca.physical_root_cause,
                    "evidence_grade": "temporal_granger_supported",
                    "failure_class": rca.failure_class.slug(),
                    "granger_r2_gain": rca.granger_r2_gain,
                    "do_impact_score": rca.do_impact_score,
                    "mttd_ms": rca.mttd_ms,
                    "blindspot_detected": rca.blindspot_detected,
                    "why_missed_code": rca.why_missed_code,
                    "recommended_guard": rca.recommended_guard,
                    "recorded_at": now_iso,
                    "execution_authority": false,
                    "self_reward": 0.0,
                })
            })
        }
        None => None,
    };
    let write = match &explained {
        Some(payload) => format!(
            "INSERT INTO state_kv (key, value, updated_at) VALUES ('{LATEST_RCA}', {}::jsonb, NOW()) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()",
            quote(&payload.to_string())
        ),
        None => format!("DELETE FROM state_kv WHERE key = '{LATEST_RCA}'"),
    };
    client.simple_query(&write).await?;
    Ok(explained.is_none())
}

async fn settle_open_tickets_from_pg(client: &mut PgWireClient, now_ms: u64) -> usize {
    let sql = "SELECT ticket_id, domain_slug, target_scope, action_type_id, \
                      pre_registered_s1_conf, predicted_rel_gain, predicted_outcome, \
                      registered_unix_ms, ttl_ms \
               FROM hot_forecast_ticket \
               WHERE settlement_status = 'open' \
               ORDER BY registered_unix_ms ASC LIMIT 16";
    let Ok(qr) = client.simple_query(sql).await else {
        return 0;
    };
    let mut settled = 0usize;
    for row in &qr.rows {
        let tid = row.first().and_then(|c| c.as_deref()).and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
        let domain = row.get(1).and_then(|c| c.as_deref()).unwrap_or("").trim();
        let scope = row.get(2).and_then(|c| c.as_deref()).unwrap_or("").trim();
        let action_id = row.get(3).and_then(|c| c.as_deref()).unwrap_or("").trim();
        let s1_conf = row.get(4).and_then(|c| c.as_deref()).and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.5);
        let pred_gain = row.get(5).and_then(|c| c.as_deref()).and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
        let pred_out = row.get(6).and_then(|c| c.as_deref()).and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
        let reg_ms = row.get(7).and_then(|c| c.as_deref()).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
        let ttl_ms = row.get(8).and_then(|c| c.as_deref()).and_then(|s| s.parse::<u64>().ok()).unwrap_or(1_800_000);
        if tid < 1 || domain.is_empty() || scope.is_empty() {
            continue;
        }
        if now_ms.saturating_sub(reg_ms) > ttl_ms {
            // Nobody measured an outcome, so the ticket keeps no outcome and no error.
            let expire = format!(
                "UPDATE hot_forecast_ticket SET settlement_status = 'expired', settled_at = NOW() \
                 WHERE ticket_id = {tid} AND settlement_status = 'open'"
            );
            let _ = client.simple_query(&expire).await;
            continue;
        }
        // The forecast says what happens after this action, so only an observation of this action on
        // this resource can settle it. Without one, the forecast expires and teaches nothing.
        let ieo_sql = format!(
            "SELECT outcome FROM independent_effect_observation \
             WHERE outcome IN ('verified', 'failed') \
               AND receipt->>'resource_ref' = {} AND receipt->>'action_type' = {} \
               AND (EXTRACT(EPOCH FROM recorded_at) * 1000)::bigint >= {reg_ms} \
             ORDER BY recorded_at DESC LIMIT 1",
            fdai_http_runtime::pg_adapter::pg_quote_literal(scope),
            fdai_http_runtime::pg_adapter::pg_quote_literal(action_id),
        );
        let observed = client.simple_query(&ieo_sql).await.ok().and_then(|found| {
            found.rows.first().and_then(|row| row.first()).and_then(|cell| cell.clone())
        });
        let independent_after = match observed.as_deref() {
            Some("verified") => Some(0.0),
            Some("failed") => Some((pred_out + pred_gain).max(0.1) * 1.1),
            _ => None,
        };
        let Some(after_val) = independent_after else {
            continue;
        };

        let mut cal = HotDomainCalibrationState::new(domain);
        if let Ok(fetch_sql) = build_fetch_hot_calibration_state_sql(domain) {
            if let Ok(cal_qr) = client.simple_query(&fetch_sql).await {
                if let Some(cr) = cal_qr.rows.first() {
                    restore_hot_calibration_from_row(&mut cal, cr);
                }
            }
        }
        let outcome_stub = TwinBranchOutcome {
            branch_id: format!("ticket-{tid}"),
            action_type_id: action_id.to_string(),
            predicted_outcome: pred_out,
            conformal_interval: ConformalInterval {
                lower: (pred_out - 0.1).max(0.0),
                point: pred_out,
                upper: pred_out + 0.1,
                target_coverage: 0.90,
            },
            converged: true,
            steps_executed: 1,
            inhibited_edges: 0,
            uncertain_edges: 0,
            scenario_digest: fdai_contracts::digest::sha256_prefixed_hex(
                format!("fdai-hot-ticket-v1|{tid}|{domain}|{scope}|{action_id}|{reg_ms}").as_bytes(),
            ),
        };
        let mut ticket = build_twin_preregistration_ticket(
            tid as u64,
            domain,
            scope,
            &outcome_stub,
            (pred_out + pred_gain).max(0.01),
            true,
            reg_ms,
        );
        ticket.pre_registered_s1_conf = s1_conf.clamp(0.05, 0.99);
        let _ = cal.register_pre_step_ticket(ticket, reg_ms);
        let meas = ExternalSettlementMeasurement {
            before_loss: (pred_out + pred_gain).max(0.01),
            after_loss: after_val.max(0.0),
            external_holdout_evaluated: true,
            canary_vetoed: false,
            collateral_regression: false,
            proposed_commit: false,
            claimed_self_reward: 0.0,
            evidence_tag: format!("telemetry-settle:{tid}:{now_ms}"),
            track_key: scope.to_string(),
        };
        let post = cal.settle_post_step(tid as u64, s1_conf, &meas, now_ms);
        let st_label = if post.hot_misrep_veto || post.hot_zombie_habit_veto {
            "vetoed"
        } else {
            "settled"
        };
        if let Ok(set_sql) = build_settle_hot_forecast_ticket_sql(
            tid,
            st_label,
            after_val,
            post.hot_brier_error.clamp(0.0, 1.0),
        ) {
            if client.simple_query(&set_sql).await.is_ok() {
                settled += 1;
            }
        }
        let cal_rec = HotCalibrationStateRecord {
            domain_slug: domain.to_string(),
            rolling_brier_ema: cal.rolling_brier_ema.clamp(0.0, 1.0),
            last_calibration_drift: cal.last_calibration_drift.clamp(0.0, 1.0),
            total_settlements: i64::try_from(cal.total_settlements).unwrap_or(i64::MAX),
            total_hot_vetoes: i64::try_from(cal.total_hot_vetoes).unwrap_or(i64::MAX),
            zero_gain_streak: i32::try_from(cal.zero_gain_streak.min(64)).unwrap_or(64),
            blind_repeat_streak: i32::try_from(cal.blind_repeat_streak.min(64)).unwrap_or(64),
        };
        if let Ok(up_sql) = build_upsert_hot_calibration_state_sql(&cal_rec) {
            let _ = client.simple_query(&up_sql).await;
        }
        if post.hot_misrep_veto || post.hot_zombie_habit_veto || post.hot_brier_error >= 0.35 || cal.zero_gain_streak >= 3 {
            let _ = crate::operational_alert_dispatcher::dispatch_operational_alert(
                Some(client),
                crate::operational_alert_dispatcher::OperationalAlertEvent {
                    source: String::from("temporal_causal_worker"),
                    alert_kind: String::from("hot_calibration_drift"),
                    severity: if post.hot_misrep_veto || post.hot_zombie_habit_veto {
                        crate::operational_alert_dispatcher::AlertSeverity::High
                    } else {
                        crate::operational_alert_dispatcher::AlertSeverity::Medium
                    },
                    subscription_id: domain.to_string(),
                    resource_id: scope.to_string(),
                    title: format!("Predictions and measurements differ on domain '{domain}' (Brier={:.3})", post.hot_brier_error),
                    summary: format!(
                        "ticket={} rolling_brier_ema={:.3} misrep_veto={} zombie_veto={} zero_gain_streak={}",
                        tid, cal.rolling_brier_ema, post.hot_misrep_veto, post.hot_zombie_habit_veto, cal.zero_gain_streak
                    ),
                    recommended_guard: Some(String::from("hot_metacognitive_recalibration_review")),
                    evidence_digest: format!("hot-drift:{domain}:{tid}"),
                    observed_at: format_utc_rfc3339_now(),
                },
            )
            .await;
        }
    }
    settled
}

async fn handle_causal_worker_status(
    State(st): State<TemporalCausalWorkerState>,
) -> fdai_http_runtime::axum::response::Response {
    let snap = st.snapshot.read().await.clone();
    fdai_http_runtime::json_no_store(
        StatusCode::OK,
        fdai_http_runtime::serde_json::to_value(&snap).unwrap_or_else(|_| json!({})),
    )
}

async fn handle_causal_worker_run(
    State(st): State<TemporalCausalWorkerState>,
    headers: fdai_http_runtime::axum::http::HeaderMap,
) -> fdai_http_runtime::axum::response::Response {
    if let Err(resp) =
        crate::effect_observation_gateway::require_internal_control_operator(&headers).await
    {
        return resp;
    }
    let snap = st.run_cycle_once().await;
    fdai_http_runtime::json_no_store(
        StatusCode::OK,
        fdai_http_runtime::serde_json::to_value(&snap).unwrap_or_else(|_| json!({})),
    )
}

async fn handle_preregister_twin_ticket(
    State(st): State<TemporalCausalWorkerState>,
    headers: fdai_http_runtime::axum::http::HeaderMap,
    Json(body): Json<Value>,
) -> fdai_http_runtime::axum::response::Response {
    if let Err(resp) =
        crate::effect_observation_gateway::require_internal_control_operator(&headers).await
    {
        return resp;
    }
    let Some(dsn) = st.database_url.as_deref() else {
        return fdai_http_runtime::json_no_store(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({"status": "store_unavailable", "execution_authority": false}),
        );
    };
    let domain = body.get("domain_slug").and_then(Value::as_str).unwrap_or("assurance-twin");
    let scope = body.get("target_scope").and_then(Value::as_str).unwrap_or("").trim();
    let action_id = body.get("action_type_id").and_then(Value::as_str).unwrap_or("remediate");
    let pred_out = body.get("predicted_outcome").and_then(Value::as_f64).unwrap_or(0.3);
    let baseline = body.get("baseline_metric").and_then(Value::as_f64).unwrap_or(0.6);
    let half_w = body.get("conformal_half_width").and_then(Value::as_f64).unwrap_or(0.1).max(0.0);
    if scope.is_empty() || !pred_out.is_finite() || !baseline.is_finite() {
        return fdai_http_runtime::json_no_store(
            StatusCode::BAD_REQUEST,
            json!({"status": "invalid_payload", "execution_authority": false}),
        );
    }
    let now_ms = current_unix_ms();
    let ticket_id = body.get("ticket_id").and_then(Value::as_u64).unwrap_or(now_ms.max(1));
    let outcome = TwinBranchOutcome {
        branch_id: format!("twin-{ticket_id}"),
        action_type_id: action_id.to_string(),
        predicted_outcome: pred_out,
        conformal_interval: ConformalInterval {
            lower: pred_out - half_w,
            point: pred_out,
            upper: pred_out + half_w,
            target_coverage: 0.90,
        },
        converged: true,
        steps_executed: 1,
        inhibited_edges: 0,
        uncertain_edges: 0,
        scenario_digest: format!("sha256:{ticket_id:016x}"),
    };
    let ticket = build_twin_preregistration_ticket(
        ticket_id, domain, scope, &outcome, baseline, true, now_ms,
    );
    let rec = HotForecastTicketRecord {
        ticket_id: i64::try_from(ticket.ticket_id.max(1)).unwrap_or(1),
        domain_slug: ticket.domain_slug.clone(),
        target_scope: ticket.target_scope.clone(),
        action_type_id: ticket.action_type_id.clone(),
        pre_registered_s1_conf: ticket.pre_registered_s1_conf,
        predicted_rel_gain: ticket.predicted_rel_gain,
        predicted_outcome: pred_out,
        conformal_lower: pred_out - half_w,
        conformal_upper: pred_out + half_w,
        registered_unix_ms: i64::try_from(ticket.registered_unix_ms).unwrap_or(0),
        ttl_ms: i64::try_from(ticket.ttl_ms).unwrap_or(1_800_000),
    };
    let persisted = match (PgConnectionConfig::from_dsn(dsn), build_insert_hot_forecast_ticket_sql(&rec)) {
        (Ok(cfg), Ok(sql)) => PgWireClient::query_once(&cfg, &sql).await.is_ok(),
        _ => false,
    };
    fdai_http_runtime::json_no_store(
        StatusCode::OK,
        json!({
            "persisted": persisted,
            "ticket": ticket,
            "execution_authority": false,
            "self_reward": 0.0,
            "phenomenal_consciousness_proven": false
        }),
    )
}

pub fn build_temporal_causal_worker_routes(state: TemporalCausalWorkerState) -> Router {
    Router::new()
        .route("/internal/causal-worker/status", get(handle_causal_worker_status))
        .route("/internal/causal-worker/run", post(handle_causal_worker_run))
        .route("/internal/causal-worker/preregister-twin", post(handle_preregister_twin_ticket))
        .layer(fdai_http_runtime::axum::extract::DefaultBodyLimit::max(64 * 1024))
        .with_state(state)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn causal_worker_enforces_zero_execution_authority_and_zero_self_reward() {
        let st = TemporalCausalWorkerState::from_env();
        let snap = st.snapshot.try_read().unwrap();
        assert!(!snap.execution_authority);
        assert_eq!(snap.self_reward, 0.0);
        assert!(!snap.phenomenal_consciousness_proven);
    }

    #[tokio::test]
    #[ignore = "needs FDAI_VALIDATION_DATABASE_URL"]
    async fn a_forecast_is_settled_only_by_its_own_action() {
        crate::test_database::with_test_database(|db| async move {
        let ticket = |id: i64, action: &str, registered: u64| HotForecastTicketRecord {
            ticket_id: id,
            domain_slug: String::from("temporal-causal-rca"),
            target_scope: String::from("vm-1"),
            action_type_id: String::from(action),
            pre_registered_s1_conf: 0.7,
            predicted_rel_gain: 0.3,
            predicted_outcome: 0.2,
            conformal_lower: 0.1,
            conformal_upper: 0.3,
            registered_unix_ms: registered as i64,
            ttl_ms: 1_800_000,
        };
        let now = current_unix_ms();
        for record in [
            ticket(1, "remediate.tag-add", now - 60_000),
            ticket(2, "remediate.resize", now - 60_000),
            ticket(3, "remediate.resize", now - 3_600_000),
        ] {
            db.query(&build_insert_hot_forecast_ticket_sql(&record).expect("ticket")).await;
        }
        let digest = format!("sha256:{}", "a".repeat(64));
        db.query(&format!(
            "INSERT INTO independent_effect_observation (evidence_identity_digest, sequence, \
               observation_id, receipt_digest, safeguard_bundle_digest, outcome, disposition, \
               effect_verified, observer_instance_id, executor_instance_id, source_instance_id, receipt) \
             VALUES ('{digest}', 1, 'run-1', '{digest}', '{digest}', 'verified', 'effect_verified', \
               true, 'observer', 'executor', 'source', \
               '{{\"resource_ref\": \"vm-1\", \"action_type\": \"remediate.tag-add\"}}')"
        ))
        .await;
        let mut client = PgWireClient::connect(&db.cfg).await.expect("connect");
        assert_eq!(settle_open_tickets_from_pg(&mut client, now).await, 1);
        let states = db
            .query(
                "SELECT ticket_id::text, settlement_status, (observed_outcome IS NULL)::text \
                 FROM hot_forecast_ticket ORDER BY ticket_id",
            )
            .await;
        assert_eq!(states[0][0], "1");
        assert_ne!(states[0][1], "open");
        assert_eq!(states[1][1], "open");
        assert_eq!(states[2][1..], ["expired", "true"]);
        })
        .await;
    }

    #[test]
    fn telemetry_settlement_normalization_bounds_percentages_and_counts_into_unit_interval() {
        assert!((crate::telemetry_concept_map::normalize_metric_stress("percentage_cpu", 88.5) - 0.885).abs() < 1e-6);
        assert!((crate::telemetry_concept_map::normalize_metric_stress("log_error_rate", 0.15) - 0.15).abs() < 1e-6);
        let bounded = crate::telemetry_concept_map::normalize_metric_stress("active_connections", 120.0);
        assert!((0.0..=1.0).contains(&bounded) && bounded < 0.80, "must avoid x/(1+x) saturation: {bounded}");
        assert_eq!(crate::telemetry_concept_map::normalize_metric_stress("cpu", f64::NAN), 0.0);
    }

    #[test]
    fn hot_calibration_restore_preserves_zombie_habit_streaks() {
        let mut cal = HotDomainCalibrationState::new("temporal-causal");
        let row = vec![
            Some(String::from("temporal-causal")),
            Some(String::from("0.18")),
            Some(String::from("0.07")),
            Some(String::from("12")),
            Some(String::from("2")),
            Some(String::from("4")),
            Some(String::from("3")),
        ];
        restore_hot_calibration_from_row(&mut cal, &row);
        assert!((cal.rolling_brier_ema - 0.18).abs() < 1e-9);
        assert!((cal.last_calibration_drift - 0.07).abs() < 1e-9);
        assert_eq!(cal.total_settlements, 12);
        assert_eq!(cal.total_hot_vetoes, 2);
        assert_eq!(cal.zero_gain_streak, 4);
        assert_eq!(cal.blind_repeat_streak, 3);
    }

    #[tokio::test]
    async fn causal_worker_handlers_fail_closed_without_auth_and_emit_no_store_headers() {
        use fdai_http_runtime::axum::http::{header, HeaderMap};

        let st = TemporalCausalWorkerState::from_env();
        let status_resp = handle_causal_worker_status(State(st.clone())).await;
        assert_eq!(status_resp.status(), StatusCode::OK);
        assert_eq!(
            status_resp.headers().get(header::CACHE_CONTROL).and_then(|v| v.to_str().ok()),
            Some("no-store")
        );

        let run_resp = handle_causal_worker_run(State(st.clone()), HeaderMap::new()).await;
        assert!(
            matches!(
                run_resp.status(),
                StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::SERVICE_UNAVAILABLE
            ),
            "expected fail-closed status, got {}",
            run_resp.status()
        );
        assert_eq!(
            run_resp.headers().get(header::CACHE_CONTROL).and_then(|v| v.to_str().ok()),
            Some("no-store")
        );

        let prereg_resp = handle_preregister_twin_ticket(
            State(st),
            HeaderMap::new(),
            Json(json!({"target_scope": "sub-1"})),
        )
        .await;
        assert!(
            matches!(
                prereg_resp.status(),
                StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::SERVICE_UNAVAILABLE
            ),
            "expected fail-closed status, got {}",
            prereg_resp.status()
        );
        assert_eq!(
            prereg_resp.headers().get(header::CACHE_CONTROL).and_then(|v| v.to_str().ok()),
            Some("no-store")
        );
    }
}
