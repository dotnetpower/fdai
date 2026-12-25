//! Pure-Rust Temporal-Causal Inference, Two-Layer RCA, Horizontal Preventive Gap Abduction,
//! and HOT Two-Phase Forecast Pre-Registration -> External Settlement Closed-Loop Worker.
//!
//! Strictly read-only & non-executing (`execution_authority = false`, `self_reward = 0.0`,
//! `phenomenal_consciousness_proven = false`):
//! 1. Reads live `azure_telemetry_series` + `ontology_topology_bitemporal` to run
//!    `fdai_domain_core::temporal_causal::infer_temporal_causal_verdict` and persists verified
//!    causal grades into `causal_edge_evidence`.
//! 2. Runs `diagnose_azure_incident_two_layer` and `abduce_horizontal_preventive_gaps` over
//!    observed `ontology_resource` inventory and persists gaps into `preventive_guard_gaps`.
//! 3. Closes the Higher-Order Thought (HOT) calibration loop: pre-registers Assurance Twin
//!    forecast tickets (`build_twin_preregistration_ticket` -> `hot_forecast_ticket`) and settles
//!    open tickets against independent external observations (`settle_post_step` ->
//!    `hot_domain_calibration_state`).

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_domain_core::assurance_twin_core::{
    build_twin_preregistration_ticket, TwinBranchOutcome,
};
use fdai_domain_core::causal_ontology::ConformalInterval;
use fdai_domain_core::higher_order_monitor::{
    ExternalSettlementMeasurement, HotDomainCalibrationState,
};
use fdai_domain_core::temporal_causal::{
    abduce_horizontal_preventive_gaps, build_azure_failure_ontology_graph,
    diagnose_azure_incident_two_layer, infer_temporal_causal_verdict, AzureFailureClass,
    AzureResourceInventoryItem, CausalEvidenceGrade, MetricTimeSeries, TelemetryPoint,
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
    build_settle_hot_forecast_ticket_sql, build_upsert_causal_edge_evidence_sql,
    build_upsert_hot_calibration_state_sql, build_upsert_preventive_guard_gap_sql,
    CausalEdgeEvidenceRecord, HotCalibrationStateRecord, HotForecastTicketRecord,
    PreventiveGuardGapRecord,
};
use fdai_http_runtime::pg_adapter::{PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde::Serialize;
use fdai_http_runtime::serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::RwLock;

const DEFAULT_CAUSAL_WORKER_INTERVAL_SECS: u64 = 300;
const MIN_CAUSAL_WORKER_INTERVAL_SECS: u64 = 60;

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
    pub backdoor_confounders_checked: usize,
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

#[must_use]
pub fn normalize_telemetry_settlement_value(concept: &str, raw: f64) -> f64 {
    crate::telemetry_concept_map::normalize_metric_stress(concept, raw)
}

#[must_use]
pub fn build_latest_telemetry_window_sql(limit: usize) -> String {
    let lim = limit.clamp(64, 8_000);
    format!(
        "SELECT subscription_id, metric_or_change_concept, ts_ms, value, resource_id \
         FROM ( \
             SELECT subscription_id, metric_or_change_concept, \
                    (EXTRACT(EPOCH FROM valid_at) * 1000)::bigint AS ts_ms, \
                    value, resource_id, valid_at \
             FROM azure_telemetry_series \
             WHERE valid_at >= NOW() - INTERVAL '24 hours' \
             ORDER BY valid_at DESC LIMIT {lim} \
         ) recent \
         ORDER BY valid_at ASC"
    )
}

fn grade_slug(g: CausalEvidenceGrade) -> &'static str {
    match g {
        CausalEvidenceGrade::InsufficientEvidence => "insufficient_evidence",
        CausalEvidenceGrade::AssociationOnly => "association_only",
        CausalEvidenceGrade::Confounded => "confounded",
        CausalEvidenceGrade::TemporalGrangerSupported => "temporal_granger_supported",
        CausalEvidenceGrade::QuasiExperimental => "quasi_experimental",
        CausalEvidenceGrade::InterventionalVerified => "interventional_verified",
    }
}

fn grade_priority(g: CausalEvidenceGrade) -> u8 {
    match g {
        CausalEvidenceGrade::InterventionalVerified => 5,
        CausalEvidenceGrade::QuasiExperimental => 4,
        CausalEvidenceGrade::TemporalGrangerSupported => 3,
        CausalEvidenceGrade::AssociationOnly => 2,
        CausalEvidenceGrade::Confounded => 1,
        CausalEvidenceGrade::InsufficientEvidence => 0,
    }
}

fn canonical_causal_worker_digest(
    subscription_id: &str,
    cause: &str,
    effect: &str,
    aligned_samples: usize,
    grade: &str,
    cutoff_iso: &str,
) -> String {
    let payload = format!(
        "fdai-temporal-causal-v1|{subscription_id}|{cause}|{effect}|{aligned_samples}|{grade}|{cutoff_iso}"
    );
    fdai_contracts::digest::sha256_prefixed_hex(payload.as_bytes())
}

