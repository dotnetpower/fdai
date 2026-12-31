// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Periodic Mandatory 35-Control Security Observer (`Heimdall` / `Huginn`, strictly read-only).
//!
//! Coordinates three deterministic read-only evaluation lanes + authenticated Azure Monitor webhook
//! ingress + Policy-Dependent Readiness reporting (`false_healthy_blocked = true`):
//! - Fast Security Lane (default 5m): ARG snapshot diffing + Activity Log caller join (`pq-02`, `al-*`)
//! - Baseline & Anomaly Lane (default 15m): App Service/Slot 14d KST off-hours 3x & Entra/KV/AOAI/Egress (`pq-01`, `ex-*`)
//! - Weekly Drift & Opt-in Kudu Lane (default 7d / Opt-in 1h): Read-Only ARM `WEBSITE_RUN_FROM_PACKAGE!=1` /
//!   SCM Basic Auth inventory & metadata-only Kudu Read-Only probe (`pq-03`).
//! - Authenticated Webhook Ingress (`/api/v1/mandatory-monitoring/webhook/azure-alert`): Common Alert Schema
//!   parser + rolling 65m ARM correlation buffer + ARG stopped-state enricher + `operational_alert_dispatcher`
//!   forwarding so alerts persist to `state_kv` and surface in Console/Teams/SMS.
//! - Operational Readiness Endpoint (`/api/v1/mandatory-monitoring/readiness`): surfaces every control's
//!   policy-dependent non-operating states, missing allowlists/baselines, 24h silence, and Azure prerequisites.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::operational_alert_dispatcher::{
    alert_id, amend_security_alert, dispatch_security_alert, forget_told_alert, note_lasting, reopen_security_alert, resolve_conditional_alert, AlertSeverity, OperationalAlertEvent,
};
use fdai_domain_core::subscription_security_shield::entra_signin_detector::EntraSignInRecord;
use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
    apply_activity_log_coverage, evaluate_mandatory_monitoring,
    evaluate_mandatory_monitoring_readiness, is_posture_finding, mandatory_control_ids,
ActivityLogCoverageReport, ActivityLogCoverageState, 
    AoaiUsageWindowSample, AppDeploymentEvent, AppServiceConfigDriftSample,
    AppServiceTrafficSample, CostUsageSpikeSample, DefenderPlanPosture, EgressEvidence, EgressFlowSample,
    EntraCaPolicyAuditEvent, EntraDirectoryAuditEvent, EntraRiskEventSample, EntraSpAuditEvent, InfraDriftDelta,
    IdentitySourceStatus, KeyVaultAccessSample, KuduArtifactProbeSnapshot, MandatoryArmEvent, MandatoryControlFinding,
    MandatoryEvaluationStatus, MandatoryMonitoringInput, MandatoryMonitoringPolicy,
    MandatoryMonitoringReadinessReport, MandatoryMonitoringReport,
    MandatoryMonitoringRuntimeContext, MandatoryPriority,
    MandatoryRolloutMode, SpSignInSample, TelemetryTableHealth, MANDATORY_CONTROL_COUNT,
};
use fdai_http_runtime::axum::{
    extract::{DefaultBodyLimit, RawQuery, State},
    http::{header, HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use fdai_http_runtime::ring::digest::{digest, SHA256};
use fdai_http_runtime::serde::{Deserialize, Serialize};
use fdai_http_runtime::serde_json::{json, Value};
use fdai_http_runtime::{format_utc_rfc3339_now, AuthError, OperatorAuthenticator, OperatorRole};
use tokio::sync::RwLock;

mod act_course;
mod actor_roles;
mod activity_log_coverage;
mod ai_usage;
pub mod activity_log_direct;
mod attack_chain;
mod breach_investigation;
mod activity_log_lane;
pub(crate) use activity_log_lane::controls_judge_subscription;
pub mod alert_intake;
pub mod arg_and_kudu;
pub mod baselines;
pub mod collectors;
pub mod database_firewalls;
mod defender_plans;
mod dispatch_log;
mod extension_installs;
mod identity_logs;
mod joined_alerts;
mod firewall_logs;
mod flow_log_blobs;
mod log_volume;
pub(crate) mod missed_alerts;
mod network_egress;
mod own_installation;
mod proven_ends;
mod production_groups;
mod virtual_hubs;
pub mod lanes;
pub mod persistence;
mod resource_settings;
pub(crate) mod source_windows;
pub mod telemetry_source;
#[cfg(test)]
mod evidence_mapping_tests;
#[cfg(test)]
mod lane_tests;
#[cfg(test)]
mod live_event_tests;
#[cfg(test)]
mod tests;
pub mod webhook_and_enricher;

pub use baselines::{KstHourBaselineStore, LearnedIdentityBaselines};
pub use collectors::MandatoryCollectionConfig;
pub use lanes::{KuduKnownArtifacts, LaneStatus};
pub use telemetry_source::{KuduGetRequest, LiveAzureTelemetrySource, MandatoryTelemetrySource};

pub use arg_and_kudu::{
    build_arm_appsettings_list_url, diff_arg_snapshots_to_infra_deltas,
    extract_basic_auth_map_from_arg_rows, extract_run_from_package_flag_from_arm_appsettings,
    extract_weekly_app_config_drift, merge_weekly_app_config_drift,
    merge_weekly_app_config_drift_with_basic_auth, parse_kudu_readonly_probe_metadata,
    validate_kudu_readonly_probe_target, ArgSecuritySnapshot, KuduProbePaths,
    ResourceCallerAttribution, ARG_BASIC_AUTH_POLICIES_KQL, ARG_NSG_KQL,
    ARG_PAAS_PUBLIC_ACCESS_KQL, ARG_PUBLIC_IPS_KQL, ARG_SUBNET_DELEGATIONS_KQL,
    ARG_WEB_SITES_AND_SLOTS_KQL,
};
pub use persistence::{
    build_upsert_arg_snapshot_sql, build_upsert_baseline_sql,
    parse_log_observer_state_kv_status, parse_log_observer_state_kv_table_health,
    MandatoryObserverPersistence, MANDATORY_OBSERVER_TABLES,
};
pub use webhook_and_enricher::{
    evaluate_azure_alert_webhook, evaluate_azure_alert_webhook_with_history,
    parse_azure_common_alert_schema, WebhookAlertDispatchResult,
};

pub const DEFAULT_FAST_SECURITY_LANE_SECS: u64 = 300;
pub const DEFAULT_BASELINE_ANOMALY_LANE_SECS: u64 = 900;
pub const DEFAULT_WEEKLY_DRIFT_LANE_SECS: u64 = 7 * 24 * 3_600;
const MAX_REQUEST_BODY_BYTES: usize = 2 * 1024 * 1024;
const ROLLING_ARM_EVENT_TTL_MS: i64 = 65 * 60 * 1_000;
const MAX_ROLLING_ARM_EVENTS: usize = 4_096;
/// The same while a part of the past is missing. Over the limit the oldest go, which were read first.
const MAX_CATCH_UP_ARM_EVENTS: usize = 8_192;
/// Events this near to a missing part can belong together with what is read there.
const BORDER_MS: i64 = ROLLING_ARM_EVENT_TTL_MS + activity_log_direct::DIRECT_OVERLAP_MS;
/// Sources of the Activity Log, by the name of their read position.
const ACTIVITY_SOURCES: [&str; 2] = [activity_log_direct::SOURCE_ACTIVITY_LOG_DIRECT, "la_azure_activity_10m"];

fn is_near(borders: &[i64], at_ms: i64) -> bool {
    borders.iter().any(|border| border.abs_diff(at_ms) <= BORDER_MS.unsigned_abs())
}
/// The day by which a posture finding is noted.
const POSTURE_DAY_MS: i64 = 24 * 60 * 60 * 1_000;

/// Hex SHA-256 identity of a finding for dispatch idempotency. An event keeps its own time. A posture
/// finding carries the evaluation time, so only its day counts.
fn finding_dispatch_digest(f: &MandatoryControlFinding) -> String {
    let time_key = if is_posture_finding(f) {
        f.event_time_ms.div_euclid(POSTURE_DAY_MS)
    } else {
        f.event_time_ms
    };
    let input = format!(
        "{}|{}|{}|{}|{}",
        f.control_id,
        f.target_resource,
        f.actor,
        time_key,
        f.evidence.join(",")
    );
    digest(&SHA256, input.as_bytes())
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MandatoryMonitoringObserverConfig {
    pub enabled: bool,
    #[serde(default)]
    pub scheduler_enabled: bool,
    pub fast_lane_interval_secs: u64,
    pub baseline_lane_interval_secs: u64,
    pub weekly_drift_interval_secs: u64,
    pub policy: MandatoryMonitoringPolicy,
    #[serde(default = "default_policy_source")]
    pub policy_source: String,
    #[serde(default)]
    pub policy_load_error: Option<String>,
    /// Dedicated webhook shared secret (`FDAI_MANDATORY_WEBHOOK_TOKEN`); never serialized.
    #[serde(skip)]
    pub webhook_secret_token: Option<String>,
}

fn default_policy_source() -> String {
    String::from("default")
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
        let mut policy_source = String::from("default");
        let mut policy_load_error = None;

        if let Ok(path) = std::env::var("FDAI_MANDATORY_POLICY_PATH") {
            let trimmed = path.trim();
            if !trimmed.is_empty() {
                policy_source = trimmed.to_string();
                match std::fs::read_to_string(trimmed) {
                    Ok(raw) => {
                        match fdai_http_runtime::serde_json::from_str::<MandatoryMonitoringPolicy>(
                            &raw,
                        ) {
                            Ok(parsed) => {
                                policy = parsed;
                            }
                            Err(err) => {
                                policy_load_error = Some(format!("policy_json_parse_error: {err}"));
                            }
                        }
                    }
                    Err(err) => {
                        policy_load_error = Some(format!("policy_file_read_error: {err}"));
                    }
                }
            }
        } else if let Ok(inline_json) = fdai_contracts::runtime_settings::var("FDAI_MANDATORY_POLICY_JSON") {
            let trimmed = inline_json.trim();
            if !trimmed.is_empty() {
                policy_source = String::from("env:FDAI_MANDATORY_POLICY_JSON");
                match fdai_http_runtime::serde_json::from_str::<MandatoryMonitoringPolicy>(trimmed) {
                    Ok(parsed) => {
                        policy = parsed;
                    }
                    Err(err) => {
                        policy_load_error = Some(format!("policy_inline_json_parse_error: {err}"));
                    }
                }
            }
        }
        // Opt-in Kudu probe flag always respects explicit env override (default false).
        if fdai_contracts::runtime_settings::var("FDAI_MANDATORY_KUDU_PROBE_ENABLED").is_ok() {
            policy.enable_kudu_artifact_probe =
                env_bool("FDAI_MANDATORY_KUDU_PROBE_ENABLED", false);
        }

        let webhook_secret_token = std::env::var("FDAI_MANDATORY_WEBHOOK_TOKEN")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());

        Self {
            enabled,
            scheduler_enabled,
            fast_lane_interval_secs,
            baseline_lane_interval_secs,
            weekly_drift_interval_secs,
            policy,
            policy_source,
            policy_load_error,
            webhook_secret_token,
        }
    }

    #[must_use]
    pub fn webhook_auth_configured(&self) -> bool {
        self.webhook_secret_token.is_some()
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
    /// Additional per-subscription ARG generations (live fast lane, multi-subscription).
    #[serde(default)]
    pub arg_snapshots: Vec<ArgSecuritySnapshot>,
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
    /// Firewall threats and changed ways to the internet (internal only).
    #[serde(skip)]
    pub egress_evidence: EgressEvidence,
    #[serde(default)]
    pub cost_usage_spikes: Vec<CostUsageSpikeSample>,
    #[serde(default)]
    pub defender_postures: Vec<DefenderPlanPosture>,
    #[serde(default)]
    pub telemetry_table_health: Vec<TelemetryTableHealth>,
    #[serde(default)]
    pub entra_directory_events: Vec<EntraDirectoryAuditEvent>,
    /// The fast lane read the complete Activity Log window (internal only, like coverage).
    #[serde(skip)]
    pub activity_log_observed: bool,
    /// Where this cycle's Entra records came from.
    pub identity_sources: IdentitySourceStatus,
    /// Controls whose log sources were read completely and are known to deliver (internal only).
    #[serde(skip)]
    pub observed_controls: Option<BTreeSet<String>>,
    /// Coverage snapshot computed by the weekly lane (internal only; external `/evaluate` pushes
    /// cannot assert coverage). `None` => the latest stored snapshot is applied.
    #[serde(skip)]
    pub activity_log_coverage: Option<ActivityLogCoverageReport>,
    /// Lane-level abstentions (e.g. `la_result_truncated`) applied after evaluation.
    #[serde(skip)]
    pub lane_abstentions: Vec<LaneAbstention>,
}

/// Controls a lane could not evaluate completely this cycle (never reported `Compliant`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LaneAbstention {
    pub source: String,
    pub reason: String,
    pub controls: Vec<String>,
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
    #[serde(default)]
    pub operational_alerts_emitted: u64,
    #[serde(default)]
    pub rolling_arm_events_buffered: usize,
    #[serde(default)]
    pub pg_hydrated_subscriptions: usize,
    #[serde(default)]
    pub kudu_lane_ticks: u64,
    #[serde(default)]
    pub kudu_lane_last_tick_ms: i64,
    /// Violations dispatched (and paged at full priority) with a `[shadow]` title because the
    /// control is still in `shadow` rollout mode (G7).
    #[serde(default)]
    pub shadow_findings_recorded: u64,
    /// Identical findings (same evidence digest) suppressed by observer-level idempotency.
    #[serde(default)]
    pub duplicate_dispatch_suppressed: u64,
    /// Activity Log events already present in the rolling ring (overlapping 10m pulls) dropped.
    #[serde(default)]
    pub duplicate_arm_events_dropped: u64,
    #[serde(default)]
    pub lane_collect_errors: u64,
    #[serde(default)]
    pub pg_hydrated_arm_ring_events: usize,
    /// LA queries whose single-request row count reached the row cap (affected controls abstain).
    #[serde(default)]
    pub la_result_truncated: u64,
    /// Activity Log rows dropped because the same event was read from more than one workspace.
    #[serde(default)]
    pub duplicate_activity_rows_dropped: u64,
    /// Console-only (Medium) alerts raised because the non-covered subscription set changed.
    #[serde(default)]
    pub activity_log_coverage_alerts_emitted: u64,
}

/// Persisted coverage snapshot + digest of the last alerted non-covered set.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CoverageStateBlob {
    pub report: Option<ActivityLogCoverageReport>,
    pub alerted_digest: Option<String>,
}

