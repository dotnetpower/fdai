//! Live read-only evaluation lanes (Fast 5m / Baseline 15m / Weekly 7d / Opt-in Kudu 1h).
//!
//! Each lane: collect bounded inputs through `MandatoryTelemetrySource` -> build a
//! `MandatoryEvaluationRequest` -> `evaluate_cycle`. A failing source never drops the others: the
//! error is recorded per source and its inputs stay empty, so the engine reports those controls as
//! `unobserved` / `abstained` — never `compliant`. Missing subscriptions / workspace => the lane
//! records `needs_configuration` and skips those sources. `execution_authority = false`.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::time::Duration;

use fdai_contracts::subscription_security::AttackPathSeverity;
use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
    AppServiceTrafficSample, KuduArtifactProbeSnapshot, MandatoryControlFinding,
    MandatoryEvaluationStatus, MandatoryMonitoringReport, MandatoryNotificationChannel,
    MandatoryPriority,
};
use fdai_http_runtime::serde::{Deserialize, Serialize};
use fdai_http_runtime::serde_json::{json, Value};
use futures_util::stream::{self, StreamExt as _};
use tokio::time::Instant;

use super::arg_and_kudu::{
    extract_basic_auth_map_from_arg_rows, extract_run_from_package_flag_from_arm_appsettings,
    merge_weekly_app_config_drift_with_basic_auth, parse_kudu_readonly_probe_metadata,
    ARG_BASIC_AUTH_POLICIES_KQL, ARG_NSG_AND_SQL_FW_KQL, ARG_PAAS_PUBLIC_ACCESS_KQL,
    ARG_PUBLIC_IPS_KQL, ARG_SUBNET_DELEGATIONS_KQL, ARG_WEB_SITES_AND_SLOTS_KQL,
};
use super::baselines::{LearnedIdentityBaselines, DAY_MS};
use super::collectors::{
    arg_missing_sql_firewall_rules, arm_firewall_rules_to_rows, build_app_inventory,
    build_arg_security_snapshots, build_metrics_path, build_table_health_24h_kql,
    derive_caller_attributions, kudu_metadata_only, last_complete_quarter_window,
    map_activity_rows_to_arm_events, map_aoai_rows, map_app_service_audit_rows, map_audit_rows,
    map_defender_rows, map_egress_rows, map_http_log_counts, map_keyvault_rows,
    map_risk_event_rows, map_signin_rows, map_sp_signin_rows, map_table_health_rows,
    parse_metrics_totals, app_metric_names, app_requests_from_metrics, AppInventoryEntry, ArgFastLaneRows, ARG_DEFENDER_PRICINGS_KQL,
    ARG_SQL_SERVERS_KQL, ARG_WEB_SITES_HOSTS_KQL, LA_AOAI_15M_KQL, LA_APPSVC_HTTP_15M_KQL,
    LA_APP_SERVICE_AUDIT_10M_KQL, LA_AUDIT_15M_KQL, LA_AZURE_ACTIVITY_10M_KQL, LA_EGRESS_15M_KQL,
    LA_KEYVAULT_15M_KQL, LA_RISK_EVENTS_15M_KQL, LA_SIGNIN_15M_KQL, LA_SP_SIGNIN_15M_KQL,
};
use super::persistence::{build_upsert_baseline_series_sql, KUDU_KNOWN_BLOB_PREFIX, LEARNED_IDENTITIES_BLOB_KEY};
use super::telemetry_source::{KuduGetRequest, MandatoryTelemetrySource};
use super::{current_unix_ms, MandatoryEvaluationRequest, MandatoryMonitoringObserverState};

pub const LANE_FAST: &str = "fast_security";
pub const LANE_BASELINE: &str = "baseline_anomaly";
pub const LANE_WEEKLY: &str = "weekly_drift";
pub const LANE_KUDU: &str = "kudu_probe";
pub const LANE_EVALUATE_API: &str = "evaluate_api";
const MAX_KNOWN_ARTIFACTS: usize = 5_000;
const METRICS_CONCURRENCY: usize = 8;
const ARM_CONCURRENCY: usize = 4;

/// Per-lane collection status surfaced on `/status` and used for `live_observer_connected`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(crate = "fdai_http_runtime::serde")]
pub struct LaneStatus {
    pub interval_secs: u64,
    pub runs: u64,
    pub last_run_ms: i64,
    pub last_success_ms: Option<i64>,
    pub last_duration_ms: u64,
    pub last_error: Option<String>,
    pub source_errors: BTreeMap<String, String>,
    pub sources_ok: Vec<String>,
    pub needs_configuration: Vec<String>,
    pub disabled_reason: Option<String>,
    pub last_violated: usize,
    pub last_abstained: usize,
    pub last_shadow_violations: usize,
}

/// Known Kudu artifact names per app (new-since-last-snapshot diffing across restarts).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(crate = "fdai_http_runtime::serde", default)]
pub struct KuduKnownArtifacts {
    pub files: BTreeSet<String>,
    pub traces: BTreeSet<String>,
    pub updated_at_ms: i64,
}

/// Bounded per-lane source call recorder.
pub(crate) struct LaneRun {
    deadline: Instant,
    per_call: Duration,
    started: Instant,
    pub(crate) errors: BTreeMap<String, String>,
    pub(crate) ok: BTreeSet<String>,
    pub(crate) needs_configuration: BTreeSet<String>,
}

