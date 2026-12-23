//! Periodic Mandatory 35-Control Security Observer (`Heimdall` / `Huginn`, strictly read-only).
//!
//! Coordinates three deterministic read-only evaluation lanes + real-time Azure Monitor webhook ingress:
//! - Fast Security Lane (default 5m): ARG snapshot diffing + Activity Log caller join (`pq-02`, `al-*`)
//! - Baseline & Anomaly Lane (default 15m): App Service/Slot 14d KST off-hours 3x & Entra/KV/AOAI/Egress (`pq-01`, `ex-*`)
//! - Weekly Drift & Opt-in Kudu Lane (default 7d / Opt-in 1h): Read-Only ARM `WEBSITE_RUN_FROM_PACKAGE!=1` /
//!   SCM Basic Auth inventory & metadata-only Kudu Read-Only probe (`pq-03`).
//! - Real-Time Webhook Ingress (`/api/v1/mandatory-monitoring/webhook/azure-alert`): Common Alert Schema
//!   parser + ARG stopped-state enricher + Teams/SMS vs suppression verdict.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use fdai_domain_core::subscription_security_shield::entra_signin_detector::EntraSignInRecord;
use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
    evaluate_mandatory_monitoring, mandatory_35_control_ids, AoaiUsageWindowSample,
    AppDeploymentEvent, AppServiceConfigDriftSample, AppServiceTrafficSample, CostUsageSpikeSample,
    DefenderPlanPosture, EgressFlowSample, EntraCaPolicyAuditEvent, EntraRiskEventSample,
    EntraSpAuditEvent, InfraDriftDelta, KeyVaultAccessSample, KuduArtifactProbeSnapshot,
    MandatoryArmEvent, MandatoryMonitoringInput, MandatoryMonitoringPolicy,
    MandatoryMonitoringReport, SpSignInSample, TelemetryTableHealth, MANDATORY_CONTROL_COUNT,
};
use fdai_http_runtime::axum::{
    extract::State,
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use fdai_http_runtime::serde::{Deserialize, Serialize};
use fdai_http_runtime::serde_json::{json, Value};
use tokio::sync::RwLock;

pub mod arg_and_kudu;
pub mod persistence;
#[cfg(test)]
mod tests;
pub mod webhook_and_enricher;

pub use arg_and_kudu::{
    build_arm_appsettings_list_url, diff_arg_snapshots_to_infra_deltas,
    extract_run_from_package_flag_from_arm_appsettings, extract_weekly_app_config_drift,
    merge_weekly_app_config_drift, parse_kudu_readonly_probe_metadata,
    validate_kudu_readonly_probe_target, ArgSecuritySnapshot, KuduProbePaths,
    ResourceCallerAttribution, ARG_NSG_AND_SQL_FW_KQL, ARG_PAAS_PUBLIC_ACCESS_KQL,
    ARG_PUBLIC_IPS_KQL, ARG_SUBNET_DELEGATIONS_KQL, ARG_WEB_SITES_AND_SLOTS_KQL,
};
pub use persistence::{
    build_upsert_arg_snapshot_sql, build_upsert_baseline_sql, MandatoryObserverPersistence,
    MANDATORY_OBSERVER_DDL_SQL,
};
pub use webhook_and_enricher::{
    evaluate_azure_alert_webhook, parse_azure_common_alert_schema, WebhookAlertDispatchResult,
};

pub const DEFAULT_FAST_SECURITY_LANE_SECS: u64 = 300;
pub const DEFAULT_BASELINE_ANOMALY_LANE_SECS: u64 = 900;
pub const DEFAULT_WEEKLY_DRIFT_LANE_SECS: u64 = 7 * 24 * 3_600;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MandatoryMonitoringObserverConfig {
    pub enabled: bool,
    #[serde(default)]
    pub scheduler_enabled: bool,
    pub fast_lane_interval_secs: u64,
    pub baseline_lane_interval_secs: u64,
    pub weekly_drift_interval_secs: u64,
    pub policy: MandatoryMonitoringPolicy,
}

impl MandatoryMonitoringObserverConfig {
    #[must_use]
    pub fn from_env() -> Self {
        let enabled = env_bool("FDAI_MANDATORY_MONITORING_ENABLED", true);
        let scheduler_enabled = env_bool("FDAI_MANDATORY_SCHEDULER_ENABLED", false);
        let fast_lane_interval_secs =
            env_u64("FDAI_MANDATORY_FAST_INTERVAL_SECS", DEFAULT_FAST_SECURITY_LANE_SECS)
                .clamp(60, 3_600);
        let baseline_lane_interval_secs = env_u64(
            "FDAI_MANDATORY_BASELINE_INTERVAL_SECS",
            DEFAULT_BASELINE_ANOMALY_LANE_SECS,
        )
        .clamp(300, 7_200);
        let weekly_drift_interval_secs = env_u64(
            "FDAI_MANDATORY_WEEKLY_DRIFT_SECS",
            DEFAULT_WEEKLY_DRIFT_LANE_SECS,
        )
        .clamp(3_600, 30 * 24 * 3_600);

        let mut policy = MandatoryMonitoringPolicy::default();
        if let Ok(path) = std::env::var("FDAI_MANDATORY_POLICY_PATH") {
            let trimmed = path.trim();
            if !trimmed.is_empty() {
                if let Ok(raw) = std::fs::read_to_string(trimmed) {
                    if let Ok(parsed) =
                        fdai_http_runtime::serde_json::from_str::<MandatoryMonitoringPolicy>(&raw)
                    {
                        policy = parsed;
                    }
                }
            }
        }
        // Opt-in Kudu probe flag always respects explicit env override (default false).
        if std::env::var("FDAI_MANDATORY_KUDU_PROBE_ENABLED").is_ok() {
            policy.enable_kudu_artifact_probe =
                env_bool("FDAI_MANDATORY_KUDU_PROBE_ENABLED", false);
        }

        Self {
            enabled,
            scheduler_enabled,
            fast_lane_interval_secs,
            baseline_lane_interval_secs,
            weekly_drift_interval_secs,
            policy,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct MandatoryEvaluationRequest {
    #[serde(default)]
    pub now_ms: Option<i64>,
    #[serde(default)]
    pub arm_events: Vec<MandatoryArmEvent>,
    #[serde(default)]
    pub app_traffic_samples: Vec<AppServiceTrafficSample>,
    #[serde(default)]
    pub infra_drift_deltas: Vec<InfraDriftDelta>,
    #[serde(default)]
    pub arg_snapshot: Option<ArgSecuritySnapshot>,
    #[serde(default)]
    pub caller_attributions: BTreeMap<String, ResourceCallerAttribution>,
    #[serde(default)]
    pub app_deployments: Vec<AppDeploymentEvent>,
    #[serde(default)]
    pub weekly_app_config_samples: Vec<AppServiceConfigDriftSample>,
    #[serde(default)]
    pub kudu_artifact_snapshots: Vec<KuduArtifactProbeSnapshot>,
    #[serde(default)]
    pub entra_signins: Vec<EntraSignInRecord>,
    #[serde(default)]
    pub entra_risk_events: Vec<EntraRiskEventSample>,
    #[serde(default)]
    pub entra_ca_policy_events: Vec<EntraCaPolicyAuditEvent>,
    #[serde(default)]
    pub sp_audit_events: Vec<EntraSpAuditEvent>,
    #[serde(default)]
    pub sp_signin_samples: Vec<SpSignInSample>,
    #[serde(default)]
    pub kv_access_samples: Vec<KeyVaultAccessSample>,
    #[serde(default)]
    pub aoai_usage_samples: Vec<AoaiUsageWindowSample>,
    #[serde(default)]
    pub egress_flow_samples: Vec<EgressFlowSample>,
    #[serde(default)]
    pub cost_usage_spikes: Vec<CostUsageSpikeSample>,
    #[serde(default)]
    pub defender_postures: Vec<DefenderPlanPosture>,
    #[serde(default)]
    pub telemetry_table_health: Vec<TelemetryTableHealth>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ObserverLaneMetrics {
    pub fast_lane_ticks: u64,
    pub fast_lane_last_tick_ms: i64,
    pub baseline_lane_ticks: u64,
    pub baseline_lane_last_tick_ms: i64,
    pub weekly_lane_ticks: u64,
    pub weekly_lane_last_tick_ms: i64,
    pub webhook_alerts_received: u64,
    pub webhook_alerts_dispatched: u64,
    pub webhook_alerts_suppressed: u64,
}

#[derive(Clone)]
pub struct MandatoryMonitoringObserverState {
    config: Arc<MandatoryMonitoringObserverConfig>,
    previous_arg_by_sub: Arc<RwLock<BTreeMap<String, ArgSecuritySnapshot>>>,
    last_report: Arc<RwLock<Option<MandatoryMonitoringReport>>>,
    last_table_health: Arc<RwLock<Vec<TelemetryTableHealth>>>,
    lane_metrics: Arc<RwLock<ObserverLaneMetrics>>,
    persistence: Arc<MandatoryObserverPersistence>,
}

impl MandatoryMonitoringObserverState {
    #[must_use]
    pub fn from_env() -> Self {
        Self::new_with_persistence(
            MandatoryMonitoringObserverConfig::from_env(),
            MandatoryObserverPersistence::from_env(),
        )
    }

    #[must_use]
    pub fn new(config: MandatoryMonitoringObserverConfig) -> Self {
        Self::new_with_persistence(config, MandatoryObserverPersistence::default())
    }

    #[must_use]
    pub fn new_with_persistence(
        config: MandatoryMonitoringObserverConfig,
        persistence: MandatoryObserverPersistence,
    ) -> Self {
        Self {
            config: Arc::new(config),
            previous_arg_by_sub: Arc::new(RwLock::new(BTreeMap::new())),
            last_report: Arc::new(RwLock::new(None)),
            last_table_health: Arc::new(RwLock::new(Vec::new())),
            lane_metrics: Arc::new(RwLock::new(ObserverLaneMetrics::default())),
            persistence: Arc::new(persistence),
        }
    }

    /// Spawns the 3-Lane read-only background heartbeat & observation scheduler when
    /// `enabled && scheduler_enabled` (strictly `execution_authority = false`).
    pub fn spawn_background_lanes_if_enabled(&self) {
        if !self.config.enabled || !self.config.scheduler_enabled {
            return;
        }
        let fast_state = self.clone();
        let fast_secs = self.config.fast_lane_interval_secs;
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(fast_secs));
            ticker.tick().await;
            loop {
                ticker.tick().await;
                let mut m = fast_state.lane_metrics.write().await;
                m.fast_lane_ticks = m.fast_lane_ticks.saturating_add(1);
                m.fast_lane_last_tick_ms = current_unix_ms();
            }
        });

        let base_state = self.clone();
        let base_secs = self.config.baseline_lane_interval_secs;
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(base_secs));
            ticker.tick().await;
            loop {
                ticker.tick().await;
                let mut m = base_state.lane_metrics.write().await;
                m.baseline_lane_ticks = m.baseline_lane_ticks.saturating_add(1);
                m.baseline_lane_last_tick_ms = current_unix_ms();
            }
        });

        let weekly_state = self.clone();
        let weekly_secs = self.config.weekly_drift_interval_secs;
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(weekly_secs));
            ticker.tick().await;
            loop {
                ticker.tick().await;
                let mut m = weekly_state.lane_metrics.write().await;
                m.weekly_lane_ticks = m.weekly_lane_ticks.saturating_add(1);
                m.weekly_lane_last_tick_ms = current_unix_ms();
            }
        });
    }

    /// Evaluates submitted telemetry + optional ARG generation diff against all 35 controls.
    pub async fn evaluate_cycle(
        &self,
        req: MandatoryEvaluationRequest,
    ) -> MandatoryMonitoringReport {
        let now_ms = req.now_ms.unwrap_or_else(current_unix_ms);
        let mut infra_deltas = req.infra_drift_deltas;

        if let Some(curr_snap) = req.arg_snapshot {
            let sub_key = curr_snap.subscription_id.trim().to_ascii_lowercase();
            let mut guard = self.previous_arg_by_sub.write().await;
            if let Some(prev_snap) = guard.get(&sub_key) {
                let mut diffed = diff_arg_snapshots_to_infra_deltas(
                    prev_snap,
                    &curr_snap,
                    &req.caller_attributions,
                    now_ms,
                );
                infra_deltas.append(&mut diffed);
            }
            guard.insert(sub_key, curr_snap.clone());
            drop(guard);
            // Best-effort durable PostgreSQL write when configured (non-fatal on offline dev).
            let _ = self.persistence.persist_arg_snapshot(&curr_snap, now_ms).await;
        }

        if !req.telemetry_table_health.is_empty() {
            *self.last_table_health.write().await = req.telemetry_table_health.clone();
        }

        let input = MandatoryMonitoringInput {
            now_ms,
            arm_events: req.arm_events,
            app_traffic_samples: req.app_traffic_samples,
            infra_drift_deltas: infra_deltas,
            app_deployments: req.app_deployments,
            weekly_app_config_samples: req.weekly_app_config_samples,
            kudu_artifact_snapshots: req.kudu_artifact_snapshots,
            entra_signins: req.entra_signins,
            entra_risk_events: req.entra_risk_events,
            entra_ca_policy_events: req.entra_ca_policy_events,
            sp_audit_events: req.sp_audit_events,
            sp_signin_samples: req.sp_signin_samples,
            kv_access_samples: req.kv_access_samples,
            aoai_usage_samples: req.aoai_usage_samples,
            egress_flow_samples: req.egress_flow_samples,
            cost_usage_spikes: req.cost_usage_spikes,
            defender_postures: req.defender_postures,
            telemetry_table_health: req.telemetry_table_health,
        };

        let report = evaluate_mandatory_monitoring(&input, &self.config.policy);
        *self.last_report.write().await = Some(report.clone());
        report
    }

    /// Processes an incoming Azure Monitor Common Alert Schema webhook payload (P0-4).
    pub async fn ingest_azure_alert_webhook(&self, payload: &Value) -> WebhookAlertDispatchResult {
        let now_ms = current_unix_ms();
        let arg_cache = self.previous_arg_by_sub.read().await;
        let result = evaluate_azure_alert_webhook(payload, &self.config.policy, &arg_cache, now_ms);
        drop(arg_cache);

        let mut m = self.lane_metrics.write().await;
        m.webhook_alerts_received = m.webhook_alerts_received.saturating_add(1);
        if result.dispatch_action == "suppressed" {
            m.webhook_alerts_suppressed = m.webhook_alerts_suppressed.saturating_add(1);
        } else {
            m.webhook_alerts_dispatched = m.webhook_alerts_dispatched.saturating_add(1);
        }
        result
    }
}