/// Judged events remembered beyond the ring, so that a long catch-up does not judge them again.
const MAX_SEEN_EVENTS: usize = 30_000;

#[derive(Clone)]
pub struct MandatoryMonitoringObserverState {
    config: Arc<MandatoryMonitoringObserverConfig>,
    previous_arg_by_sub: Arc<RwLock<BTreeMap<String, ArgSecuritySnapshot>>>,
    rolling_arm_events: Arc<RwLock<VecDeque<MandatoryArmEvent>>>,
    last_report: Arc<RwLock<Option<MandatoryMonitoringReport>>>,
    last_table_health: Arc<RwLock<Vec<TelemetryTableHealth>>>,
    last_log_observer_error: Arc<RwLock<Option<String>>>,
    last_persistence_error: Arc<RwLock<Option<String>>>,
    lane_metrics: Arc<RwLock<ObserverLaneMetrics>>,
    persistence: Arc<MandatoryObserverPersistence>,
    collection: Arc<MandatoryCollectionConfig>,
    telemetry_source: Option<Arc<dyn MandatoryTelemetrySource>>,
    baselines: Arc<RwLock<KstHourBaselineStore>>,
    learned: Arc<RwLock<LearnedIdentityBaselines>>,
    kudu_known: Arc<RwLock<BTreeMap<String, KuduKnownArtifacts>>>,
    app_inventory: Arc<RwLock<Vec<collectors::AppInventoryEntry>>>,
    lane_status: Arc<RwLock<BTreeMap<String, LaneStatus>>>,
    dispatch_log: Arc<tokio::sync::Mutex<dispatch_log::DispatchLog>>,
    /// Up to where every source was read; the next read starts there.
    source_positions: Arc<RwLock<source_windows::SourcePositions>>,
    /// Edges of the parts of the Activity Log that were read, while something between them is missing.
    activity_borders: Arc<RwLock<Vec<i64>>>,
    /// Reads of the Activity Log that take longer than one cycle.
    unfinished_reads: Arc<tokio::sync::Mutex<activity_log_direct::UnfinishedReads>>,
    /// Whether acts were judged before what came shortly before them was read: in the last cycle, and in this one.
    is_present_unfinished: Arc<RwLock<(bool, bool)>>,
    /// Activity Log events judged so far: `identity hash -> (event time, had request details)`.
    seen_events: Arc<RwLock<BTreeMap<String, (i64, bool)>>>,
    /// Source of every kind of Entra record in the latest cycle.
    identity_sources: Arc<RwLock<IdentitySourceStatus>>,
    account_ids: Arc<RwLock<actor_roles::AccountIds>>,
    /// What the installation of FDAI provably did, by the last read of the log.
    installation: Arc<RwLock<Vec<crate::azure_log_observer::install_roles::Done>>>,
    /// Readings of app settings by the installer that an update can still explain.
    may_be_update: Arc<RwLock<Vec<crate::azure_log_observer::install_roles::Done>>>,
    /// The same for another FDAI that somebody installs, with its resource group.
    other_installations: Arc<RwLock<Vec<(String, crate::azure_log_observer::install_roles::Done)>>>,
    /// The one search for alerts that an earlier version lost.
    recheck: Arc<tokio::sync::Mutex<missed_alerts::Recheck>>,
    recent_signins: Arc<tokio::sync::Mutex<identity_logs::RecentSignIns>>,
    /// Since when an app has been seen stopped.
    stopped_since: Arc<RwLock<BTreeMap<String, i64>>>,
    /// Settings that writes left behind, to recognise a repeated write.
    known_settings: Arc<RwLock<resource_settings::KnownSettings>>,
    /// Ways from each network to the internet, and which machines they led over.
    egress_state: Arc<RwLock<network_egress::EgressPathState>>,
    flow_logs: Arc<flow_log_blobs::FlowLogReader>,
    /// When the list prices of the Defender plans were read, and the prices.
    defender_prices: Arc<tokio::sync::Mutex<(i64, BTreeMap<String, f64>)>>,
    /// Day whose log volume was judged last.
    log_volume_day: Arc<std::sync::atomic::AtomicI64>,
    /// When this process began to check, so that a restart does not read as a failure.
    checks_started_ms: Arc<std::sync::atomic::AtomicI64>,
    /// When the production resource groups were last read.
    production_read_ms: Arc<std::sync::atomic::AtomicI64>,
    /// The baseline lane counted the tables itself; the counts of the log observer cover a shorter time.
    table_health_measured: Arc<std::sync::atomic::AtomicBool>,
    lane_locks: Arc<[tokio::sync::Mutex<()>; 4]>,
    /// `azure_log_observer` workspace discovery cache `(refreshed_at_ms, customerIds)`.
    discovered_workspaces: Arc<RwLock<(i64, Vec<String>)>>,
    /// Latest per-source workspace failures (`source -> workspace -> sanitized reason`).
    workspace_failures: Arc<RwLock<BTreeMap<String, BTreeMap<String, String>>>>,
    /// Latest Activity Log coverage snapshot + alerted digest.
    coverage: Arc<RwLock<CoverageStateBlob>>,
    /// Azure scope saved in Settings `(loaded_at_ms, scopes)`.
    saved_scopes: Arc<RwLock<(i64, Vec<activity_log_lane::SavedScope>)>>,
    activity_log_direct: Arc<RwLock<Option<activity_log_lane::DirectReadRecord>>>,
    /// Latest result of each control, kept across lanes that do not evaluate it.
    control_results: Arc<RwLock<activity_log_lane::ControlResults>>,
    /// Facts and cases about possible breaches.
    investigation: Arc<tokio::sync::Mutex<breach_investigation::Investigation>>,
    /// One reader of the records of a case at a time.
    record_reads: Arc<tokio::sync::Semaphore>,
    alert_intake: Arc<RwLock<alert_intake::AlertIntakeRuntime>>,
    alert_intake_settings: Arc<alert_intake::AlertIntakeSettings>,
}