impl LaneRun {
    fn new(total_budget: Duration, per_call: Duration) -> Self {
        let now = Instant::now();
        Self {
            deadline: now + total_budget,
            per_call,
            started: now,
            errors: BTreeMap::new(),
            ok: BTreeSet::new(),
            needs_configuration: BTreeSet::new(),
        }
    }

    pub(crate) fn new_for_api() -> Self {
        Self::new(Duration::from_secs(1), Duration::from_secs(1))
    }

    fn budget(&self) -> Option<Duration> {
        let now = Instant::now();
        (now < self.deadline).then(|| self.per_call.min(self.deadline - now))
    }

    async fn call<T>(&mut self, source: &str, fut: impl Future<Output = Result<T, String>>) -> Option<T> {
        let Some(budget) = self.budget() else {
            self.errors
                .insert(source.to_string(), String::from("lane_deadline_exceeded"));
            return None;
        };
        match tokio::time::timeout(budget, fut).await {
            Ok(Ok(v)) => {
                self.ok.insert(source.to_string());
                Some(v)
            }
            Ok(Err(e)) => {
                self.errors.insert(source.to_string(), sanitize_error(&e));
                None
            }
            Err(_) => {
                self.errors
                    .insert(source.to_string(), String::from("source_call_timeout"));
                None
            }
        }
    }

    fn need(&mut self, what: &str) {
        self.needs_configuration.insert(what.to_string());
    }
}

/// Bounded, single-line error text (never echoes payloads beyond 200 chars).
fn sanitize_error(e: &str) -> String {
    e.chars()
        .filter(|c| !c.is_control())
        .take(200)
        .collect()
}

async fn bounded<T>(per_call: Duration, fut: impl Future<Output = Result<T, String>>) -> Result<T, String> {
    tokio::time::timeout(per_call, fut)
        .await
        .map_err(|_| String::from("source_call_timeout"))?
}

fn kudu_abstained_finding(app: &AppInventoryEntry, now_ms: i64, reason: &str) -> MandatoryControlFinding {
    MandatoryControlFinding {
        control_id: String::from("fdai.mon.pq-03"),
        priority: MandatoryPriority::Medium,
        severity: AttackPathSeverity::High,
        channel: MandatoryNotificationChannel::TeamsOnly,
        direct_azure_alert_sms: false,
        status: MandatoryEvaluationStatus::Abstained,
        actor: String::from("kudu-readonly-probe"),
        source_ip: String::new(),
        target_resource: app.resource_id.clone(),
        subscription_id: app.subscription_id.clone(),
        event_time_ms: now_ms,
        title_en: format!("Kudu read-only artifact probe abstained ({reason})"),
        title_ko: format!("Kudu 읽기 전용 아티팩트 점검을 수행하지 못해 판단을 보류했습니다 ({reason})."),
        evidence: vec![format!("abstain_reason={reason}")],
        governance_proposal_hint: None,
    }
}

/// Appends lane-level abstained findings to a report without ever downgrading a violation.
pub(crate) fn append_abstained_findings(report: &mut MandatoryMonitoringReport, extra: Vec<MandatoryControlFinding>) {
    for f in extra {
        let entry = report
            .control_statuses
            .entry(f.control_id.clone())
            .or_insert(MandatoryEvaluationStatus::Unobserved);
        if matches!(
            *entry,
            MandatoryEvaluationStatus::Compliant | MandatoryEvaluationStatus::Unobserved
        ) {
            *entry = MandatoryEvaluationStatus::Abstained;
        }
        report.abstained_count = report.abstained_count.saturating_add(1);
        report.findings.push(f);
    }
    report.unobserved_count = report
        .control_statuses
        .values()
        .filter(|&&s| s == MandatoryEvaluationStatus::Unobserved)
        .count();
}

impl MandatoryMonitoringObserverState {
    fn lane_interval_secs(&self, lane: &str) -> u64 {
        match lane {
            LANE_FAST | LANE_EVALUATE_API => self.config.fast_lane_interval_secs,
            LANE_BASELINE => self.config.baseline_lane_interval_secs,
            LANE_WEEKLY => self.config.weekly_drift_interval_secs,
            LANE_KUDU => self.collection.kudu_interval_secs,
            _ => self.config.fast_lane_interval_secs,
        }
    }

    fn lane_budget(&self, lane: &str) -> Duration {
        let interval = self.lane_interval_secs(lane);
        let cap = match lane {
            LANE_FAST => 240,
            LANE_BASELINE => 600,
            LANE_KUDU => 900,
            _ => 1_800,
        };
        Duration::from_secs((interval.saturating_mul(4) / 5).clamp(30, cap))
    }

    fn new_lane_run(&self, lane: &str) -> LaneRun {
        LaneRun::new(
            self.lane_budget(lane),
            Duration::from_secs(self.collection.source_call_timeout_secs.clamp(5, 120)),
        )
    }