pub fn build_mandatory_monitoring_routes(state: MandatoryMonitoringObserverState) -> Router {
    Router::new()
        .route("/api/v1/mandatory-monitoring/status", get(handle_status))
        .route("/api/v1/mandatory-monitoring/health", get(handle_health))
        .route("/api/v1/mandatory-monitoring/evaluate", post(handle_evaluate))
        .route(
            "/api/v1/mandatory-monitoring/webhook/azure-alert",
            post(handle_azure_alert_webhook),
        )
        .with_state(state)
}

async fn handle_status(State(state): State<MandatoryMonitoringObserverState>) -> impl IntoResponse {
    let last_report = state.last_report.read().await.clone();
    let lane_metrics = state.lane_metrics.read().await.clone();
    (
        StatusCode::OK,
        Json(json!({
            "enabled": state.config.enabled,
            "scheduler_enabled": state.config.scheduler_enabled,
            "pg_persistence_configured": state.persistence.is_pg_configured(),
            "execution_authority": false,
            "total_controls_registered": MANDATORY_CONTROL_COUNT,
            "control_ids": mandatory_35_control_ids(),
            "kudu_artifact_probe_opt_in": state.config.policy.enable_kudu_artifact_probe,
            "lanes": {
                "fast_security_secs": state.config.fast_lane_interval_secs,
                "baseline_anomaly_secs": state.config.baseline_lane_interval_secs,
                "weekly_drift_secs": state.config.weekly_drift_interval_secs,
            },
            "lane_metrics": lane_metrics,
            "last_report": last_report,
        })),
    )
}