impl MandatoryMonitoringObserverState {
    /// Production wiring: env config + PG persistence + live keyless Azure telemetry source.
    #[must_use]
    pub fn from_env() -> Self {
        Self::new_with_persistence(
            MandatoryMonitoringObserverConfig::from_env(),
            MandatoryObserverPersistence::from_env(),
        )
        .with_collection_config(MandatoryCollectionConfig::from_env())
        .with_telemetry_source(Arc::new(LiveAzureTelemetrySource::from_env()))
        .with_alert_intake(alert_intake::AlertIntakeSettings::from_env())
    }

    /// Overrides where Azure Monitor alerts are read from.
    #[must_use]
    pub fn with_alert_intake(mut self, settings: alert_intake::AlertIntakeSettings) -> Self {
        self.alert_intake_settings = Arc::new(settings);
        self
    }

    /// Overrides the read-only telemetry source (live Azure or a test mock).
    #[must_use]
    pub fn with_telemetry_source(mut self, source: Arc<dyn MandatoryTelemetrySource>) -> Self {
        self.telemetry_source = Some(source);
        self
    }

    /// Overrides subscription / workspace / bound configuration for live lanes.
    #[must_use]
    pub fn with_collection_config(mut self, collection: MandatoryCollectionConfig) -> Self {
        self.collection = Arc::new(collection);
        self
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
        let initial_pg_err = persistence.dsn_config_error().map(String::from);
        Self {
            config: Arc::new(config),
            previous_arg_by_sub: Arc::new(RwLock::new(BTreeMap::new())),
            rolling_arm_events: Arc::new(RwLock::new(VecDeque::new())),
            last_report: Arc::new(RwLock::new(None)),
            last_table_health: Arc::new(RwLock::new(Vec::new())),
            last_log_observer_error: Arc::new(RwLock::new(None)),
            last_persistence_error: Arc::new(RwLock::new(initial_pg_err)),
            lane_metrics: Arc::new(RwLock::new(ObserverLaneMetrics::default())),
            persistence: Arc::new(persistence),
            collection: Arc::new(MandatoryCollectionConfig::default()),
            telemetry_source: None,
            baselines: Arc::new(RwLock::new(KstHourBaselineStore::default())),
            learned: Arc::new(RwLock::new(LearnedIdentityBaselines::default())),
            kudu_known: Arc::new(RwLock::new(BTreeMap::new())),
            app_inventory: Arc::new(RwLock::new(Vec::new())),
            lane_status: Arc::new(RwLock::new(BTreeMap::new())),
            dispatch_log: Arc::default(),
            production_read_ms: Arc::default(),
            source_positions: Arc::default(),
            activity_borders: Arc::default(),
            unfinished_reads: Arc::default(),
            is_present_unfinished: Arc::default(),
            seen_events: Arc::default(),
            identity_sources: Arc::default(),
            account_ids: Arc::default(),
            installation: Arc::default(),
            may_be_update: Arc::default(),
            other_installations: Arc::default(),
            recheck: Arc::default(),
            recent_signins: Arc::default(),
            stopped_since: Arc::default(),
            known_settings: Arc::default(),
            egress_state: Arc::default(),
            flow_logs: Arc::default(),
            defender_prices: Arc::default(),
            log_volume_day: Arc::default(),
            checks_started_ms: Arc::default(),
            table_health_measured: Arc::default(),
            lane_locks: Arc::new([
                tokio::sync::Mutex::new(()),
                tokio::sync::Mutex::new(()),
                tokio::sync::Mutex::new(()),
                tokio::sync::Mutex::new(()),
            ]),
            discovered_workspaces: Arc::new(RwLock::new((0, Vec::new()))),
            workspace_failures: Arc::new(RwLock::new(BTreeMap::new())),
            coverage: Arc::new(RwLock::new(CoverageStateBlob::default())),
            saved_scopes: Arc::new(RwLock::new((0, Vec::new()))),
            activity_log_direct: Arc::new(RwLock::new(None)),
            control_results: Arc::new(RwLock::new(BTreeMap::new())),
            investigation: Arc::default(),
            record_reads: Arc::new(tokio::sync::Semaphore::new(1)),
            alert_intake: Arc::new(RwLock::new(alert_intake::AlertIntakeRuntime::default())),
            alert_intake_settings: Arc::new(alert_intake::AlertIntakeSettings::default()),
        }
    }

    /// Hydrates previously persisted ARG snapshots from PostgreSQL so restarts preserve
    /// `pq-02` diff history and `al-05` stopped-app enrichment (BUG-03).
    ///
    /// `false` means that something could not be read. The lanes must not start then: they would
    /// overwrite the saved read positions and lose what happened while this process was down.
    pub async fn hydrate_from_persistence(&self) -> bool {
        if !self.persistence.is_pg_configured() {
            return true;
        }
        let mut complete = true;
        match self.persistence.load_arg_snapshots().await {
            Ok(loaded) => {
                let count = loaded.len();
                if count > 0 {
                    let mut guard = self.previous_arg_by_sub.write().await;
                    for (sub, snap) in loaded {
                        guard.entry(sub).or_insert(snap);
                    }
                }
                *self.last_persistence_error.write().await = None;
                self.lane_metrics.write().await.pg_hydrated_subscriptions = count;
            }
            Err(err) => {
                complete = false;
                *self.last_persistence_error.write().await = Some(err);
            }
        }
        // G10: rolling 65m ARM ring survives restarts (EX-03 60m RBAC->listKeys correlation).
        let now_ms = current_unix_ms();
        match self
            .persistence
            .load_state_blobs(persistence::ARM_RING_BLOB_KEY, false, now_ms)
            .await
        {
            Ok(blobs) => {
                if let Some((_, blob)) = blobs.into_iter().next() {
                    let events = lanes::decode_arm_ring_blob(&blob);
                    let n = self.merge_hydrated_ring(events).await;
                    self.lane_metrics.write().await.pg_hydrated_arm_ring_events = n;
                }
            }
            Err(err) => {
                complete = false;
                *self.last_persistence_error.write().await = Some(err);
            }
        }
        if let Err(err) = self.hydrate_lane_state(now_ms).await {
            complete = false;
            *self.last_persistence_error.write().await = Some(err);
        }
        self.sync_table_health_from_pg_observer().await;
        complete
    }

    /// Reads the saved state, waiting for the database as long as it takes. Nothing is lost
    /// meanwhile, because the lanes continue from the saved positions.
    async fn hydrate_until_complete(&self) {
        let mut wait_secs = 2_u64;
        while !self.hydrate_from_persistence().await {
            tokio::time::sleep(Duration::from_secs(wait_secs)).await;
            wait_secs = (wait_secs * 2).min(60);
        }
    }

    /// Merges events into the ring (deduplicated, time-ordered, bounded). An event is kept for the
    /// correlation time after the newest one, so events read late still find their neighbours. While a
    /// part of the past is missing, the events at its edges stay as well.
    async fn merge_ring(&self, events: Vec<MandatoryArmEvent>, now_ms: i64) -> usize {
        let borders = self.activity_borders.read().await.clone();
        let mut ring = self.rolling_arm_events.write().await;
        let oldest_new = events.iter().map(|e| e.timestamp_ms).min().unwrap_or(now_ms);
        let mut seen: BTreeSet<(i64, String, String, String)> = ring.iter().map(arm_event_key).collect();
        let mut merged: Vec<MandatoryArmEvent> = ring.drain(..).collect();
        merged.extend(events.into_iter().filter(|ev| seen.insert(arm_event_key(ev))));
        merged.sort_by_key(|e| e.timestamp_ms);
        let cutoff = oldest_new.min(now_ms).saturating_sub(ROLLING_ARM_EVENT_TTL_MS);
        merged.retain(|e| e.timestamp_ms >= cutoff || is_near(&borders, e.timestamp_ms));
        // A long catch-up brings more than the ring holds; its edges are chosen once it is noted as read.
        let limit = if borders.is_empty() { MAX_ROLLING_ARM_EVENTS } else { MAX_CATCH_UP_ARM_EVENTS };
        let start = merged.len().saturating_sub(limit);
        ring.extend(merged.into_iter().skip(start));
        let len = ring.len();
        drop(ring);
        self.lane_metrics.write().await.rolling_arm_events_buffered = len;
        len
    }

    /// Notes, before the events of a cycle are judged, which parts of the past are missing after it.
    pub(crate) async fn note_activity_borders(&self, covers: &[(String, String, i64, i64)]) {
        let mut positions = self.source_positions.read().await.clone();
        for (source, key, from, to) in covers {
            positions.cover(source, key, *from, *to);
        }
        *self.activity_borders.write().await = self.borders_of(&positions).await;
    }