    pub(crate) async fn record_lane_status(
        &self,
        lane: &str,
        run: &LaneRun,
        report: Option<&MandatoryMonitoringReport>,
        disabled_reason: Option<&str>,
    ) {
        let now = current_unix_ms();
        let interval_secs = self.lane_interval_secs(lane);
        let mut guard = self.lane_status.write().await;
        let st = guard.entry(lane.to_string()).or_default();
        st.interval_secs = interval_secs;
        st.runs = st.runs.saturating_add(1);
        st.last_run_ms = now;
        st.last_duration_ms = run.started.elapsed().as_millis() as u64;
        st.source_errors = run.errors.clone();
        st.sources_ok = run.ok.iter().cloned().collect();
        st.needs_configuration = run.needs_configuration.iter().cloned().collect();
        st.disabled_reason = disabled_reason.map(String::from);
        if !run.ok.is_empty() {
            st.last_success_ms = Some(now);
        }
        st.last_error = run
            .errors
            .iter()
            .next()
            .map(|(k, v)| format!("{k}: {v}"))
            .or_else(|| {
                (run.ok.is_empty() && disabled_reason.is_none() && !run.needs_configuration.is_empty())
                    .then(|| String::from("needs_configuration"))
            });
        if let Some(r) = report {
            st.last_violated = r.violated_count;
            st.last_abstained = r.abstained_count;
            st.last_shadow_violations = r.shadow_violation_count;
        }
        drop(guard);
        if !run.errors.is_empty() {
            let mut m = self.lane_metrics.write().await;
            m.lane_collect_errors = m.lane_collect_errors.saturating_add(run.errors.len() as u64);
        }
    }

    /// `true` once any lane (or authenticated `/evaluate` feed) collected successfully within
    /// 2x its interval (G9). `false` before the first success.
    pub(crate) async fn live_collection_state(&self) -> (bool, Option<String>) {
        let now = current_unix_ms();
        let guard = self.lane_status.read().await;
        let connected = guard.values().any(|st| {
            st.last_success_ms.is_some_and(|t| {
                now.saturating_sub(t) <= i64::try_from(st.interval_secs.saturating_mul(2_000)).unwrap_or(i64::MAX)
            })
        });
        let last_err = guard
            .iter()
            .filter_map(|(lane, st)| st.last_error.as_ref().map(|e| (st.last_run_ms, format!("{lane}: {e}"))))
            .max_by_key(|(t, _)| *t)
            .map(|(_, e)| e);
        (connected, last_err)
    }

    async fn ensure_app_inventory(&self, src: &dyn MandatoryTelemetrySource, run: &mut LaneRun) -> Vec<AppInventoryEntry> {
        let cached = self.app_inventory.read().await.clone();
        if !cached.is_empty() {
            return cached;
        }
        let subs = self.collection.subscriptions.clone();
        if subs.is_empty() {
            run.need("subscriptions");
            return Vec::new();
        }
        if let Some(rows) = run
            .call("arg_app_inventory", src.query_resource_graph(&subs, ARG_WEB_SITES_HOSTS_KQL))
            .await
        {
            let inv = build_app_inventory(&rows);
            *self.app_inventory.write().await = inv.clone();
            return inv;
        }
        Vec::new()
    }

    /// Runs one lane with the configured live source (or records `needs_configuration`).
    pub async fn run_lane_once(&self, lane: &str) -> Option<MandatoryMonitoringReport> {
        let Some(src) = self.telemetry_source.clone() else {
            let mut run = self.new_lane_run(lane);
            run.need("telemetry_source");
            self.record_lane_status(lane, &run, None, None).await;
            return None;
        };
        let now = current_unix_ms();
        match lane {
            LANE_FAST => self.run_fast_lane_with(src.as_ref(), now).await,
            LANE_BASELINE => self.run_baseline_lane_with(src.as_ref(), now).await,
            LANE_WEEKLY => self.run_weekly_lane_with(src.as_ref(), now).await,
            LANE_KUDU => self.run_kudu_lane_with(src.as_ref(), now).await,
            _ => None,
        }
    }