fn evaluate_bidirectional_pair_verdict(
    series_a: &MetricTimeSeries,
    series_b: &MetricTimeSeries,
    sibling_pool: &[MetricTimeSeries],
    live_topo_graph: &fdai_domain_core::causal_ontology::CausalGraph,
    cutoff_ms: i64,
    max_skew_ms: i64,
    max_lag: usize,
) -> (fdai_domain_core::temporal_causal::TemporalCausalVerdict, usize) {
    let run_dir = |cause_s: &MetricTimeSeries, effect_s: &MetricTimeSeries| {
        let mut g = live_topo_graph.clone();
        g.add_edge(&cause_s.concept, &effect_s.concept, 0.7, &[]);
        let backdoor_names = g.find_backdoor_adjustment_set(&cause_s.concept, &effect_s.concept);
        let confs: Vec<MetricTimeSeries> = sibling_pool
            .iter()
            .filter(|s| {
                s.concept != cause_s.concept
                    && s.concept != effect_s.concept
                    && s.points.len() >= 8
                    && (backdoor_names.is_empty()
                        || backdoor_names.iter().any(|b| b == &s.concept))
            })
            .take(3)
            .cloned()
            .collect();
        let checked = confs.len();
        let verdict = infer_temporal_causal_verdict(
            cause_s,
            effect_s,
            &confs,
            &g,
            cutoff_ms,
            max_skew_ms,
            max_lag,
        );
        (verdict, checked)
    };
    let (v_fwd, c_fwd) = run_dir(series_a, series_b);
    let (v_rev, c_rev) = run_dir(series_b, series_a);
    let rev_better = grade_priority(v_rev.grade) > grade_priority(v_fwd.grade)
        || (grade_priority(v_rev.grade) == grade_priority(v_fwd.grade)
            && v_rev.forward_granger_r2_gain > v_fwd.forward_granger_r2_gain + 1e-6);
    if rev_better {
        (v_rev, c_fwd + c_rev)
    } else {
        (v_fwd, c_fwd + c_rev)
    }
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
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(20)).await;
            let _ = st.run_cycle_once().await;
            let mut ticker = tokio::time::interval(interval);
            ticker.tick().await;
            loop {
                ticker.tick().await;
                let _ = st.run_cycle_once().await;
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
        s.backdoor_confounders_checked = pass.confounders_checked;
        s.preventive_gaps_persisted = pass.persisted_gaps;
        s.tickets_settled = pass.settled_tickets;
        s.last_two_layer_rca_abstained = pass.rca_abstained;
        s.last_error = pass.err_opt;
        s.clone()
    }
}

#[derive(Default)]
struct WorkerPassStats {
    evaluated: usize,
    persisted_edges: usize,
    hypotheses_distilled: usize,
    confounders_checked: usize,
    persisted_gaps: usize,
    settled_tickets: usize,
    rca_abstained: bool,
    err_opt: Option<String>,
}