    /// Edges of what was read, while something before the newest acts is missing: after a stop, and while
    /// a crowded read goes on.
    async fn borders_of(&self, positions: &source_windows::SourcePositions) -> Vec<i64> {
        if self.is_present_unfinished.read().await.1 {
            return positions.edges(&ACTIVITY_SOURCES);
        }
        positions.borders(&ACTIVITY_SOURCES)
    }

    /// Drops the events that no later read can need: those far from now and from every missing part.
    /// `false` while nothing is missing, because then the time alone decides.
    pub(crate) async fn keep_events_near_borders(&self, now_ms: i64) -> bool {
        let positions = self.source_positions.read().await.clone();
        let borders = self.borders_of(&positions).await;
        self.activity_borders.write().await.clone_from(&borders);
        if borders.is_empty() {
            return false;
        }
        let mut ring = self.rolling_arm_events.write().await;
        let recent = now_ms.saturating_sub(source_windows::NEWEST_FIRST_MS + BORDER_MS);
        ring.retain(|e| e.timestamp_ms >= recent || is_near(&borders, e.timestamp_ms));
        let len = ring.len();
        drop(ring);
        self.lane_metrics.write().await.rolling_arm_events_buffered = len;
        true
    }

    pub(crate) async fn save_ring(&self, now_ms: i64) {
        if !self.persistence.is_pg_configured() {
            return;
        }
        let ring: Vec<MandatoryArmEvent> = self.rolling_arm_events.read().await.iter().cloned().collect();
        let blob = lanes::encode_arm_ring_blob(&ring, MAX_CATCH_UP_ARM_EVENTS);
        self.save_blob(persistence::ARM_RING_BLOB_KEY, &blob, now_ms).await;
    }

    /// Takes over the saved ring as it is: how old its events are says nothing before the first read.
    pub(crate) async fn merge_hydrated_ring(&self, events: Vec<MandatoryArmEvent>) -> usize {
        let now_ms = events.iter().map(|e| e.timestamp_ms).max().unwrap_or(0);
        self.merge_ring(events, now_ms).await
    }

    /// Snapshot of the rolling ARM ring (tests / diagnostics).
    pub async fn rolling_arm_events_snapshot(&self) -> Vec<MandatoryArmEvent> {
        self.rolling_arm_events.read().await.iter().cloned().collect()
    }

    /// Syncs live Log Analytics table row counts & observer error status persisted by
    /// `azure_log_observer` in `state_kv` (GAP-7 / P3-07).
    pub async fn sync_table_health_from_pg_observer(&self) {
        if !self.persistence.is_pg_configured() {
            return;
        }
        match self.persistence.load_live_log_table_health_with_status().await {
            Ok((tables, observer_err)) => {
                *self.last_log_observer_error.write().await = observer_err;
                // Taking turns would make silent tables look healthy for minutes at a time.
                let measured = self.table_health_measured.load(std::sync::atomic::Ordering::Relaxed);
                if !tables.is_empty() && !measured {
                    *self.last_table_health.write().await = tables;
                }
            }
            Err(err) => {
                *self.last_log_observer_error.write().await = Some(err);
            }
        }
    }

    /// Spawns startup PG hydration + 3-Lane read-only background heartbeat & observation scheduler
    /// when `enabled && scheduler_enabled` (strictly `execution_authority = false`).
    pub fn spawn_background_lanes_if_enabled(&self) {
        let state = self.clone();
        if self.config.enabled && self.config.scheduler_enabled {
            self.checks_started_ms.store(current_unix_ms(), std::sync::atomic::Ordering::Relaxed);
            // Before the saved state is read. Meanwhile the log observer reads the acts of the last half
            // hour, and without this it raises an alert for each one that the controls judge.
            self.start_judging_activity();
        }
        tokio::spawn(async move {
            state.hydrate_until_complete().await;
            if state.config.enabled && state.config.scheduler_enabled {
                state.spawn_lanes();
            }
        });
    }

    fn start_judging_activity(&self) {
        if self.collection.activity_log_direct {
            activity_log_lane::start_judging_activity(current_unix_ms());
        }
    }