    // -----------------------------------------------------------------------------------------
    // Fast Security Lane (5m): ARG snapshot diff + last-10m Activity Log + caller join
    // -----------------------------------------------------------------------------------------
    pub async fn run_fast_lane_with(
        &self,
        src: &dyn MandatoryTelemetrySource,
        now_ms: i64,
    ) -> Option<MandatoryMonitoringReport> {
        let mut run = self.new_lane_run(LANE_FAST);
        let subs = self.collection.subscriptions.clone();
        let mut arg_snapshots = Vec::new();

        if subs.is_empty() {
            run.need("subscriptions");
        } else {
            let sites = run.call("arg_sites", src.query_resource_graph(&subs, ARG_WEB_SITES_HOSTS_KQL)).await;
            let basic = run.call("arg_basic_auth", src.query_resource_graph(&subs, ARG_BASIC_AUTH_POLICIES_KQL)).await;
            let subnets = run.call("arg_subnets", src.query_resource_graph(&subs, ARG_SUBNET_DELEGATIONS_KQL)).await;
            let nsg = run.call("arg_nsg_sql_fw", src.query_resource_graph(&subs, ARG_NSG_AND_SQL_FW_KQL)).await;
            let pips = run.call("arg_public_ips", src.query_resource_graph(&subs, ARG_PUBLIC_IPS_KQL)).await;
            let paas = run.call("arg_paas_public", src.query_resource_graph(&subs, ARG_PAAS_PUBLIC_ACCESS_KQL)).await;
            if let Some(site_rows) = sites.as_ref() {
                *self.app_inventory.write().await = build_app_inventory(site_rows);
            }
            // G12: ARG may not index `microsoft.sql/servers/firewallrules`; bounded ARM fallback.
            let mut sql_fallback: Option<Vec<Value>> = Some(Vec::new());
            if let Some(nsg_rows) = nsg.as_ref() {
                if arg_missing_sql_firewall_rules(nsg_rows) {
                    match run.call("arg_sql_servers", src.query_resource_graph(&subs, ARG_SQL_SERVERS_KQL)).await {
                        Some(servers) => {
                            let ids: Vec<String> = servers
                                .iter()
                                .map(|r| super::collectors::s(r, "id"))
                                .filter(|s| !s.is_empty())
                                .take(self.collection.max_sql_fw_fallback_servers)
                                .collect();
                            let per_call = run.per_call;
                            let results: Vec<(String, Result<Value, String>)> = stream::iter(ids)
                                .map(|id| async move {
                                    let path = format!("{}/firewallRules?api-version=2021-11-01", id.trim_end_matches('/'));
                                    let r = bounded(per_call, src.arm_get(&path)).await;
                                    (id, r)
                                })
                                .buffer_unordered(ARM_CONCURRENCY)
                                .collect()
                                .await;
                            let mut rows = Vec::new();
                            for (id, r) in results {
                                match r {
                                    Ok(v) => rows.extend(arm_firewall_rules_to_rows(&id, &v)),
                                    Err(e) => {
                                        run.errors.insert(String::from("arm_sql_firewall_rules"), sanitize_error(&e));
                                        sql_fallback = None;
                                    }
                                }
                            }
                            if let Some(acc) = sql_fallback.as_mut() {
                                *acc = rows;
                                run.ok.insert(String::from("arm_sql_firewall_rules"));
                            }
                        }
                        None => sql_fallback = None,
                    }
                }
            }
            // All-or-nothing: an incomplete generation would fabricate "new" drift next cycle.
            if let (Some(sites), Some(basic), Some(subnets), Some(nsg), Some(pips), Some(paas), Some(sql_fw)) =
                (sites, basic, subnets, nsg, pips, paas, sql_fallback)
            {
                let rows = ArgFastLaneRows {
                    sites,
                    basic_auth: basic,
                    subnets,
                    nsg_and_fw: nsg,
                    public_ips: pips,
                    paas_public: paas,
                    sql_fw_fallback: sql_fw,
                };
                arg_snapshots = build_arg_security_snapshots(&subs, &rows).into_values().collect();
            }
        }

        let mut arm_events = Vec::new();
        let mut app_deployments = Vec::new();
        if let Some(ws) = self.collection.workspace_id.clone() {
            if let Some(rows) = run.call("la_azure_activity_10m", src.query_log_analytics(&ws, LA_AZURE_ACTIVITY_10M_KQL, "PT15M")).await {
                arm_events = map_activity_rows_to_arm_events(&rows, now_ms);
            }
            if let Some(rows) = run.call("la_app_service_audit_10m", src.query_log_analytics(&ws, LA_APP_SERVICE_AUDIT_10M_KQL, "PT15M")).await {
                app_deployments = map_app_service_audit_rows(&rows, now_ms);
            }
        } else {
            run.need("workspace_id");
        }

        // G6: resource -> (caller, ip) join from the current pull + rolling 65m ARM ring.
        let ring: Vec<_> = self.rolling_arm_events.read().await.iter().cloned().collect();
        let caller_attributions = derive_caller_attributions(&arm_events, &ring);

        let learned_events = arm_events.clone();
        let req = MandatoryEvaluationRequest {
            now_ms: Some(now_ms),
            arm_events,
            arg_snapshots,
            caller_attributions,
            app_deployments,
            ..MandatoryEvaluationRequest::default()
        };
        let report = if run.ok.is_empty() {
            None
        } else {
            Some(self.evaluate_cycle(req).await)
        };
        self.observe_learned(now_ms, |l| l.observe_cycle(now_ms, &learned_events, &[], &[], &[]))
            .await;
        self.record_lane_status(LANE_FAST, &run, report.as_ref(), None).await;
        report
    }

    async fn observe_learned(&self, now_ms: i64, f: impl FnOnce(&mut LearnedIdentityBaselines)) {
        let snapshot = {
            let mut guard = self.learned.write().await;
            f(&mut guard);
            guard.clone()
        };
        if let Ok(blob) = fdai_http_runtime::serde_json::to_value(&snapshot) {
            if let Err(err) = self
                .persistence
                .persist_state_blob(LEARNED_IDENTITIES_BLOB_KEY, &blob, now_ms, None)
                .await
            {
                *self.last_persistence_error.write().await = Some(err);
            }
        }
    }

