//! Periodic Mandatory 35-Control Security Observer (`Heimdall` / `Huginn`, strictly read-only).
//!
//! Coordinates three deterministic read-only evaluation lanes:
//! - Fast Security Lane (default 5m): ARG snapshot diffing + Activity Log caller join (`pq-02`, `al-*`)
//! - Baseline & Anomaly Lane (default 15m): App Service/Slot 14d KST off-hours 3x & Entra/KV/AOAI/Egress (`pq-01`, `ex-*`)
//! - Weekly Drift & Opt-in Kudu Lane (default 7d / Opt-in 1h): `WEBSITE_RUN_FROM_PACKAGE!=1` / SCM Basic Auth
//!   inventory & metadata-only Kudu Read-Only probe (`pq-03`).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
    evaluate_mandatory_monitoring, mandatory_35_control_ids, AoaiUsageWindowSample,
    AppDeploymentEvent, AppServiceConfigDriftSample, AppServiceTrafficSample, CostUsageSpikeSample,
    DefenderPlanPosture, EgressFlowSample, EntraSpAuditEvent, InfraDriftDelta,
    KeyVaultAccessSample, KuduArtifactProbeSnapshot, MandatoryArmEvent, MandatoryMonitoringInput,
    MandatoryMonitoringPolicy, MandatoryMonitoringReport, SpSignInSample, MANDATORY_CONTROL_COUNT,
};
use fdai_http_runtime::axum::{
    extract::State,
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use fdai_http_runtime::serde::{Deserialize, Serialize};
use fdai_http_runtime::serde_json::json;
use tokio::sync::RwLock;

pub mod arg_and_kudu;
#[cfg(test)]
mod tests;

pub use arg_and_kudu::{
    diff_arg_snapshots_to_infra_deltas, extract_weekly_app_config_drift,
    parse_kudu_readonly_probe_metadata, validate_kudu_readonly_probe_target, ArgSecuritySnapshot,
    ResourceCallerAttribution, ARG_NSG_AND_SQL_FW_KQL, ARG_PUBLIC_IPS_KQL,
    ARG_SUBNET_DELEGATIONS_KQL, ARG_WEB_SITES_AND_SLOTS_KQL,
};

pub const DEFAULT_FAST_SECURITY_LANE_SECS: u64 = 300;
pub const DEFAULT_BASELINE_ANOMALY_LANE_SECS: u64 = 900;
pub const DEFAULT_WEEKLY_DRIFT_LANE_SECS: u64 = 7 * 24 * 3_600;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MandatoryMonitoringObserverConfig {
    pub enabled: bool,
    pub fast_lane_interval_secs: u64,
    pub baseline_lane_interval_secs: u64,
    pub weekly_drift_interval_secs: u64,
    pub policy: MandatoryMonitoringPolicy,
}

impl MandatoryMonitoringObserverConfig {
    #[must_use]
    pub fn from_env() -> Self {
        let enabled = env_bool("FDAI_MANDATORY_MONITORING_ENABLED", true);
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
                    if let Ok(parsed) = fdai_http_runtime::serde_json::from_str::<MandatoryMonitoringPolicy>(&raw) {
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
}

#[derive(Clone)]
pub struct MandatoryMonitoringObserverState {
    config: Arc<MandatoryMonitoringObserverConfig>,
    previous_arg_by_sub: Arc<RwLock<BTreeMap<String, ArgSecuritySnapshot>>>,
    last_report: Arc<RwLock<Option<MandatoryMonitoringReport>>>,
}

impl MandatoryMonitoringObserverState {
    #[must_use]
    pub fn from_env() -> Self {
        Self::new(MandatoryMonitoringObserverConfig::from_env())
    }

    #[must_use]
    pub fn new(config: MandatoryMonitoringObserverConfig) -> Self {
        Self {
            config: Arc::new(config),
            previous_arg_by_sub: Arc::new(RwLock::new(BTreeMap::new())),
            last_report: Arc::new(RwLock::new(None)),
        }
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
            guard.insert(sub_key, curr_snap);
        }

        let input = MandatoryMonitoringInput {
            now_ms,
            arm_events: req.arm_events,
            app_traffic_samples: req.app_traffic_samples,
            infra_drift_deltas: infra_deltas,
            app_deployments: req.app_deployments,
            weekly_app_config_samples: req.weekly_app_config_samples,
            kudu_artifact_snapshots: req.kudu_artifact_snapshots,
            entra_signins: Vec::new(),
            sp_audit_events: req.sp_audit_events,
            sp_signin_samples: req.sp_signin_samples,
            kv_access_samples: req.kv_access_samples,
            aoai_usage_samples: req.aoai_usage_samples,
            egress_flow_samples: req.egress_flow_samples,
            cost_usage_spikes: req.cost_usage_spikes,
            defender_postures: req.defender_postures,
        };

        let report = evaluate_mandatory_monitoring(&input, &self.config.policy);
        *self.last_report.write().await = Some(report.clone());
        report
    }
}

pub fn build_mandatory_monitoring_routes(state: MandatoryMonitoringObserverState) -> Router {
    Router::new()
        .route("/api/v1/mandatory-monitoring/status", get(handle_status))
        .route("/api/v1/mandatory-monitoring/evaluate", post(handle_evaluate))
        .with_state(state)
}

async fn handle_status(State(state): State<MandatoryMonitoringObserverState>) -> impl IntoResponse {
    let last_report = state.last_report.read().await.clone();
    (
        StatusCode::OK,
        Json(json!({
            "enabled": state.config.enabled,
            "execution_authority": false,
            "total_controls_registered": MANDATORY_CONTROL_COUNT,
            "control_ids": mandatory_35_control_ids(),
            "kudu_artifact_probe_opt_in": state.config.policy.enable_kudu_artifact_probe,
            "lanes": {
                "fast_security_secs": state.config.fast_lane_interval_secs,
                "baseline_anomaly_secs": state.config.baseline_lane_interval_secs,
                "weekly_drift_secs": state.config.weekly_drift_interval_secs,
            },
            "last_report": last_report,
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