    fn spawn_lanes(&self) {
        self.start_judging_activity();
        // Deliveries deferred before a restart are sent even when no new alert arrives.
        crate::operational_alert_dispatcher::ensure_delivery_worker();
        if let Ok(Some(cfg)) = &self.alert_intake_settings.event_hub {
            tokio::spawn(self.clone().run_alert_intake(cfg.clone()));
        }
        let state = self.clone();
        crate::keep_running::keep_running("missed-alerts", move || state.clone().look_for_missed_alerts());
        let state = self.clone();
        crate::keep_running::keep_running("proven-ends", move || state.clone().keep_ending_proven_alerts());
        let lanes_cfg: [(&'static str, u64, u64, usize); 4] = [
            (lanes::LANE_FAST, self.config.fast_lane_interval_secs, 20, 0),
            (lanes::LANE_BASELINE, self.config.baseline_lane_interval_secs, 60, 1),
            (lanes::LANE_WEEKLY, self.config.weekly_drift_interval_secs, 120, 2),
            (lanes::LANE_KUDU, self.collection.kudu_interval_secs, 180, 3),
        ];
        for (lane, secs, startup_delay_secs, lock_idx) in lanes_cfg {
            let state = self.clone();
            crate::keep_running::keep_running("mandatory-monitoring", move || {
                let state = state.clone();
                async move {
                tokio::time::sleep(Duration::from_secs(startup_delay_secs)).await;
                let mut ticker = tokio::time::interval(Duration::from_secs(secs.max(60)));
                ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                loop {
                    ticker.tick().await;
                    state.bump_lane_tick(lane).await;
                    // Single-flight per lane: a slow run never overlaps the next tick.
                    let Ok(_guard) = state.lane_locks[lock_idx].try_lock() else {
                        continue;
                    };
                    if lane == lanes::LANE_BASELINE {
                        state.sync_table_health_from_pg_observer().await;
                    }
                    let _ = state.run_lane_once(lane).await;
                }
            }
            });
        }
    }

    async fn bump_lane_tick(&self, lane: &str) {
        let now = current_unix_ms();
        let mut m = self.lane_metrics.write().await;
        match lane {
            lanes::LANE_FAST => {
                m.fast_lane_ticks = m.fast_lane_ticks.saturating_add(1);
                m.fast_lane_last_tick_ms = now;
            }
            lanes::LANE_BASELINE => {
                m.baseline_lane_ticks = m.baseline_lane_ticks.saturating_add(1);
                m.baseline_lane_last_tick_ms = now;
            }
            lanes::LANE_WEEKLY => {
                m.weekly_lane_ticks = m.weekly_lane_ticks.saturating_add(1);
                m.weekly_lane_last_tick_ms = now;
            }
            _ => {
                m.kudu_lane_ticks = m.kudu_lane_ticks.saturating_add(1);
                m.kudu_lane_last_tick_ms = now;
            }
        }
    }

    /// Maps a violated finding to its operational alert severity/title under the control's
    /// rollout mode (G7). Notification is never gated by rollout mode: both `shadow` and `active`
    /// dispatch at the control's full priority (High => critical, Medium => high), so the
    /// outbound webhook/Teams/SMS path always pages. `shadow` only marks the title with a
    /// `[shadow]` prefix (false-positive review period) and keeps any automated execution off.
    #[must_use]
    pub fn dispatch_severity_and_title(
        policy: &MandatoryMonitoringPolicy,
        f: &MandatoryControlFinding,
    ) -> (AlertSeverity, String, bool) {
        let severity = match f.priority {
            MandatoryPriority::High => AlertSeverity::Critical,
            MandatoryPriority::Medium => AlertSeverity::High,
        };
        match policy.rollout_mode_for(&f.control_id) {
            MandatoryRolloutMode::Shadow => (severity, format!("[shadow] {}", f.title_en), true),
            MandatoryRolloutMode::Active => (severity, f.title_en.clone(), false),
        }
    }

    /// Queues every violation that was not alerted before and saves the queue. `false` means the
    /// queue is only in memory, so the evidence must not be marked as read yet.
    async fn enqueue_findings(&self, findings: &[MandatoryControlFinding]) -> bool {
        if findings.iter().any(act_course::is_counted) {
            self.refresh_production_groups(current_unix_ms()).await;
        }
        let mut log = self.dispatch_log.lock().await;
        log.told_at_ms = current_unix_ms();
        let waiting = log.pending.len();
        let held = self.with_held(&mut log, findings, current_unix_ms()).await;
        let findings = held.as_slice();
        let mut shadow = 0_u64;
        let mut duplicates = 0_u64;
        // The gravest finding of an act comes first, so the others join its alert.
        let own = self.record_own_installation(&mut log, findings).await;
        let mut ordered: Vec<&MandatoryControlFinding> =
            findings.iter().enumerate().filter(|(at, _)| !own.contains(at)).map(|(_, f)| f).collect();
        ordered.sort_by_key(|f| joined_alerts::rank(f));
        for f in ordered {
            if f.status != MandatoryEvaluationStatus::Violated
                || (f.control_id == "fdai.mon.ex-05" && f.actor == "fdai-alert-router")
            {
                continue;
            }
            if !log.enqueue(f) {
                duplicates = duplicates.saturating_add(1);
                continue;
            }
            if Self::dispatch_severity_and_title(&self.config.policy, f).2 {
                shadow = shadow.saturating_add(1);
            }
        }
        // A finding that joined another alert is no alert of its own.
        let emitted = log.pending.len().saturating_sub(waiting) as u64;
        let saved = self.save_dispatch_log(&mut log).await;
        drop(log);
        if emitted > 0 || duplicates > 0 {
            let mut m = self.lane_metrics.write().await;
            m.operational_alerts_emitted = m.operational_alerts_emitted.saturating_add(emitted);
            m.shadow_findings_recorded = m.shadow_findings_recorded.saturating_add(shadow);
            m.duplicate_dispatch_suppressed =
                m.duplicate_dispatch_suppressed.saturating_add(duplicates);
        }
        saved
    }

    async fn save_dispatch_log(&self, log: &mut dispatch_log::DispatchLog) -> bool {
        if !log.unsaved || !self.persistence.is_pg_configured() {
            return true;
        }
        let now_ms = current_unix_ms();
        log.prune(now_ms);
        let Ok(blob) = fdai_http_runtime::serde_json::to_value(&*log) else {
            return false;
        };
        let saved = self.save_blob(persistence::DISPATCH_LOG_BLOB_KEY, &blob, now_ms).await;
        log.unsaved = !saved;
        saved
    }

    /// Saves one state blob; a failure is shown in the status and reported to the caller.
    pub(crate) async fn save_blob(&self, key: &str, blob: &Value, now_ms: i64) -> bool {
        match self.persistence.persist_state_blob(key, blob, now_ms, None).await {
            Ok(_) => true,
            Err(err) => {
                *self.last_persistence_error.write().await = Some(err);
                false
            }
        }
    }

    /// `true` when every alert that is still due survives a restart.
    async fn alerts_are_safe(&self) -> bool {
        let mut log = self.dispatch_log.lock().await;
        self.save_dispatch_log(&mut log).await
    }

    /// Sends what is queued. An alert the Console could not store stays queued for the next cycle.
    async fn flush_pending_alerts(&self) {
        let mut log = self.dispatch_log.lock().await;
        let lasting: Vec<String> =
            std::mem::take(&mut log.lasting).iter().map(|f| alert_id(&self.alert_event_of(f), &f.actor)).collect();
        if !lasting.is_empty() {
            if let Some(client) = self.persistence.checkout_client().await.as_mut() {
                note_lasting(client, &lasting).await;
            }
        }
        if log.pending.is_empty() && log.completed.is_empty() && log.continued.is_empty() && log.again.is_empty() {
            return;
        }
        let mut pg_client = self.persistence.checkout_client().await;
        // The message goes out at once even then; the Console record follows when the database is back.
        let no_database = pg_client.is_none() && self.persistence.is_pg_configured();
        let mut waiting = Vec::new();
        let ids = self.account_ids.read().await;
        let roles = match pg_client.as_mut() {
            Some(client) => actor_roles::load(client, &log.pending, &ids).await,
            None => BTreeMap::new(),
        };
        for f in std::mem::take(&mut log.pending) {
            let event = self.alert_event_of(&actor_roles::explain(&f, &roles, &ids));
            // The same person did it again on the same resource after someone checked the alert.
            if let Some(client) = pg_client.as_mut().filter(|_| !dispatch_log::is_lasting(&f)) {
                if reopen_security_alert(client, &event, &f.actor).await.is_err() {
                    waiting.push(f);
                    continue;
                }
            }
            if dispatch_security_alert(pg_client.as_mut(), event, &f.actor).await.is_err() || no_database {
                waiting.push(f);
            }
        }
        log.pending = waiting;
        // Without a database there is no record to complete. A failed write is tried in the next cycle.
        let completed = std::mem::take(&mut log.completed);
        let continued = std::mem::take(&mut log.continued);
        let again = std::mem::take(&mut log.again);
        if let Some(client) = pg_client.as_mut() {
            for (first, whole) in completed {
                if amend_security_alert(client, &self.alert_event_of(&first), &first.actor, &self.alert_event_of(&whole)).await.is_err() {
                    log.completed.push((first, whole));
                }
            }
            let news = continued.into_iter().map(|alert| (alert, false));
            for ((first, whole), is_worse) in news.chain(again.into_iter().map(|alert| (alert, true))) {
                let (raised, now) = (self.alert_event_of(&first), self.alert_event_of(&whole));
                let is_stored = match amend_security_alert(client, &raised, &first.actor, &now).await {
                    Ok(()) => match reopen_security_alert(client, &raised, &first.actor).await {
                        // It is still open, but what was said about it is no longer enough.
                        Ok(false) if is_worse => forget_told_alert(client, &raised, &first.actor).await.map(|()| true),
                        other => other,
                    },
                    Err(code) => Err(code),
                };
                match is_stored {
                    Ok(true) => {
                        // The record is open again, so a failed write here loses nothing.
                        let _ = dispatch_security_alert(Some(client), now, &first.actor).await;
                    }
                    Ok(false) => {}
                    Err(_) if is_worse => log.again.push((first, whole)),
                    Err(_) => log.continued.push((first, whole)),
                }
            }
        } else if no_database {
            log.completed = completed;
            log.continued = continued;
            log.again = again;
        }
        log.unsaved = true;
        self.save_dispatch_log(&mut log).await;
    }

    fn alert_event_of(&self, f: &MandatoryControlFinding) -> OperationalAlertEvent {
        let (severity, title, _) = Self::dispatch_severity_and_title(&self.config.policy, f);
        let mut evidence = f.evidence.join("; ");
        if !f.actor.trim().is_empty() {
            evidence = format!("actor={}; {evidence}", f.actor.trim());
        }
        OperationalAlertEvent {
            source: String::from("mandatory_monitoring_observer"),
            alert_kind: attack_chain::alert_kind_of(f),
            severity,
            subscription_id: f.subscription_id.clone(),
            resource_id: attack_chain::alert_resource_of(f),
            title,
            summary: format!("{} [{evidence}]", f.title_ko),
            recommended_guard: f.governance_proposal_hint.clone(),
            evidence_digest: format!("sha256:{}", finding_dispatch_digest(f)),
            observed_at: format_utc_rfc3339_now(),
        }
    }

    /// Notes events that must not be judged (again) when a later read returns them.
    pub(crate) async fn remember_as_judged(&self, events: &[MandatoryArmEvent]) {
        let mut seen = self.seen_events.write().await;
        for ev in events {
            seen.entry(arm_event_hash(ev)).or_insert((ev.timestamp_ms, true));
        }
    }

    /// Remembers judged events for later correlation. Saved only when `save` is set, which means
    /// that the alerts about them can no longer be lost.
    async fn push_rolling_arm_events(&self, events: &[MandatoryArmEvent], now_ms: i64, save: bool) {
        if !events.is_empty() {
            let mut seen = self.seen_events.write().await;
            for ev in events {
                seen.insert(arm_event_hash(ev), (ev.timestamp_ms, activity_log_lane::has_request_details(ev)));
            }
            drop(seen);
            self.merge_ring(events.to_vec(), now_ms).await;
        }
        if !save || !self.persistence.is_pg_configured() {
            return;
        }
        self.save_ring(now_ms).await;
        self.forget_old_seen_events(now_ms).await;
        let seen = self.seen_events.read().await.clone();
        if let Ok(blob) = fdai_http_runtime::serde_json::to_value(&seen) {
            self.save_blob(persistence::SEEN_EVENTS_BLOB_KEY, &blob, now_ms).await;
        }
        let known = self.known_settings.read().await.clone();
        if let Ok(blob) = fdai_http_runtime::serde_json::to_value(&known) {
            self.save_blob(persistence::KNOWN_SETTINGS_BLOB_KEY, &blob, now_ms).await;
        }
    }

    /// Drops events that no read can return any more.
    async fn forget_old_seen_events(&self, now_ms: i64) {
        const MARGIN_MS: i64 = 3 * 60 * 60 * 1_000;
        let oldest_read = self
            .source_positions
            .read()
            .await
            .oldest(&ACTIVITY_SOURCES)
            .unwrap_or(now_ms)
            .min(now_ms);
        let cutoff = oldest_read
            .max(now_ms.saturating_sub(source_windows::MAX_CATCH_UP_MS))
            .saturating_sub(MARGIN_MS);
        let mut seen = self.seen_events.write().await;
        seen.retain(|_, (at, _)| *at >= cutoff);
        if seen.len() > MAX_SEEN_EVENTS {
            let mut times: Vec<i64> = seen.values().map(|(at, _)| *at).collect();
            times.sort_unstable();
            let keep_from = times[times.len() - MAX_SEEN_EVENTS];
            seen.retain(|_, (at, _)| *at >= keep_from);
        }
    }

    /// Evaluates submitted telemetry + optional ARG generation diff against every mandatory control,
    /// enriches `al-05` Stopped-app state from cached ARG snapshots, merges non-expired rolling
    /// ARM history for cross-cycle correlation (`al-03`/`al-04`/`al-19`/`ex-03`) without
    /// re-emitting historical findings, falls back to cached `azure_log_observer` table health
    /// when omitted, persists durable snapshots when configured, and forwards violations to
    /// `operational_alert_dispatcher` (P5-05).
    pub async fn evaluate_cycle(
        &self,
        mut req: MandatoryEvaluationRequest,
    ) -> MandatoryMonitoringReport {
        let now_ms = req.now_ms.unwrap_or_else(current_unix_ms);
        let coverage = match req.activity_log_coverage.take() {
            Some(c) => Some(c),
            None => self.coverage.read().await.report.clone(),
        };
        let coverage = self.effective_coverage(coverage, now_ms).await;
        let activity_log_direct_read =
            self.current_direct_read().await.is_some_and(|r| r.status.any_ok());
        let lane_abstentions = std::mem::take(&mut req.lane_abstentions);
        let mut infra_deltas = req.infra_drift_deltas;
        let mut current_arm_events = req.arm_events;
        let mut incoming_snapshots: Vec<ArgSecuritySnapshot> = Vec::new();
        incoming_snapshots.extend(req.arg_snapshot);
        incoming_snapshots.extend(req.arg_snapshots);

        let mut replaced_events: Vec<MandatoryArmEvent> = Vec::new();
        // Idempotency: overlapping Activity Log pulls (10m window every 5m) must not re-inject
        // events already in the rolling ring.
        if !current_arm_events.is_empty() {
            let ring = self.rolling_arm_events.read().await;
            let seen = self.seen_events.read().await;
            if !ring.is_empty() || !seen.is_empty() {
                // An event first seen without its request details was not judged yet, so the copy
                // that brings them is evaluated and replaces the empty one.
                let mut known: BTreeMap<(i64, String, String, String), bool> =
                    ring.iter().map(|ev| (arm_event_key(ev), activity_log_lane::has_request_details(ev))).collect();
                for ev in &current_arm_events {
                    if let Some((_, detailed)) = seen.get(&arm_event_hash(ev)) {
                        known.entry(arm_event_key(ev)).or_insert(*detailed);
                    }
                }
                drop(ring);
                drop(seen);
                let before = current_arm_events.len();
                current_arm_events.retain(|ev| match known.get(&arm_event_key(ev)) {
                    None => true,
                    Some(detailed) => !detailed && activity_log_lane::has_request_details(ev),
                });
                let dropped = (before - current_arm_events.len()) as u64;
                let replaced: BTreeSet<_> =
                    current_arm_events.iter().map(arm_event_key).filter(|k| known.contains_key(k)).collect();
                if !replaced.is_empty() {
                    let mut ring = self.rolling_arm_events.write().await;
                    replaced_events.extend(ring.iter().filter(|ev| replaced.contains(&arm_event_key(ev))).cloned());
                    // Older than the ring, but judged: the first copy had no details.
                    let in_ring: BTreeSet<_> = replaced_events.iter().map(arm_event_key).collect();
                    replaced_events.extend(
                        current_arm_events
                            .iter()
                            .filter(|ev| replaced.contains(&arm_event_key(ev)) && !in_ring.contains(&arm_event_key(ev)))
                            .map(breach_investigation::without_details),
                    );
                    ring.retain(|ev| !replaced.contains(&arm_event_key(ev)));
                }
                if dropped > 0 {
                    let mut m = self.lane_metrics.write().await;
                    m.duplicate_arm_events_dropped =
                        m.duplicate_arm_events_dropped.saturating_add(dropped);
                }
            }
        }

        // Enrich `site_state_before = "Stopped"` for `al-05` BEFORE overwriting `previous_arg_by_sub`
        // with a newer post-start snapshot, falling back to the incoming `req.arg_snapshot` if no
        // prior snapshot exists yet (P5-05).
        if !current_arm_events.is_empty() {
            let arg_guard = self.previous_arg_by_sub.read().await;
            for ev in &mut current_arm_events {
                if !ev.site_state_before.trim().is_empty() {
                    continue;
                }
                let sub_key = ev.subscription_id.trim().to_ascii_lowercase();
                let res_lc = ev
                    .resource_id
                    .trim()
                    .trim_end_matches('/')
                    .to_ascii_lowercase();
                if res_lc.is_empty() {
                    continue;
                }
                let is_stopped_prior = arg_guard.get(&sub_key).is_some_and(|snap| {
                    snap.stopped_app_ids
                        .iter()
                        .any(|s| s.trim().trim_end_matches('/').eq_ignore_ascii_case(&res_lc))
                });
                let is_stopped_incoming = incoming_snapshots
                    .iter()
                    .filter(|s| s.subscription_id.trim().eq_ignore_ascii_case(&sub_key))
                    .any(|snap| {
                        snap.stopped_app_ids
                            .iter()
                            .any(|s| s.trim().trim_end_matches('/').eq_ignore_ascii_case(&res_lc))
                    });
                if is_stopped_prior || is_stopped_incoming {
                    ev.site_state_before = String::from("Stopped");
                }
            }
        }

        if !current_arm_events.is_empty() {
            let snapshots = self.previous_arg_by_sub.read().await;
            // While a part of the past is missing, writes from there have to find what was set before them.
            // The read that brings the last of it has nothing missing after it, only before.
            let was_missing = self.is_present_unfinished.read().await.0 || !self.source_positions.read().await.borders(&ACTIVITY_SOURCES).is_empty();
            let is_past_missing = was_missing || !self.activity_borders.read().await.is_empty();
            let again = self.known_settings.write().await.mark_repeats(&mut current_arm_events, &snapshots, is_past_missing);
            if !again.is_empty() {
                let keys: BTreeSet<_> = again.iter().map(arm_event_key).collect();
                let mut ring = self.rolling_arm_events.write().await;
                replaced_events.extend(ring.iter().filter(|ev| keys.contains(&arm_event_key(ev))).cloned());
                ring.retain(|ev| !keys.contains(&arm_event_key(ev)));
                drop(ring);
                current_arm_events.extend(again);
            }
        }

        let mut snapshots_to_save = Vec::with_capacity(incoming_snapshots.len());
        let mut infra_drift_observed = !incoming_snapshots.is_empty();
        for mut curr_snap in incoming_snapshots {
            let sub_key = curr_snap.subscription_id.trim().to_ascii_lowercase();
            let mut guard = self.previous_arg_by_sub.write().await;
            if let Some(before) = guard.get(&sub_key) {
                database_firewalls::keep_known(before, &mut curr_snap);
            }
            infra_deltas.append(&mut database_firewalls::already_open(guard.get(&sub_key), &curr_snap, now_ms));
            if let Some(prev_snap) = guard.get(&sub_key) {
                let mut diffed = diff_arg_snapshots_to_infra_deltas(
                    prev_snap,
                    &curr_snap,
                    &req.caller_attributions,
                    now_ms,
                );
                infra_deltas.append(&mut diffed);
            } else {
                infra_drift_observed = false;
            }
            guard.insert(sub_key, curr_snap.clone());
            drop(guard);
            snapshots_to_save.push(curr_snap);
        }

        let effective_table_health = if !req.telemetry_table_health.is_empty() {
            *self.last_table_health.write().await = req.telemetry_table_health.clone();
            req.telemetry_table_health
        } else {
            self.last_table_health.read().await.clone()
        };

        // Snapshot non-expired rolling ARM history before pushing current batch so cross-cycle
        // 10m repetition and 60m RBAC->listKeys (`ex-03`) correlation work across `/evaluate` calls.
        let prior_arm_events: Vec<MandatoryArmEvent> = if current_arm_events.is_empty() {
            Vec::new()
        } else {
            self.rolling_arm_events_snapshot().await
        };

        let current_arm_keys: std::collections::BTreeSet<(i64, String, String)> = current_arm_events
            .iter()
            .map(|ev| {
                (
                    ev.timestamp_ms,
                    ev.caller.trim().to_ascii_lowercase(),
                    ev.resource_id
                        .trim()
                        .trim_end_matches('/')
                        .to_ascii_lowercase(),
                )
            })
            .collect();

        let has_prior_arm = !prior_arm_events.is_empty() && !current_arm_events.is_empty();
        let eval_arm_events = if has_prior_arm {
            let mut combined = Vec::with_capacity(prior_arm_events.len() + current_arm_events.len());
            combined.extend(prior_arm_events);
            combined.extend(current_arm_events.iter().cloned());
            combined
        } else {
            current_arm_events.clone()
        };

        let input = MandatoryMonitoringInput {
            now_ms,
            arm_events: eval_arm_events,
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
            egress_evidence: EgressEvidence {
                appliances: self.egress_state.read().await.appliance_ids(),
                ..req.egress_evidence
            },
            cost_usage_spikes: req.cost_usage_spikes,
            defender_postures: req.defender_postures,
            telemetry_table_health: effective_table_health,
            entra_directory_events: req.entra_directory_events,
            activity_log_direct_read,
            identity_sources: req.identity_sources,
            activity_log_observed: req.activity_log_observed,
            infra_drift_observed,
            observed_controls: req.observed_controls,
            current_arm_event_keys: has_prior_arm.then_some(current_arm_keys),
        };

        // G5: operator seeds UNION learned rolling-14-day identity baselines.
        let effective_policy = self
            .learned
            .read()
            .await
            .merge_into_policy(&self.policy(), now_ms);
        let mut report = evaluate_mandatory_monitoring(&input, &effective_policy);
        // Multi-workspace read-in-place: non-covered subscriptions and truncated LA results are
        // abstentions, never `Compliant` (abstained findings are not dispatched).
        if let Some(cov) = coverage.as_ref() {
            apply_activity_log_coverage(&mut report, cov);
        }
        for a in &lane_abstentions {
            lanes::abstain_controls(&mut report, a, now_ms);
        }
        // The alerts are saved first. Only then may the evidence count as judged, so a stop at any
        // point in between leads to a second look and never to a missed alert.
        let safe = self.enqueue_findings(&report.findings).await;
        let noted = self.investigate_events(&current_arm_events, &replaced_events, &report.findings, now_ms).await;
        let safe = safe && noted;
        if !current_arm_events.is_empty() {
            self.push_rolling_arm_events(&current_arm_events, now_ms, safe).await;
            self.emit_attack_chains().await;
        }
        if safe {
            for snapshot in &snapshots_to_save {
                match self.persistence.persist_arg_snapshot(snapshot, now_ms).await {
                    Ok(true) => *self.last_persistence_error.write().await = None,
                    Ok(false) => {}
                    Err(err) => *self.last_persistence_error.write().await = Some(err),
                }
            }
        }
        self.flush_pending_alerts().await;
        self.remember_control_results(&report).await;
        *self.last_report.write().await = Some(report.clone());
        report
    }

    /// Processes an incoming Azure Monitor Common Alert Schema webhook payload with rolling 65m
    /// ARM history (BUG-02) and forwards verified violations to `operational_alert_dispatcher` (BUG-01).
    pub async fn ingest_azure_alert_webhook(&self, payload: &Value) -> WebhookAlertDispatchResult {
        self.ingest_azure_alert_webhook_at(payload, current_unix_ms())
            .await
    }

    /// Deterministic clock-injectable variant of `ingest_azure_alert_webhook` (used by tests & replay).
    pub async fn ingest_azure_alert_webhook_at(
        &self,
        payload: &Value,
        now_ms: i64,
    ) -> WebhookAlertDispatchResult {
        // G11: non-Common-Alert-Schema payloads are recorded but never evaluated or dispatched.
        let schema_id = payload
            .get("schemaId")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if !schema_id.eq_ignore_ascii_case("azureMonitorCommonAlertSchema") {
            let mut m = self.lane_metrics.write().await;
            m.webhook_alerts_received = m.webhook_alerts_received.saturating_add(1);
            m.webhook_alerts_suppressed = m.webhook_alerts_suppressed.saturating_add(1);
            drop(m);
            let mut intake = self.alert_intake.write().await;
            intake.records_rejected = intake.records_rejected.saturating_add(1);
            intake.last_error = Some(String::from("alert_is_not_in_the_common_alert_schema"));
            drop(intake);
            return WebhookAlertDispatchResult {
                schema_valid: false,
                alert_rule: payload
                    .pointer("/data/essentials/alertRule")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .chars()
                    .take(256)
                    .collect(),
                dispatch_action: String::from("suppressed_schema_invalid"),
                enriched_stopped_state: false,
                violated_control_ids: Vec::new(),
                findings: Vec::new(),
                reason: String::from("non_common_alert_schema_payload"),
            };
        }
        if let Some(ev) = self.managed_install_in(payload, now_ms).await {
            let alert_rule = payload.pointer("/data/essentials/alertRule").and_then(Value::as_str).unwrap_or("").to_string();
            self.push_rolling_arm_events(&[ev], now_ms, true).await;
            self.alert_intake.write().await.record_alert(now_ms, &alert_rule, false);
            let mut m = self.lane_metrics.write().await;
            m.webhook_alerts_received = m.webhook_alerts_received.saturating_add(1);
            m.webhook_alerts_suppressed = m.webhook_alerts_suppressed.saturating_add(1);
            return WebhookAlertDispatchResult {
                schema_valid: true,
                alert_rule,
                dispatch_action: String::from("suppressed"),
                enriched_stopped_state: false,
                violated_control_ids: Vec::new(),
                findings: Vec::new(),
                reason: String::from("extension_installed_by_azure_itself"),
            };
        }
        let prior_events = self.rolling_arm_events_snapshot().await;

        // Same policy as the polling lanes, so an address the baseline already knows is not "new" here.
        let policy = self.learned.read().await.merge_into_policy(&self.policy(), now_ms);
        let arg_cache = self.previous_arg_by_sub.read().await;
        let (result, parsed_ev) = evaluate_azure_alert_webhook_with_history(
            payload,
            &policy,
            &arg_cache,
            &prior_events,
            now_ms,
        );
        drop(arg_cache);

        let safe = if result.dispatch_action == "suppressed" {
            true
        } else {
            self.enqueue_findings(&result.findings).await
        };
        if let Some(ev) = parsed_ev {
            // The lane may have read the same act before its alert arrived.
            let is_known = self.seen_events.read().await.contains_key(&arm_event_hash(&ev));
            let noted = is_known || self.investigate_events(std::slice::from_ref(&ev), &[], &[], now_ms).await;
            let safe = safe && noted;
            self.push_rolling_arm_events(&[ev], now_ms, safe).await;
            self.emit_attack_chains().await;
        }

        if let Some(ended) = webhook_and_enricher::finding_ended_by(payload, now_ms) {
            if let Some(client) = self.persistence.checkout_client().await.as_mut() {
                resolve_conditional_alert(
                    client,
                    "mandatory_monitoring_observer",
                    &attack_chain::alert_kind_of(&ended),
                    &attack_chain::alert_resource_of(&ended),
                    &ended.actor,
                )
                .await;
            }
        }
        self.flush_pending_alerts().await;

        self.alert_intake.write().await.record_alert(
            now_ms,
            &result.alert_rule,
            result.dispatch_action != "suppressed",
        );
        let mut m = self.lane_metrics.write().await;
        m.webhook_alerts_received = m.webhook_alerts_received.saturating_add(1);
        if result.dispatch_action == "suppressed" {
            m.webhook_alerts_suppressed = m.webhook_alerts_suppressed.saturating_add(1);
        } else {
            m.webhook_alerts_dispatched = m.webhook_alerts_dispatched.saturating_add(1);
        }
        result
    }

    /// The policy in use: the deployment with what people saved in the Console.
    pub(crate) fn policy(&self) -> MandatoryMonitoringPolicy {
        crate::monitoring_settings::in_use(&self.config.policy)
    }

    /// Computes the deterministic Policy-Dependent Readiness Report (`false_healthy_blocked = true`).
    pub async fn build_readiness_report(&self) -> MandatoryMonitoringReadinessReport {
        let (live_observer_connected, _) = self.live_collection_state().await;
        let stored_coverage = self.coverage.read().await.report.clone();
        let ctx = MandatoryMonitoringRuntimeContext {
            observer_enabled: self.config.enabled,
            scheduler_enabled: self.config.scheduler_enabled,
            pg_persistence_configured: self.persistence.is_pg_configured(),
            pg_persistence_error: self.last_persistence_error.read().await.clone(),
            policy_source: self.config.policy_source.clone(),
            policy_load_error: self.config.policy_load_error.clone(),
            webhook_auth_configured: self.config.webhook_auth_configured(),
            webhook_entra_auth_available: webhook_entra_auth_available(),
            live_observer_connected,
            first_check_running: self.first_check_running(current_unix_ms()).await,
            log_observer_error: self.last_log_observer_error.read().await.clone(),
            observed_tables: self.last_table_health.read().await.clone(),
            last_report: self.current_report().await,
            activity_log_coverage: self.effective_coverage(stored_coverage, current_unix_ms()).await,
            activity_log_direct: self.current_direct_read().await.map(|r| r.status),
            identity_sources: self.identity_sources.read().await.clone(),
            egress_paths: self.egress_state.read().await.paths.clone(),
            egress_unread_logs: self.egress_state.read().await.unread.clone(),
            alert_intake: self.alert_intake_status().await,
        };
        // What FDAI learned counts too, or the report asks for a list that nobody has to write.
        let policy = self.learned.read().await.merge_into_policy(&self.policy(), current_unix_ms());
        evaluate_mandatory_monitoring_readiness(&policy, &ctx)
    }
}

/// `true` only when webhook callers can actually present an Entra JWT. `from_env()` also succeeds
/// for the fail-closed and local developer modes, which reject every Azure Monitor token.
/// Cached: the process environment is fixed and `local-azure-cli` mode shells out to `az`.
fn webhook_entra_auth_available() -> bool {
    static AVAILABLE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *AVAILABLE.get_or_init(|| {
        OperatorAuthenticator::from_env().is_ok_and(|a| a.mode_label() == "entra-jwt-rs256")
    })
}

pub fn build_mandatory_monitoring_routes(state: MandatoryMonitoringObserverState) -> Router {
    Router::new()
        .route("/api/v1/mandatory-monitoring/status", get(handle_status))
        .route("/api/v1/mandatory-monitoring/health", get(handle_health))
        .route(
            "/api/v1/mandatory-monitoring/readiness",
            get(handle_readiness),
        )
        .merge(breach_investigation::report::routes())
        .route(
            "/api/v1/mandatory-monitoring/alert-intake",
            get(alert_intake::handle_alert_intake),
        )
        .route(
            "/api/v1/mandatory-monitoring/evaluate",
            post(handle_evaluate).layer(DefaultBodyLimit::max(MAX_REQUEST_BODY_BYTES)),
        )
        .route(
            "/api/v1/mandatory-monitoring/webhook/azure-alert",
            post(handle_azure_alert_webhook).layer(DefaultBodyLimit::max(MAX_REQUEST_BODY_BYTES)),
        )
        .with_state(state)
}

fn constant_time_eq(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() {
        return false;
    }
    let mut diff = 0_u8;
    for (x, y) in ab.iter().zip(bb.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

async fn require_operator_write_auth(
    headers: &HeaderMap,
) -> Result<(), (StatusCode, Json<Value>)> {
    let auth = OperatorAuthenticator::from_env_for_request().await.map_err(|err| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"status": "auth_unavailable", "execution_authority": false, "error": err})),
        )
    })?;
    let hdr = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());
    auth.require_any(
        hdr,
        &[
            OperatorRole::Contributor,
            OperatorRole::Approver,
            OperatorRole::Owner,
        ],
    )
    .await
    .map(|_| ())
    .map_err(|err| {
        let code = match err {
            AuthError::Unauthenticated(_) => StatusCode::UNAUTHORIZED,
            AuthError::Forbidden(_) => StatusCode::FORBIDDEN,
        };
        (
            code,
            Json(json!({"status": "denied", "execution_authority": false, "error": err.message()})),
        )
    })
}