    // -----------------------------------------------------------------------------------------
    // Baseline & Anomaly Lane (15m): Metrics + Entra/KV/AOAI/Egress + 14d KST baselines
    // -----------------------------------------------------------------------------------------
    pub async fn run_baseline_lane_with(
        &self,
        src: &dyn MandatoryTelemetrySource,
        now_ms: i64,
    ) -> Option<MandatoryMonitoringReport> {
        let mut run = self.new_lane_run(LANE_BASELINE);
        let subs = self.collection.subscriptions.clone();
        let ws = self.collection.workspace_id.clone();
        let (win_start, win_end) = last_complete_quarter_window(now_ms);

        let mut http_counts = BTreeMap::new();
        let mut req = MandatoryEvaluationRequest {
            now_ms: Some(now_ms),
            ..MandatoryEvaluationRequest::default()
        };
        let mut aoai_usage = Vec::new();
        if let Some(ws) = ws.as_deref() {
            if let Some(rows) = run.call("la_appsvc_http_15m", src.query_log_analytics(ws, LA_APPSVC_HTTP_15M_KQL, "PT20M")).await {
                http_counts = map_http_log_counts(&rows);
            }
            if let Some(rows) = run.call("la_signin_15m", src.query_log_analytics(ws, LA_SIGNIN_15M_KQL, "PT20M")).await {
                req.entra_signins = map_signin_rows(&rows, now_ms);
            }
            if let Some(rows) = run.call("la_risk_events_15m", src.query_log_analytics(ws, LA_RISK_EVENTS_15M_KQL, "PT20M")).await {
                req.entra_risk_events = map_risk_event_rows(&rows, now_ms);
            }
            if let Some(rows) = run.call("la_sp_signin_15m", src.query_log_analytics(ws, LA_SP_SIGNIN_15M_KQL, "PT20M")).await {
                req.sp_signin_samples = map_sp_signin_rows(&rows, now_ms);
            }
            if let Some(rows) = run.call("la_audit_15m", src.query_log_analytics(ws, LA_AUDIT_15M_KQL, "PT20M")).await {
                let (ca, sp) = map_audit_rows(&rows, now_ms);
                req.entra_ca_policy_events = ca;
                req.sp_audit_events = sp;
            }
            if let Some(rows) = run.call("la_keyvault_15m", src.query_log_analytics(ws, LA_KEYVAULT_15M_KQL, "PT20M")).await {
                req.kv_access_samples = map_keyvault_rows(&rows, now_ms);
            }
            if let Some(rows) = run.call("la_aoai_15m", src.query_log_analytics(ws, LA_AOAI_15M_KQL, "PT20M")).await {
                let (usage, per_caller) = map_aoai_rows(&rows, now_ms);
                aoai_usage = usage;
                req.aoai_usage_samples = per_caller;
            }
            if let Some(rows) = run.call("la_egress_15m", src.query_log_analytics(ws, LA_EGRESS_15M_KQL, "PT20M")).await {
                req.egress_flow_samples = map_egress_rows(&rows, now_ms);
            }
            if let Some(kql) = build_table_health_24h_kql(&self.config.policy.required_telemetry_tables) {
                if let Some(rows) = run.call("la_table_health_24h", src.query_log_analytics(ws, &kql, "P1D")).await {
                    req.telemetry_table_health =
                        map_table_health_rows(&self.config.policy.required_telemetry_tables, &rows);
                }
            }
        } else {
            run.need("workspace_id");
        }

        // App Service / slot metrics (pq-01) — bounded app count & concurrency.
        let inventory = self.ensure_app_inventory(src, &mut run).await;
        let apps: Vec<AppInventoryEntry> = inventory.into_iter().take(self.collection.max_metric_apps).collect();
        if !apps.is_empty() {
            let per_call = run.per_call;
            let results: Vec<(AppInventoryEntry, Result<Value, String>, Result<Value, String>)> = stream::iter(apps)
                .map(|app| async move {
                    let (names_a, names_b) = app_metric_names(&app);
                    let a = build_metrics_path(&app.resource_id, names_a, win_start, win_end);
                    let ra = bounded(per_call, src.arm_get(&a)).await;
                    let rb = match names_b {
                        Some(nb) => {
                            let b = build_metrics_path(&app.resource_id, nb, win_start, win_end);
                            bounded(per_call, src.arm_get(&b)).await
                        }
                        None => Err(String::from("metric_set_not_applicable")),
                    };
                    (app, ra, rb)
                })
                .buffer_unordered(METRICS_CONCURRENCY)
                .collect()
                .await;
            let mut store = self.baselines.write().await;
            let mut any_ok = false;
            for (app, ra, rb) in results {
                let Ok(va) = ra else {
                    if let Err(e) = ra {
                        run.errors.insert(String::from("metrics_app_service"), sanitize_error(&e));
                    }
                    continue;
                };
                any_ok = true;
                let ma = parse_metrics_totals(&va);
                let (mb, fold_b) = match rb {
                    Ok(vb) => (parse_metrics_totals(&vb), true),
                    Err(_) => (BTreeMap::new(), false),
                };
                let mut sample = AppServiceTrafficSample {
                    resource_id: app.resource_id.clone(),
                    subscription_id: app.subscription_id.clone(),
                    is_slot_or_staging: app.is_slot,
                    is_stopped: app.is_stopped,
                    timestamp_ms: win_start,
                    requests_count: app_requests_from_metrics(&app, &ma),
                    http_log_count: http_counts
                        .get(&app.resource_id.trim_end_matches('/').to_ascii_lowercase())
                        .copied()
                        .unwrap_or(0),
                    bytes_sent: ma.get("BytesSent").copied().unwrap_or(0.0).round() as u64,
                    cpu_time_ms: (mb.get("CpuTime").copied().unwrap_or(0.0) * 1_000.0).round() as u64,
                    app_connections: mb.get("AppConnections").copied().unwrap_or(0.0).round() as u64,
                    ..AppServiceTrafficSample::default()
                };
                store.apply_and_fold_traffic(&mut sample, fold_b);
                req.app_traffic_samples.push(sample);
            }
            if any_ok {
                run.ok.insert(String::from("metrics_app_service"));
            }
        }

        // AOAI tokens (Metrics `TokenTransaction`) for per-resource usage samples, then baselines.
        if !aoai_usage.is_empty() {
            let per_call = run.per_call;
            let targets: Vec<String> = aoai_usage
                .iter()
                .take(self.collection.max_aoai_metric_resources)
                .map(|u| u.resource_id.clone())
                .collect();
            let tokens: BTreeMap<String, f64> = stream::iter(targets)
                .map(|rid| async move {
                    let p = build_metrics_path(&rid, "TokenTransaction", win_start, win_end);
                    let v = bounded(per_call, src.arm_get(&p)).await.ok().map(|v| parse_metrics_totals(&v));
                    (rid.to_ascii_lowercase(), v.and_then(|m| m.get("TokenTransaction").copied()))
                })
                .buffer_unordered(METRICS_CONCURRENCY)
                .filter_map(|(k, v)| async move { v.map(|t| (k, t)) })
                .collect()
                .await;
            let mut store = self.baselines.write().await;
            for mut usage in aoai_usage {
                usage.timestamp_ms = win_start;
                usage.total_tokens = tokens
                    .get(&usage.resource_id.to_ascii_lowercase())
                    .copied()
                    .unwrap_or(0.0)
                    .round() as u64;
                store.apply_and_fold_aoai(&mut usage);
                req.aoai_usage_samples.push(usage);
            }
        }

        if subs.is_empty() {
            run.need("subscriptions");
        } else if let Some(rows) = run.call("arg_defender_pricings", src.query_resource_graph(&subs, ARG_DEFENDER_PRICINGS_KQL)).await {
            req.defender_postures = map_defender_rows(&subs, &rows);
        }

        // G5: learned baselines -> sample days (BEFORE folding this cycle's observations).
        {
            let learned = self.learned.read().await;
            learned.annotate_samples(
                now_ms,
                &mut req.sp_signin_samples,
                &mut req.kv_access_samples,
                &mut req.aoai_usage_samples,
            );
        }

        let sp = req.sp_signin_samples.clone();
        let kv = req.kv_access_samples.clone();
        let aoai = req.aoai_usage_samples.clone();
        let report = if run.ok.is_empty() {
            None
        } else {
            Some(self.evaluate_cycle(req).await)
        };
        self.observe_learned(now_ms, |l| l.observe_cycle(now_ms, &[], &sp, &kv, &aoai)).await;
        self.persist_dirty_baselines(now_ms).await;
        self.record_lane_status(LANE_BASELINE, &run, report.as_ref(), None).await;
        report
    }