async fn handle_health(State(state): State<MandatoryMonitoringObserverState>) -> impl IntoResponse {
    let table_health = state.last_table_health.read().await.clone();
    let silent_tables: Vec<String> = table_health
        .iter()
        .filter(|t| t.row_count_24h == 0)
        .map(|t| t.table_name.clone())
        .collect();
    let lane_metrics = state.lane_metrics.read().await.clone();
    (
        StatusCode::OK,
        Json(json!({
            "status": if silent_tables.is_empty() { "healthy" } else { "degraded_telemetry_silence" },
            "silent_tables_24h": silent_tables,
            "observed_tables": table_health,
            "pg_persistence_configured": state.persistence.is_pg_configured(),
            "lane_metrics": lane_metrics,
        })),
    )
}

async fn handle_evaluate(
    State(state): State<MandatoryMonitoringObserverState>,
    Json(req): Json<MandatoryEvaluationRequest>,
) -> impl IntoResponse {
    let report = state.evaluate_cycle(req).await;
    (StatusCode::OK, Json(report))
}

async fn handle_azure_alert_webhook(
    State(state): State<MandatoryMonitoringObserverState>,
    Json(payload): Json<Value>,
) -> impl IntoResponse {
    let result = state.ingest_azure_alert_webhook(&payload).await;
    (StatusCode::OK, Json(result))
}

fn current_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn env_bool(key: &str, default: bool) -> bool {
    std::env::var(key)
        .ok()
        .map(|v| {
            let low = v.trim().to_ascii_lowercase();
            matches!(low.as_str(), "1" | "true" | "yes" | "on" | "enabled")
        })
        .unwrap_or(default)
}

fn env_u64(key: &str, default: u64) -> u64 {
    std::env::var(key)
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(default)
}