/// Extracts a shared webhook secret from URL query string (`?code=...` or `?token=...`) without
/// ever logging or echoing the query string (supports Azure Monitor Action Group `webhook_receiver`,
/// which does not allow custom HTTP headers, P3-04).
fn extract_query_webhook_token(raw_query: Option<&str>) -> Option<String> {
    let q = raw_query?;
    for pair in q.split('&') {
        let Some((k, v)) = pair.split_once('=') else {
            continue;
        };
        if k.eq_ignore_ascii_case("code") || k.eq_ignore_ascii_case("token") {
            let trimmed = v.trim();
            if !trimmed.is_empty() {
                return Some(percent_decode_query_value(trimmed));
            }
        }
    }
    None
}

fn percent_decode_query_value(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex_str, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn looks_like_jwt_bearer(headers: &HeaderMap) -> bool {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer ").or_else(|| v.strip_prefix("bearer ")))
        .map(str::trim)
        .is_some_and(|tok| tok.bytes().filter(|&b| b == b'.').count() == 2)
}

async fn require_webhook_auth(
    headers: &HeaderMap,
    raw_query: Option<&str>,
    configured_secret: Option<&str>,
) -> Result<(), (StatusCode, Json<Value>)> {
    if let Some(expected) = configured_secret.map(str::trim).filter(|s| !s.is_empty()) {
        let header_tok = headers
            .get("x-fdai-webhook-token")
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .or_else(|| {
                headers
                    .get(header::AUTHORIZATION)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.strip_prefix("Bearer ").or_else(|| v.strip_prefix("bearer ")))
                    .map(str::trim)
            });
        if header_tok.is_some_and(|provided| constant_time_eq(provided, expected)) {
            return Ok(());
        }
        if let Some(query_tok) = extract_query_webhook_token(raw_query) {
            if constant_time_eq(&query_tok, expected) {
                return Ok(());
            }
        }
        // Allow Azure Monitor Action Group `aad_auth` Bearer JWTs to verify via OperatorAuthenticator
        // even when a shared secret token is also configured (P3-04).
        if looks_like_jwt_bearer(headers) && require_operator_write_auth(headers).await.is_ok() {
            return Ok(());
        }
        return Err((
            StatusCode::UNAUTHORIZED,
            Json(json!({
                "status": "unauthorized",
                "execution_authority": false,
                "error": "invalid_or_missing_mandatory_webhook_token"
            })),
        ));
    }
    require_operator_write_auth(headers).await
}