    pub(crate) async fn persist_dirty_baselines(&self, now_ms: i64) {
        let dirty = self.baselines.write().await.take_dirty();
        if dirty.is_empty() || !self.persistence.is_pg_configured() {
            return;
        }
        let today = super::baselines::kst_day_index(now_ms);
        let mut stmts = Vec::with_capacity(dirty.len());
        for (key, days) in dirty {
            let prior: Vec<_> = days.iter().filter(|(d, _)| **d < today && **d >= today - 14).collect();
            let samples: u64 = prior.iter().map(|(_, b)| u64::from(b.samples)).sum();
            let sum: f64 = prior.iter().map(|(_, b)| b.sum).sum();
            let avg = if samples > 0 { sum / samples as f64 } else { 0.0 };
            let Ok(json) = fdai_http_runtime::serde_json::to_value(&days) else {
                continue;
            };
            if let Ok(sql) = build_upsert_baseline_series_sql(
                &key.resource_id,
                &key.metric,
                key.kst_hour,
                prior.len() as u16,
                avg,
                &json,
                now_ms,
            ) {
                stmts.push(sql);
            }
        }
        if let Err(err) = self.persistence.execute_upserts(&stmts).await {
            *self.last_persistence_error.write().await = Some(err);
        }
    }

    // -----------------------------------------------------------------------------------------
    // Weekly Drift Lane (7d): ARM appsettings/list (WEBSITE_RUN_FROM_PACKAGE flag only) + SCM basic auth
    // -----------------------------------------------------------------------------------------
    pub async fn run_weekly_lane_with(
        &self,
        src: &dyn MandatoryTelemetrySource,
        now_ms: i64,
    ) -> Option<MandatoryMonitoringReport> {
        let mut run = self.new_lane_run(LANE_WEEKLY);
        let subs = self.collection.subscriptions.clone();
        if subs.is_empty() {
            run.need("subscriptions");
            self.record_lane_status(LANE_WEEKLY, &run, None, None).await;
            return None;
        }
        let Some(site_rows) = run.call("arg_sites", src.query_resource_graph(&subs, ARG_WEB_SITES_AND_SLOTS_KQL)).await else {
            self.record_lane_status(LANE_WEEKLY, &run, None, None).await;
            return None;
        };
        let scm_map = run
            .call("arg_basic_auth", src.query_resource_graph(&subs, ARG_BASIC_AUTH_POLICIES_KQL))
            .await
            .map(|rows| extract_basic_auth_map_from_arg_rows(&rows).0)
            .unwrap_or_default();

        let apps: Vec<Value> = site_rows
            .iter()
            .filter(|r| !super::collectors::s(r, "id").is_empty())
            .take(self.collection.max_weekly_apps)
            .cloned()
            .collect();
        let per_call = run.per_call;
        let scm_ref = &scm_map;
        let results: Vec<(Value, Result<String, String>, Result<bool, String>)> = stream::iter(apps)
            .map(|row| async move {
                let id = super::collectors::s(&row, "id");
                let id_lc = id.trim_end_matches('/').to_ascii_lowercase();
                // Only the normalized flag survives; app-setting values are dropped immediately.
                let flag = bounded(per_call, src.arm_list_appsettings(&id))
                    .await
                    .map(|v| extract_run_from_package_flag_from_arm_appsettings(&v));
                let basic = match scm_ref.get(&id_lc) {
                    Some(b) => Ok(*b),
                    None => {
                        let p = format!(
                            "{}/basicPublishingCredentialsPolicies/scm?api-version=2023-12-01",
                            id.trim_end_matches('/')
                        );
                        bounded(per_call, src.arm_get(&p)).await.map(|v| {
                            v.pointer("/properties/allow").and_then(Value::as_bool).unwrap_or(false)
                        })
                    }
                };
                (row, flag, basic)
            })
            .buffer_unordered(ARM_CONCURRENCY)
            .collect()
            .await;

        let mut flags = BTreeMap::new();
        let mut scm = BTreeMap::new();
        let mut known_rows = Vec::new();
        for (row, flag, basic) in results {
            let id_lc = super::collectors::s(&row, "id").trim_end_matches('/').to_ascii_lowercase();
            match (flag, basic) {
                (Ok(f), Ok(b)) => {
                    flags.insert(id_lc.clone(), f);
                    scm.insert(id_lc, b);
                    known_rows.push(row);
                }
                (Err(e), _) => {
                    run.errors.insert(String::from("arm_appsettings_list"), sanitize_error(&e));
                }
                (_, Err(e)) => {
                    run.errors.insert(String::from("arm_basic_auth_policy"), sanitize_error(&e));
                }
            }
        }
        if !known_rows.is_empty() {
            run.ok.insert(String::from("arm_appsettings_list"));
        }
        // Apps with unknown flag/basic-auth state are omitted (never default to compliant).
        let samples = merge_weekly_app_config_drift_with_basic_auth(&known_rows, &flags, &scm);
        let req = MandatoryEvaluationRequest {
            now_ms: Some(now_ms),
            weekly_app_config_samples: samples,
            ..MandatoryEvaluationRequest::default()
        };
        let report = Some(self.evaluate_cycle(req).await);
        self.record_lane_status(LANE_WEEKLY, &run, report.as_ref(), None).await;
        report
    }