async fn run_worker_pass(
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

    let mut evaluated = 0usize;
    let mut persisted_edges = 0usize;
    let mut hypotheses_distilled = 0usize;
    let mut confounders_checked = 0usize;
    // Strict (subscription_id, resource_id, raw_concept) separation: never mix resources or heterogeneous metrics!
    let mut series_by_res_concept: BTreeMap<(String, String, String), Vec<TelemetryPoint>> = BTreeMap::new();
    // Per-resource primary stress series indexed by (sub, short_label) keeping metric purity via dominant concept
    let mut short_to_full_rid: BTreeMap<(String, String), String> = BTreeMap::new();
    let tel_sql = build_latest_telemetry_window_sql(4_000);
    if let Ok(qr) = client.simple_query(&tel_sql).await {
        for row in &qr.rows {
            let sub = row.first().and_then(|c| c.as_deref()).unwrap_or("").trim();
            let con = row.get(1).and_then(|c| c.as_deref()).unwrap_or("").trim();
            let ts = row.get(2).and_then(|c| c.as_deref()).and_then(|s| s.parse::<i64>().ok());
            let val = row.get(3).and_then(|c| c.as_deref()).and_then(|s| s.parse::<f64>().ok());
            let rid = row.get(4).and_then(|c| c.as_deref()).unwrap_or("").trim();
            if let (false, false, false, Some(valid_at_ms), Some(v)) =
                (sub.is_empty(), con.is_empty(), rid.is_empty(), ts, val)
            {
                if v.is_finite() {
                    let stress = crate::telemetry_concept_map::normalize_metric_stress(con, v);
                    series_by_res_concept
                        .entry((sub.to_string(), rid.to_string(), con.to_string()))
                        .or_default()
                        .push(TelemetryPoint {
                            valid_at_ms,
                            value: stress,
                        });
                    let short_res = rid.rsplit('/').next().unwrap_or(rid).trim().to_ascii_lowercase();
                    if !short_res.is_empty() && short_res.len() <= 120 {
                        short_to_full_rid
                            .entry((sub.to_string(), short_res))
                            .or_insert_with(|| rid.to_string());
                    }
                }
            }
        }
    }

    // Load live bitemporal topology to discover true Pearl backdoor confounders & canonical digest
    let mut live_topo_graph = build_azure_failure_ontology_graph();
    let mut topo_edges_raw: Vec<(String, String, f64)> = Vec::new();
    let topo_sql = "SELECT source_ref, target_ref, weight \
                    FROM ontology_topology_bitemporal \
                    WHERE valid_to IS NULL ORDER BY recorded_at DESC LIMIT 256";
    if let Ok(tqr) = client.simple_query(topo_sql).await {
        for r in &tqr.rows {
            let s = r.first().and_then(|c| c.as_deref()).unwrap_or("").trim();
            let t = r.get(1).and_then(|c| c.as_deref()).unwrap_or("").trim();
            let w = r.get(2).and_then(|c| c.as_deref()).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.7);
            let sn = s.rsplit('/').next().unwrap_or(s).to_ascii_lowercase();
            let tn = t.rsplit('/').next().unwrap_or(t).to_ascii_lowercase();
            if !sn.is_empty() && !tn.is_empty() && sn != tn && w.is_finite() {
                live_topo_graph.add_edge(&sn, &tn, w.clamp(-10.0, 10.0), &[]);
                topo_edges_raw.push((s.to_string(), t.to_string(), w.clamp(-10.0, 10.0)));
            }
        }
    }

    let base_graph = build_azure_failure_ontology_graph();
    let live_graph_digest = crate::telemetry_concept_map::canonical_sha256_graph_digest(&live_topo_graph);
    let cutoff_ms = i64::try_from(now_ms).unwrap_or(i64::MAX);

    // 1. Intra-resource bidirectional causal inference (per resource, canonical failure-ontology concept mapping)
    let mut by_resource_concepts: BTreeMap<(String, String), Vec<(String, Vec<TelemetryPoint>)>> = BTreeMap::new();
    for ((sub, rid, con), pts) in &series_by_res_concept {
        if pts.len() >= 8 {
            by_resource_concepts
                .entry((sub.clone(), rid.clone()))
                .or_default()
                .push((con.clone(), pts.clone()));
        }
    }

    let mut intra_eval_budget = 36usize;
    for ((sub, rid), concept_list) in &by_resource_concepts {
        if concept_list.len() < 2 || intra_eval_budget == 0 {
            continue;
        }
        for i in 0..concept_list.len().min(6) {
            for j in 0..concept_list.len().min(6) {
                if i == j || intra_eval_budget == 0 {
                    continue;
                }
                intra_eval_budget -= 1;
                let (raw_c, pts_c) = &concept_list[i];
                let (raw_e, pts_e) = &concept_list[j];
                let canon_c = crate::telemetry_concept_map::canonical_concept_for_metric(raw_c);
                let canon_e = crate::telemetry_concept_map::canonical_concept_for_metric(raw_e);
                let cause_s = MetricTimeSeries {
                    concept: if canon_c != "unclassified_telemetry_signal" && canon_c != canon_e {
                        canon_c.to_string()
                    } else {
                        raw_c.clone()
                    },
                    points: pts_c.clone(),
                };
                let effect_s = MetricTimeSeries {
                    concept: if canon_e != "unclassified_telemetry_signal" && canon_c != canon_e {
                        canon_e.to_string()
                    } else {
                        raw_e.clone()
                    },
                    points: pts_e.clone(),
                };
                let backdoor_names = base_graph.find_backdoor_adjustment_set(&cause_s.concept, &effect_s.concept);
                let sibling_confs: Vec<MetricTimeSeries> = concept_list
                    .iter()
                    .enumerate()
                    .filter(|(k, (c_name, _))| {
                        *k != i
                            && *k != j
                            && (backdoor_names.is_empty()
                                || backdoor_names
                                    .iter()
                                    .any(|b| b == c_name || b == crate::telemetry_concept_map::canonical_concept_for_metric(c_name)))
                    })
                    .take(3)
                    .map(|(_, (c_name, c_pts))| MetricTimeSeries {
                        concept: crate::telemetry_concept_map::canonical_concept_for_metric(c_name).to_string(),
                        points: c_pts.clone(),
                    })
                    .collect();
                confounders_checked = confounders_checked.saturating_add(sibling_confs.len());
                let verdict = infer_temporal_causal_verdict(
                    &cause_s,
                    &effect_s,
                    &sibling_confs,
                    &base_graph,
                    cutoff_ms,
                    300_000,
                    3,
                );
                evaluated += 1;
                let rec = CausalEdgeEvidenceRecord {
                    subscription_id: sub.clone(),
                    cause_concept: verdict.cause_concept.clone(),
                    relation_type: String::from("temporal_causes"),
                    effect_concept: verdict.effect_concept.clone(),
                    evidence_grade: String::from(grade_slug(verdict.grade)),
                    optimal_lag_seconds: i64::try_from(verdict.optimal_lag_steps.saturating_mul(300)).unwrap_or(0),
                    granger_r2_gain: verdict.forward_granger_r2_gain.clamp(0.0, 1.0),
                    confounder_controlled: !verdict.confounder_blocked && verdict.unmeasured_confounders.is_empty(),
                    counterfactual_verified: matches!(
                        verdict.grade,
                        CausalEvidenceGrade::QuasiExperimental | CausalEvidenceGrade::InterventionalVerified
                    ),
                    evidence_cutoff_iso: now_iso.to_string(),
                    graph_digest: live_graph_digest.clone(),
                };
                if let Ok(sql) = build_upsert_causal_edge_evidence_sql(&rec) {
                    if client.simple_query(&sql).await.is_ok() {
                        persisted_edges += 1;
                    }
                }
                if crate::temporal_causal_hypothesis_links::persist_causal_hypothesis_with_resource_links(
                    &mut client,
                    sub,
                    &verdict,
                    grade_slug(verdict.grade),
                    now_iso,
                    Some(rid),
                    Some(rid),
                )
                .await
                .is_some()
                {
                    hypotheses_distilled += 1;
                }
            }
        }
    }

    // 2. Topology-adjacent resource-pair causal inference using per-resource dominant single-metric series
    // (never mixing heterogeneous metrics) and topology parent confounders.
    let mut dominant_series_by_short: BTreeMap<(String, String), (String, String, Vec<TelemetryPoint>)> =
        BTreeMap::new();
    for ((sub, rid), concept_list) in &by_resource_concepts {
        let short_res = rid.rsplit('/').next().unwrap_or(rid).trim().to_ascii_lowercase();
        if let Some((best_con, best_pts)) = concept_list.iter().max_by(|a, b| {
            let a_max = a.1.iter().map(|p| p.value).fold(0.0_f64, f64::max);
            let b_max = b.1.iter().map(|p| p.value).fold(0.0_f64, f64::max);
            a_max.total_cmp(&b_max).then_with(|| a.1.len().cmp(&b.1.len()))
        }) {
            dominant_series_by_short
                .entry((sub.clone(), short_res))
                .or_insert_with(|| (rid.clone(), best_con.clone(), best_pts.clone()));
        }
    }

    for (raw_src, raw_dst, _) in topo_edges_raw.iter().take(32) {
        let src_l = raw_src.rsplit('/').next().unwrap_or(raw_src).to_ascii_lowercase();
        let dst_l = raw_dst.rsplit('/').next().unwrap_or(raw_dst).to_ascii_lowercase();
        if src_l.is_empty() || dst_l.is_empty() || src_l == dst_l {
            continue;
        }
        let pair_match = dominant_series_by_short
            .iter()
            .find(|((_, r), _)| r == &src_l)
            .and_then(|((sub, _), (src_full, _, src_pts))| {
                dominant_series_by_short
                    .get(&(sub.clone(), dst_l.clone()))
                    .map(|(dst_full, _, dst_pts)| {
                        (sub.clone(), src_full.clone(), dst_full.clone(), src_pts.clone(), dst_pts.clone())
                    })
            });
        let Some((sub, src_full, dst_full, src_pts, dst_pts)) = pair_match else {
            continue;
        };
        let topo_backdoors = live_topo_graph.find_backdoor_adjustment_set(&src_l, &dst_l);
        let conf_series: Vec<MetricTimeSeries> = topo_backdoors
            .iter()
            .filter_map(|b| {
                dominant_series_by_short
                    .get(&(sub.clone(), b.to_ascii_lowercase()))
                    .map(|(_, _, pts)| MetricTimeSeries {
                        concept: b.clone(),
                        points: pts.clone(),
                    })
            })
            .take(3)
            .collect();
        confounders_checked = confounders_checked.saturating_add(conf_series.len());
        let cause_s = MetricTimeSeries { concept: src_l.clone(), points: src_pts };
        let effect_s = MetricTimeSeries { concept: dst_l.clone(), points: dst_pts };
        let verdict = infer_temporal_causal_verdict(
            &cause_s,
            &effect_s,
            &conf_series,
            &live_topo_graph,
            cutoff_ms,
            300_000,
            3,
        );
        evaluated += 1;
        let rec = CausalEdgeEvidenceRecord {
            subscription_id: sub.clone(),
            cause_concept: src_l,
            relation_type: String::from("topology_temporal_causes"),
            effect_concept: dst_l,
            evidence_grade: String::from(grade_slug(verdict.grade)),
            optimal_lag_seconds: i64::try_from(verdict.optimal_lag_steps.saturating_mul(300)).unwrap_or(0),
            granger_r2_gain: verdict.forward_granger_r2_gain.clamp(0.0, 1.0),
            confounder_controlled: !verdict.confounder_blocked && verdict.unmeasured_confounders.is_empty(),
            counterfactual_verified: matches!(
                verdict.grade,
                CausalEvidenceGrade::QuasiExperimental | CausalEvidenceGrade::InterventionalVerified
            ),
            evidence_cutoff_iso: now_iso.to_string(),
            graph_digest: live_graph_digest.clone(),
        };
        if let Ok(sql) = build_upsert_causal_edge_evidence_sql(&rec) {
            if client.simple_query(&sql).await.is_ok() {
                persisted_edges += 1;
            }
        }
        if crate::temporal_causal_hypothesis_links::persist_causal_hypothesis_with_resource_links(
            &mut client,
            &sub,
            &verdict,
            grade_slug(verdict.grade),
            now_iso,
            Some(&src_full),
            Some(&dst_full),
        )
        .await
        .is_some()
        {
            hypotheses_distilled += 1;
        }
    }

    // 2B. Cross-domain subscription-level causal probe using 5-minute time-bucketed max stress
    // per canonical concept (captures Change -> Error/Latency and Error/Traffic -> Cost cascades
    // across resources without unordered raw mixing).
    let mut bucketed_by_sub_concept: BTreeMap<(String, String), BTreeMap<i64, f64>> = BTreeMap::new();
    for ((sub, _, raw_con), pts) in &series_by_res_concept {
        let canon = crate::telemetry_concept_map::canonical_concept_for_metric(raw_con);
        if canon == "unclassified_telemetry_signal" {
            continue;
        }
        let buckets = bucketed_by_sub_concept
            .entry((sub.clone(), canon.to_string()))
            .or_default();
        for p in pts {
            let b = (p.valid_at_ms / 300_000) * 300_000;
            buckets
                .entry(b)
                .and_modify(|v| {
                    if p.value > *v {
                        *v = p.value;
                    }
                })
                .or_insert(p.value);
        }
    }
    const CROSS_DOMAIN_PAIRS: &[(&str, &str)] = &[
        ("config_change_event", "error_rate_spike"),
        ("config_change_event", "latency_degradation"),
        ("config_change_event", "availability_drop"),
        ("traffic_load_surge", "cpu_saturation"),
        ("traffic_load_surge", "cost_anomaly_spike"),
        ("cpu_saturation", "latency_degradation"),
        ("memory_pressure", "error_rate_spike"),
        ("availability_drop", "error_rate_spike"),
    ];
    let subs_seen: std::collections::BTreeSet<String> = bucketed_by_sub_concept
        .keys()
        .map(|(s, _)| s.clone())
        .collect();
    for sub in &subs_seen {
        for &(c_con, e_con) in CROSS_DOMAIN_PAIRS {
            let (Some(cb), Some(eb)) = (
                bucketed_by_sub_concept.get(&(sub.clone(), c_con.to_string())),
                bucketed_by_sub_concept.get(&(sub.clone(), e_con.to_string())),
            ) else {
                continue;
            };
            if cb.len() < 8 || eb.len() < 8 {
                continue;
            }
            let cause_s = MetricTimeSeries {
                concept: c_con.to_string(),
                points: cb.iter().map(|(&t, &v)| TelemetryPoint { valid_at_ms: t, value: v }).collect(),
            };
            let effect_s = MetricTimeSeries {
                concept: e_con.to_string(),
                points: eb.iter().map(|(&t, &v)| TelemetryPoint { valid_at_ms: t, value: v }).collect(),
            };
            let verdict = infer_temporal_causal_verdict(
                &cause_s, &effect_s, &[], &base_graph, cutoff_ms, 300_000, 3,
            );
            evaluated += 1;
            let rec = CausalEdgeEvidenceRecord {
                subscription_id: sub.clone(),
                cause_concept: c_con.to_string(),
                relation_type: String::from("cross_domain_temporal_causes"),
                effect_concept: e_con.to_string(),
                evidence_grade: String::from(grade_slug(verdict.grade)),
                optimal_lag_seconds: i64::try_from(verdict.optimal_lag_steps.saturating_mul(300)).unwrap_or(0),
                granger_r2_gain: verdict.forward_granger_r2_gain.clamp(0.0, 1.0),
                confounder_controlled: !verdict.confounder_blocked && verdict.unmeasured_confounders.is_empty(),
                counterfactual_verified: matches!(
                    verdict.grade,
                    CausalEvidenceGrade::QuasiExperimental | CausalEvidenceGrade::InterventionalVerified
                ),
                evidence_cutoff_iso: now_iso.to_string(),
                graph_digest: live_graph_digest.clone(),
            };
            if let Ok(sql) = build_upsert_causal_edge_evidence_sql(&rec) {
                if client.simple_query(&sql).await.is_ok() {
                    persisted_edges += 1;
                }
            }
        }
    }

    // 3. Two-Layer Incident RCA over highest-stress observed resource + persist verdict & auto-preregister HOT ticket
    let mut rca_abstained = true;
    let peak_resource = by_resource_concepts
        .iter()
        .filter(|(_, list)| list.len() >= 2)
        .max_by(|(_, a), (_, b)| {
            let peak = |l: &Vec<(String, Vec<TelemetryPoint>)>| -> f64 {
                l.iter()
                    .flat_map(|(_, pts)| pts.iter().map(|p| p.value))
                    .fold(0.0_f64, f64::max)
            };
            peak(a).total_cmp(&peak(b))
        });
    if let Some(((sub, rid), concept_list)) = peak_resource {
        if let Some((sym_idx, (sym_raw, sym_pts))) = concept_list.iter().enumerate().max_by(|(_, a), (_, b)| {
            let a_last = a.1.last().map_or(0.0, |p| p.value);
            let b_last = b.1.last().map_or(0.0, |p| p.value);
            a_last.total_cmp(&b_last)
        }) {
            let sym = MetricTimeSeries {
                concept: crate::telemetry_concept_map::canonical_concept_for_metric(sym_raw).to_string(),
                points: sym_pts.clone(),
            };
            let cands: Vec<MetricTimeSeries> = concept_list
                .iter()
                .enumerate()
                .filter(|(idx, _)| *idx != sym_idx)
                .take(4)
                .map(|(_, (c, p))| MetricTimeSeries {
                    concept: crate::telemetry_concept_map::canonical_concept_for_metric(c).to_string(),
                    points: p.clone(),
                })
                .collect();
            let rca = diagnose_azure_incident_two_layer(
                rid,
                &sym,
                &cands,
                &base_graph,
                cutoff_ms,
                now_ms.saturating_sub(60_000),
                now_ms,
                300_000,
                &BTreeMap::new(),
            );
            rca_abstained = rca.abstained;
            if !rca.abstained {
                let rca_id = format!(
                    "rca:two-layer:{}:{}",
                    rid.rsplit('/').next().unwrap_or(rid).chars().take(40).collect::<String>(),
                    rca.symptom_concept.chars().take(32).collect::<String>()
                );
                let rca_payload = json!({
                    "rca_id": rca_id,
                    "subscription_id": sub,
                    "resource_id": rid,
                    "symptom_concept": rca.symptom_concept,
                    "physical_root_cause": rca.physical_root_cause,
                    "failure_class": rca.failure_class.slug(),
                    "granger_r2_gain": rca.granger_r2_gain,
                    "do_impact_score": rca.do_impact_score,
                    "mttd_ms": rca.mttd_ms,
                    "blindspot_detected": rca.blindspot_detected,
                    "why_missed_code": rca.why_missed_code,
                    "recommended_guard": rca.recommended_guard,
                    "graph_digest": live_graph_digest,
                    "recorded_at": now_iso,
                    "execution_authority": false,
                    "self_reward": 0.0,
                });
                let rid_q = fdai_http_runtime::pg_adapter::pg_quote_literal(rid);
                let rca_id_q = fdai_http_runtime::pg_adapter::pg_quote_literal(&rca_id);
                let rca_props_q = fdai_http_runtime::pg_adapter::pg_quote_literal(&rca_payload.to_string());
                let kv_key_q = fdai_http_runtime::pg_adapter::pg_quote_literal("temporal-causal:latest-rca");
                let rca_sql = format!(
                    "INSERT INTO state_kv (key, value, updated_at) VALUES ({kv_key_q}, {rca_props_q}::jsonb, NOW()) \
                     ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW(); \
                     INSERT INTO ontology_resource (id, object_type, properties, created_at, updated_at) \
                     SELECT {rca_id_q}, 'CausalHypothesis', {rca_props_q}::jsonb, NOW(), NOW() \
                     WHERE EXISTS (SELECT 1 FROM ontology_resource r WHERE r.id = {rid_q}) \
                     ON CONFLICT (id) DO UPDATE SET properties = EXCLUDED.properties, updated_at = NOW(); \
                     INSERT INTO ontology_link (link_type, from_id, to_id, properties) \
                     SELECT 'evidence_supports_hypothesis', r.id, {rca_id_q}, '{{}}'::jsonb \
                     FROM ontology_resource r \
                     WHERE r.id = {rid_q} AND EXISTS (SELECT 1 FROM ontology_resource h WHERE h.id = {rca_id_q}) \
                     ON CONFLICT (from_id, link_type, to_id) DO NOTHING;"
                );
                let _ = client.simple_query(&rca_sql).await;
                let _ = crate::operational_alert_dispatcher::dispatch_operational_alert(
                    Some(&mut client),
                    crate::operational_alert_dispatcher::OperationalAlertEvent {
                        source: String::from("temporal_causal_worker"),
                        alert_kind: String::from("two_layer_rca"),
                        severity: if rca.blindspot_detected || rca.do_impact_score >= 0.60 {
                            crate::operational_alert_dispatcher::AlertSeverity::High
                        } else {
                            crate::operational_alert_dispatcher::AlertSeverity::Medium
                        },
                        subscription_id: sub.clone(),
                        resource_id: rid.clone(),
                        title: format!("Two-Layer RCA: {} -> {}", rca.physical_root_cause, rca.symptom_concept),
                        summary: format!(
                            "failure_class={} granger_r2={:.3} do_impact={:.3} blindspot={} recommended_guard={}",
                            rca.failure_class.slug(), rca.granger_r2_gain, rca.do_impact_score, rca.blindspot_detected, rca.recommended_guard
                        ),
                        recommended_guard: Some(rca.recommended_guard.clone()),
                        evidence_digest: live_graph_digest.clone(),
                        observed_at: now_iso.to_string(),
                    },
                )
                .await;

                // Auto-preregister a HOT forecast ticket for external settlement if none is currently open for this scope
                let scope_q = fdai_http_runtime::pg_adapter::pg_quote_literal(rid);
                let open_chk = format!(
                    "SELECT count(*) FROM hot_forecast_ticket \
                     WHERE domain_slug = 'temporal-causal-rca' AND target_scope = {scope_q} AND settlement_status = 'open'"
                );
                let has_open = client
                    .simple_query(&open_chk)
                    .await
                    .ok()
                    .and_then(|q| q.rows.first().and_then(|r| r.first()).and_then(|c| c.as_deref()).and_then(|s| s.parse::<i64>().ok()))
                    .unwrap_or(1)
                    > 0;
                if !has_open {
                    let baseline = sym_pts.last().map_or(0.5, |p| p.value).clamp(0.05, 0.99);
                    let pred_out = (baseline * (1.0 - rca.do_impact_score.clamp(0.05, 0.65))).clamp(0.02, 0.95);
                    let outcome = TwinBranchOutcome {
                        branch_id: format!("rca-auto-{now_ms}"),
                        action_type_id: rca.recommended_guard.clone(),
                        predicted_outcome: pred_out,
                        conformal_interval: ConformalInterval {
                            lower: (pred_out - 0.12).max(0.0),
                            point: pred_out,
                            upper: (pred_out + 0.12).min(1.0),
                            target_coverage: 0.90,
                        },
                        converged: true,
                        steps_executed: 1,
                        inhibited_edges: 0,
                        uncertain_edges: 0,
                        scenario_digest: live_graph_digest.clone(),
                    };
                    let ticket = build_twin_preregistration_ticket(
                        now_ms.max(1),
                        "temporal-causal-rca",
                        rid,
                        &outcome,
                        baseline,
                        true,
                        now_ms,
                    );
                    let rec = HotForecastTicketRecord {
                        ticket_id: i64::try_from(ticket.ticket_id.max(1)).unwrap_or(1),
                        domain_slug: ticket.domain_slug,
                        target_scope: ticket.target_scope,
                        action_type_id: ticket.action_type_id,
                        pre_registered_s1_conf: ticket.pre_registered_s1_conf,
                        predicted_rel_gain: ticket.predicted_rel_gain,
                        predicted_outcome: pred_out,
                        conformal_lower: (pred_out - 0.12).max(0.0),
                        conformal_upper: (pred_out + 0.12).min(1.0),
                        registered_unix_ms: i64::try_from(ticket.registered_unix_ms).unwrap_or(0),
                        ttl_ms: i64::try_from(ticket.ttl_ms).unwrap_or(1_800_000),
                    };
                    if let Ok(ins_sql) = build_insert_hot_forecast_ticket_sql(&rec) {
                        let _ = client.simple_query(&ins_sql).await;
                    }
                }
            }
        }
    }

    // 4. Expanded structured horizontal preventive gap abduction (13 resource types, JSON property parsing)
    let mut persisted_gaps = 0usize;
    let inv_sql = "SELECT id, COALESCE(properties->>'type', ''), \
                          COALESCE(properties->'properties'->>'subscriptionId', 'default'), \
                          COALESCE(properties::text, '{}') \
                   FROM ontology_resource \
                   WHERE object_type = 'Resource' \
                     AND properties->>'type' IN ( \
                         'compute.vm', 'compute.vm-scale-set', 'postgresql-server', 'kubernetes-cluster', \
                         'key-vault', 'app-service', 'web-app', 'function-app', 'container-app', \
                         'database.sql', 'database.cosmos', 'cache.redis', 'ai.openai' \
                     ) \
                   ORDER BY updated_at DESC LIMIT 200";
    if let Ok(qr) = client.simple_query(inv_sql).await {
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
            let (guards, _) = crate::telemetry_concept_map::evaluate_resource_guards_from_json(rtype, &props_val);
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
    WorkerPassStats {
        evaluated,
        persisted_edges,
        hypotheses_distilled,
        confounders_checked,
        persisted_gaps,
        settled_tickets,
        rca_abstained,
        err_opt: None,
    }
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
            if let Ok(exp_sql) = build_settle_hot_forecast_ticket_sql(tid, "expired", pred_out, 0.25) {
                let _ = client.simple_query(&exp_sql).await;
            }
            continue;
        }
        let scope_q = fdai_http_runtime::pg_adapter::pg_quote_literal(scope);
        let escaped_scope: String = scope
            .chars()
            .flat_map(|c| match c {
                '\\' | '%' | '_' => vec!['\\', c],
                other => vec![other],
            })
            .collect();
        let scope_like = fdai_http_runtime::pg_adapter::pg_quote_literal(&format!("%{escaped_scope}%"));
        // 1st priority: independent_effect_observation table (authoritative post-action verification)
        let ieo_sql = format!(
            "SELECT outcome FROM independent_effect_observation \
             WHERE outcome IN ('verified', 'failed') \
               AND (observation_id ILIKE {scope_like} ESCAPE '\\' OR receipt::text ILIKE {scope_like} ESCAPE '\\') \
               AND (EXTRACT(EPOCH FROM recorded_at) * 1000)::bigint >= {reg_ms} \
             ORDER BY recorded_at DESC LIMIT 1"
        );
        let mut independent_after: Option<f64> = None;
        if let Ok(ieo_qr) = client.simple_query(&ieo_sql).await {
            if let Some(outcome_str) = ieo_qr.rows.first().and_then(|r| r.first()).and_then(|c| c.as_deref()) {
                independent_after = match outcome_str.trim() {
                    "verified" => Some(0.0),
                    "failed" => Some((pred_out + pred_gain).max(0.1) * 1.1),
                    _ => None,
                };
            }
        }
        // 2nd priority: live azure_telemetry_series observation after registration timestamp
        // normalized to [0.0, 1.0] so raw percentage/count scales never skew HOT Brier settlement.
        if independent_after.is_none() {
            let obs_sql = format!(
                "SELECT value, metric_or_change_concept FROM azure_telemetry_series \
                 WHERE resource_id = {scope_q} \
                   AND (EXTRACT(EPOCH FROM valid_at) * 1000)::bigint >= {reg_ms} \
                 ORDER BY valid_at DESC LIMIT 1"
            );
            if let Ok(obs_qr) = client.simple_query(&obs_sql).await {
                if let Some(row) = obs_qr.rows.first() {
                    let raw = row.first().and_then(|c| c.as_deref()).and_then(|s| s.parse::<f64>().ok()).filter(|v| v.is_finite());
                    let con = row.get(1).and_then(|c| c.as_deref()).unwrap_or("");
                    independent_after = raw.map(|v| normalize_telemetry_settlement_value(con, v));
                }
            }
        }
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
                    title: format!("HOT Calibration Drift on domain '{domain}' (Brier={:.3})", post.hot_brier_error),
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

    #[test]
    fn telemetry_settlement_normalization_bounds_percentages_and_counts_into_unit_interval() {
        assert!((normalize_telemetry_settlement_value("percentage_cpu", 88.5) - 0.885).abs() < 1e-6);
        assert!((normalize_telemetry_settlement_value("log_error_rate", 0.15) - 0.15).abs() < 1e-6);
        let bounded = normalize_telemetry_settlement_value("active_connections", 120.0);
        assert!((0.0..=1.0).contains(&bounded) && bounded < 0.80, "must avoid x/(1+x) saturation: {bounded}");
        assert_eq!(normalize_telemetry_settlement_value("cpu", f64::NAN), 0.0);
    }

    #[test]
    fn latest_telemetry_window_sql_selects_most_recent_rows_before_chronological_sort() {
        let sql = build_latest_telemetry_window_sql(4_000);
        assert!(sql.contains("ORDER BY valid_at DESC LIMIT 4000"));
        assert!(sql.ends_with("ORDER BY valid_at ASC"));
    }

    #[test]
    fn grade_slug_matches_postgres_check_constraint_vocabulary() {
        assert_eq!(grade_slug(CausalEvidenceGrade::InsufficientEvidence), "insufficient_evidence");
        assert_eq!(grade_slug(CausalEvidenceGrade::TemporalGrangerSupported), "temporal_granger_supported");
        assert_eq!(grade_slug(CausalEvidenceGrade::QuasiExperimental), "quasi_experimental");
        assert_eq!(grade_slug(CausalEvidenceGrade::InterventionalVerified), "interventional_verified");
    }

    #[test]
    fn bidirectional_pair_discovers_reverse_alphabetical_causality_and_valid_sha256_digest() {
        // Cause "db_latency_ms" sorts AFTER effect "app_error_rate" alphabetically.
        let mut db_pts = Vec::new();
        let mut err_pts = Vec::new();
        let mut prev_db = 0.2_f64;
        for t in 0..28_i64 {
            let db = ((t as f64) * 0.7).sin() * 2.5 + ((t % 4) as f64) * 0.4;
            let err = 0.85 * prev_db + if t % 3 == 0 { 0.05 } else { -0.05 };
            prev_db = db;
            let ts = 1_700_000_000_000 + t * 60_000;
            db_pts.push(TelemetryPoint { valid_at_ms: ts, value: db });
            err_pts.push(TelemetryPoint { valid_at_ms: ts, value: err });
        }
        let s_app = MetricTimeSeries { concept: String::from("app_error_rate"), points: err_pts };
        let s_db = MetricTimeSeries { concept: String::from("db_latency_ms"), points: db_pts };
        let topo = build_azure_failure_ontology_graph();
        let (verdict, _) = evaluate_bidirectional_pair_verdict(
            &s_app,
            &s_db,
            &[],
            &topo,
            1_700_002_000_000,
            120_000,
            3,
        );
        assert_eq!(verdict.cause_concept, "db_latency_ms");
        assert_eq!(verdict.effect_concept, "app_error_rate");
        assert_eq!(verdict.grade, CausalEvidenceGrade::TemporalGrangerSupported);

        let dig = canonical_causal_worker_digest(
            "sub-1",
            &verdict.cause_concept,
            &verdict.effect_concept,
            verdict.aligned_samples,
            grade_slug(verdict.grade),
            "2026-12-13T00:00:00Z",
        );
        assert!(fdai_domain_core::ontology_catalog::is_sha256_digest(&dig), "invalid digest: {dig}");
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