async fn handle_status(State(state): State<MandatoryMonitoringObserverState>) -> impl IntoResponse {
    let last_report = state.last_report.read().await.clone();
    let lane_metrics = state.lane_metrics.read().await.clone();
    let last_pg_err = state.last_persistence_error.read().await.clone();
    let readiness = state.build_readiness_report().await;
    let (live_connected, last_collect_error) = state.live_collection_state().await;
    let lane_status = state.lane_status.read().await.clone();
    let workspaces = state.effective_workspace_ids().await;
    let workspace_query_failures = state.workspace_query_failures().await;
    let stored_coverage = state.coverage.read().await.report.clone();
    let coverage = state.effective_coverage(stored_coverage, current_unix_ms()).await;
    let activity_log_direct = state.current_direct_read().await.map(|r| r.status);
    let coverage_count = |st: ActivityLogCoverageState| coverage.as_ref().map(|c| c.count(st));
    let la_result_truncated = lane_metrics.la_result_truncated;
    (
        StatusCode::OK,
        Json(json!({
            "live_observer_connected": live_connected,
            "last_collect_error": last_collect_error,
            "lane_status": lane_status,
            "collection": {
                "telemetry_source_configured": state.telemetry_source.is_some(),
                "subscriptions_configured": state.collection.subscriptions.len(),
                "workspace_configured": !workspaces.is_empty(),
                "workspaces_configured": workspaces.len(),
                "workspace_query_failures": workspace_query_failures,
                "la_group_size": state.collection.la_group_size,
                "la_result_truncated": la_result_truncated,
                "subscriptions_covered": coverage.as_ref().map(|c| {
                    c.count(ActivityLogCoverageState::Covered)
                        + c.count(ActivityLogCoverageState::CoveredDirect)
                }),
                "subscriptions_unreadable": coverage_count(ActivityLogCoverageState::Unreadable),
                "subscriptions_unrouted": coverage_count(ActivityLogCoverageState::Unrouted),
                "activity_log_coverage_evaluated_at_ms": coverage.as_ref().map(|c| c.evaluated_at_ms),
                "kudu_interval_secs": state.collection.kudu_interval_secs,
                "max_metric_apps": state.collection.max_metric_apps,
                "max_weekly_apps": state.collection.max_weekly_apps,
                "max_kudu_apps": state.collection.max_kudu_apps,
            },
            "enabled": state.config.enabled,
            "scheduler_enabled": state.config.scheduler_enabled,
            "pg_persistence_configured": state.persistence.is_pg_configured(),
            "last_persistence_error": last_pg_err,
            "policy_source": state.config.policy_source,
            "policy_load_error": state.config.policy_load_error,
            "webhook_auth_configured": state.config.webhook_auth_configured(),
            "false_healthy_blocked": true,
            "overall_readiness_status": readiness.overall_status,
            "readiness_summary": {
                "active": readiness.active_count,
                "active_with_caveats": readiness.active_with_caveats_count,
                "warming_up": readiness.warming_up_count,
                "needs_configuration": readiness.needs_configuration_count,
                "degraded_silence": readiness.degraded_silence_count,
                "disabled_by_policy": readiness.disabled_by_policy_count,
                "unobserved": readiness.unobserved_count,
                "blockers": readiness.blocker_count,
                "warnings": readiness.warning_count,
            },
            "execution_authority": false,
            "total_controls_registered": MANDATORY_CONTROL_COUNT,
            "control_ids": mandatory_control_ids(),
            "kudu_artifact_probe_opt_in": state.config.policy.enable_kudu_artifact_probe,
            "lanes": {
                "fast_security_secs": state.config.fast_lane_interval_secs,
                "baseline_anomaly_secs": state.config.baseline_lane_interval_secs,
                "weekly_drift_secs": state.config.weekly_drift_interval_secs,
            },
            "lane_metrics": lane_metrics,
            "activity_log_coverage": coverage,
            "activity_log_direct": activity_log_direct,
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
    let last_pg_err = state.last_persistence_error.read().await.clone();
    let readiness = state.build_readiness_report().await;
    (
        StatusCode::OK,
        Json(json!({
            "status": readiness.overall_status,
            "false_healthy_blocked": true,
            "silent_tables_24h": silent_tables,
            "observed_tables": table_health,
            "pg_persistence_configured": state.persistence.is_pg_configured(),
            "last_persistence_error": last_pg_err,
            "policy_load_error": state.config.policy_load_error,
            "webhook_auth_configured": state.config.webhook_auth_configured(),
            "blocker_count": readiness.blocker_count,
            "warning_count": readiness.warning_count,
            "advisory_count": readiness.advisories.len(),
            "lane_metrics": lane_metrics,
        })),
    )
}

async fn handle_readiness(
    State(state): State<MandatoryMonitoringObserverState>,
) -> impl IntoResponse {
    let mut body = json!(state.build_readiness_report().await);
    body["deployment_policy"] = crate::monitoring_settings::of_deployment(&state.config.policy, &state.config.policy_source);
    (StatusCode::OK, Json(body))
}

async fn handle_evaluate(
    State(state): State<MandatoryMonitoringObserverState>,
    headers: HeaderMap,
    Json(req): Json<MandatoryEvaluationRequest>,
) -> impl IntoResponse {
    if let Err(err_resp) = require_operator_write_auth(&headers).await {
        return err_resp.into_response();
    }
    let report = state.evaluate_cycle(req).await;
    // An authenticated external collector push counts as a live feed for readiness (G9).
    let mut run = lanes::LaneRun::new_for_api();
    run.ok.insert(String::from("evaluate_api_push"));
    state
        .record_lane_status(lanes::LANE_EVALUATE_API, &run, Some(&report), None)
        .await;
    (StatusCode::OK, Json(report)).into_response()
}

async fn handle_azure_alert_webhook(
    State(state): State<MandatoryMonitoringObserverState>,
    headers: HeaderMap,
    RawQuery(raw_query): RawQuery,
    Json(payload): Json<Value>,
) -> impl IntoResponse {
    if let Err(err_resp) = require_webhook_auth(
        &headers,
        raw_query.as_deref(),
        state.config.webhook_secret_token.as_deref(),
    )
    .await
    {
        return err_resp.into_response();
    }
    let result = state.ingest_azure_alert_webhook(&payload).await;
    (StatusCode::OK, Json(result)).into_response()
}

/// Identity of an Activity Log event for ring deduplication.
fn arm_event_key(ev: &MandatoryArmEvent) -> (i64, String, String, String) {
    (
        ev.timestamp_ms,
        ev.caller.trim().to_ascii_lowercase(),
        ev.resource_id
            .trim()
            .trim_end_matches('/')
            .to_ascii_lowercase(),
        // A refused attempt and the success after it can carry the same time. "Succeeded" and
        // "Success" are one result under the names of two sources.
        format!(
            "{}|{}",
            ev.operation.trim().to_ascii_lowercase(),
            ev.status.trim().chars().take(4).collect::<String>().to_ascii_lowercase()
        ),
    )
}

fn arm_event_hash(ev: &MandatoryArmEvent) -> String {
    let (at, caller, resource, operation) = arm_event_key(ev);
    digest(&SHA256, format!("{at}|{caller}|{resource}|{operation}").as_bytes())
        .as_ref()
        .iter()
        .take(10)
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn current_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn env_bool(key: &str, default: bool) -> bool {
    fdai_contracts::runtime_settings::var(key)
        .ok()
        .map(|v| {
            let low = v.trim().to_ascii_lowercase();
            matches!(low.as_str(), "1" | "true" | "yes" | "on" | "enabled")
        })
        .unwrap_or(default)
}

fn env_u64(key: &str, default: u64) -> u64 {
    fdai_contracts::runtime_settings::var(key)
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(default)
}