    // -----------------------------------------------------------------------------------------
    // Opt-in Kudu Lane (1h): GET-only Entra Bearer metadata probe (names/paths/mtime/size only)
    // -----------------------------------------------------------------------------------------
    pub async fn run_kudu_lane_with(
        &self,
        src: &dyn MandatoryTelemetrySource,
        now_ms: i64,
    ) -> Option<MandatoryMonitoringReport> {
        let mut run = self.new_lane_run(LANE_KUDU);
        if !self.config.policy.enable_kudu_artifact_probe {
            self.record_lane_status(LANE_KUDU, &run, None, Some("enable_kudu_artifact_probe=false"))
                .await;
            return None;
        }
        let inventory = self.ensure_app_inventory(src, &mut run).await;
        let apps: Vec<AppInventoryEntry> = inventory.into_iter().take(self.collection.max_kudu_apps).collect();
        let known_snapshot = self.kudu_known.read().await.clone();
        let per_call = run.per_call;
        let known_ref = &known_snapshot;

        type KuduOutcome = (AppInventoryEntry, Result<(KuduArtifactProbeSnapshot, KuduKnownArtifacts), String>);
        let outcomes: Vec<KuduOutcome> = stream::iter(apps)
            .map(|app| async move {
                if app.scm_host.is_empty() {
                    return (app, Err(String::from("scm_host_unknown")));
                }
                let base = format!("https://{}", app.scm_host);
                let mut listings: BTreeMap<&'static str, Value> = BTreeMap::new();
                for path in super::telemetry_source::KUDU_READONLY_GET_PATHS {
                    let req = match KuduGetRequest::new(&base, path) {
                        Ok(r) => r,
                        Err(e) => return (app, Err(String::from(e))),
                    };
                    match bounded(per_call, src.kudu_get(&req)).await {
                        Ok(v) => {
                            listings.insert(path, v);
                        }
                        Err(e) => return (app, Err(sanitize_error(&e))),
                    }
                }
                let get = |p: &str| listings.get(p).cloned().unwrap_or(Value::Null);
                let mut files = kudu_metadata_only(&get("/api/vfs/site/wwwroot/"), "site/wwwroot/");
                files.extend(kudu_metadata_only(&get("/api/vfs/site/jobs/"), "site/jobs/"));
                files.extend(kudu_metadata_only(
                    &get("/api/vfs/site/wwwroot/App_Data/jobs/"),
                    "site/wwwroot/App_Data/jobs/",
                ));
                let traces = kudu_metadata_only(&get("/api/vfs/LogFiles/Application/"), "LogFiles/Application/");
                let webjobs: Vec<Value> = get("/api/webjobs").as_array().cloned().unwrap_or_default();
                let procs: Vec<Value> = get("/api/processes").as_array().cloned().unwrap_or_default();
                let name_of = |v: &Value| v.get("path").and_then(Value::as_str).map(String::from);
                let current_files: BTreeSet<String> =
                    files.iter().filter_map(name_of).take(MAX_KNOWN_ARTIFACTS).collect();
                let current_traces: BTreeSet<String> =
                    traces.iter().filter_map(name_of).take(MAX_KNOWN_ARTIFACTS).collect();
                let key = app.resource_id.trim_end_matches('/').to_ascii_lowercase();
                // First snapshot seeds the baseline (only NEW-since-last-snapshot artifacts alert).
                let (prev_files, prev_traces) = match known_ref.get(&key) {
                    Some(k) => (k.files.clone(), k.traces.clone()),
                    None => (current_files.clone(), current_traces.clone()),
                };
                let snap = parse_kudu_readonly_probe_metadata(
                    &app.resource_id,
                    &app.subscription_id,
                    now_ms,
                    app.is_stopped,
                    &prev_files,
                    &prev_traces,
                    &files,
                    &webjobs,
                    &procs,
                    &traces,
                );
                let known = KuduKnownArtifacts {
                    files: current_files,
                    traces: current_traces,
                    updated_at_ms: now_ms,
                };
                (app, Ok((snap, known)))
            })
            .buffer_unordered(ARM_CONCURRENCY)
            .collect()
            .await;

        let mut snapshots = Vec::new();
        let mut abstained = Vec::new();
        for (app, outcome) in outcomes {
            match outcome {
                Ok((snap, known)) => {
                    let key = app.resource_id.trim_end_matches('/').to_ascii_lowercase();
                    if let Ok(blob) = fdai_http_runtime::serde_json::to_value(&known) {
                        if let Err(err) = self
                            .persistence
                            .persist_state_blob(&format!("{KUDU_KNOWN_BLOB_PREFIX}{key}"), &blob, now_ms, None)
                            .await
                        {
                            *self.last_persistence_error.write().await = Some(err);
                        }
                    }
                    self.kudu_known.write().await.insert(key, known);
                    snapshots.push(snap);
                }
                Err(reason) => {
                    // Private Endpoint / RBAC / unreachable => abstained with reason, never compliant.
                    run.errors.insert(String::from("kudu_get"), reason.clone());
                    let short = if reason.starts_with("kudu_unreachable") {
                        "kudu_unreachable"
                    } else {
                        reason.split(':').next().unwrap_or("kudu_error")
                    };
                    abstained.push(kudu_abstained_finding(&app, now_ms, short));
                }
            }
        }
        if !snapshots.is_empty() {
            run.ok.insert(String::from("kudu_get"));
        }
        let report = if snapshots.is_empty() && abstained.is_empty() {
            None
        } else {
            let req = MandatoryEvaluationRequest {
                now_ms: Some(now_ms),
                kudu_artifact_snapshots: snapshots,
                ..MandatoryEvaluationRequest::default()
            };
            let mut r = self.evaluate_cycle(req).await;
            append_abstained_findings(&mut r, abstained);
            *self.last_report.write().await = Some(r.clone());
            Some(r)
        };
        self.record_lane_status(LANE_KUDU, &run, report.as_ref(), None).await;
        report
    }

    /// Hydrates learned identities, Kudu known sets, and baseline series from PostgreSQL.
    pub(crate) async fn hydrate_lane_state(&self, now_ms: i64) -> Result<(), String> {
        for (_, blob) in self.persistence.load_state_blobs(LEARNED_IDENTITIES_BLOB_KEY, false, now_ms).await? {
            if let Ok(l) = fdai_http_runtime::serde_json::from_value::<LearnedIdentityBaselines>(blob) {
                let mut guard = self.learned.write().await;
                if guard.learning_started_ms == 0 {
                    *guard = l;
                    guard.prune(now_ms);
                }
            }
        }
        for (key, blob) in self.persistence.load_state_blobs(KUDU_KNOWN_BLOB_PREFIX, true, now_ms).await? {
            if let Ok(k) = fdai_http_runtime::serde_json::from_value::<KuduKnownArtifacts>(blob) {
                let app = key.trim_start_matches(KUDU_KNOWN_BLOB_PREFIX).to_string();
                self.kudu_known.write().await.entry(app).or_insert(k);
            }
        }
        let series = self.persistence.load_baseline_series().await?;
        let mut store = self.baselines.write().await;
        let cutoff = super::baselines::kst_day_index(now_ms) - 15;
        for (res, metric, hour, json) in series {
            if let Ok(days) = fdai_http_runtime::serde_json::from_value::<
                BTreeMap<i64, super::baselines::DayHourBucket>,
            >(json)
            {
                let days: BTreeMap<_, _> = days.into_iter().filter(|(d, _)| *d >= cutoff).collect();
                store.hydrate_series(
                    super::baselines::BaselineSeriesKey {
                        resource_id: res,
                        metric,
                        kst_hour: hour,
                    },
                    days,
                );
            }
        }
        let _ = DAY_MS;
        Ok(())
    }
}

/// Encodes the rolling ARM ring for PostgreSQL (newest `cap` events).
#[must_use]
pub fn encode_arm_ring_blob(
    events: &[fdai_domain_core::subscription_security_shield::mandatory_monitoring::MandatoryArmEvent],
    cap: usize,
) -> Value {
    let start = events.len().saturating_sub(cap);
    json!({ "schema": "fdai.mandatory_monitoring.arm_ring.v1", "events": &events[start..] })
}

/// Decodes a persisted ARM ring, dropping events older than `ttl_ms` relative to `now_ms`.
#[must_use]
pub fn decode_arm_ring_blob(
    blob: &Value,
    now_ms: i64,
    ttl_ms: i64,
) -> Vec<fdai_domain_core::subscription_security_shield::mandatory_monitoring::MandatoryArmEvent> {
    let cutoff = now_ms.saturating_sub(ttl_ms);
    let mut out: Vec<fdai_domain_core::subscription_security_shield::mandatory_monitoring::MandatoryArmEvent> = blob
        .get("events")
        .cloned()
        .and_then(|v| fdai_http_runtime::serde_json::from_value(v).ok())
        .unwrap_or_default();
    out.retain(|e| e.timestamp_ms >= cutoff);
    out.sort_by_key(|e| e.timestamp_ms);
    out
}
