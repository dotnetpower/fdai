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
use fdai_domain_core::subscription_security_shield::entra_signin_detector::EntraSignInRecord;
use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
    ActivityLogCoverageReport, ActivityLogCoverageState, AppServiceTrafficSample, IdentityRecordKind,
    IdentityRecordSource, IdentitySourceStatus,
    KuduArtifactProbeSnapshot, MandatoryControlFinding, MandatoryEvaluationStatus,
    MandatoryMonitoringReport, MandatoryNotificationChannel, MandatoryPriority, TelemetryTableHealth,
    EgressPath, EgressWatch, ABSTAIN_LA_RESULT_TRUNCATED,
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
use super::activity_log_direct::{read_activity_log_direct, DirectActivityRead, DIRECT_OVERLAP_MS, SOURCE_ACTIVITY_LOG_DIRECT};
use super::source_windows::{IngestionWindow, INGESTION_OVERLAP_MS, SIGNIN_OVERLAP_MS};
use super::activity_log_lane::dedupe_arm_events;
use super::identity_logs::{
    dedupe_signins, TRAVEL_MEMORY_MS, GRAPH_AUTOMATIC, GRAPH_DIRECTORY, GRAPH_INTERACTIVE, GRAPH_MANAGED_IDENTITY, GRAPH_SERVICE_PRINCIPAL,
};
use super::ai_usage::SOURCE_AI_METRICS;
use super::network_egress::SOURCE_PATHS;
use super::baselines::{LearnedIdentityBaselines, DAY_MS, QUARTER_HOUR_MS};
use super::collectors::{
    arg_missing_sql_firewall_rules, arm_firewall_rules_to_rows, build_app_inventory,
    build_arg_security_snapshots, build_metrics_path, build_table_health_24h_kql,
    derive_caller_attributions, kudu_metadata_only, last_complete_quarter_window,
    map_activity_rows_to_arm_events, map_aoai_rows, map_app_service_audit_rows, map_audit_rows,
    map_defender_rows, map_directory_audit_rows, map_egress_rows, map_http_log_counts, map_keyvault_rows,
    map_risk_event_rows, map_signin_rows, map_sp_signin_rows, map_table_health_rows,
    format_iso_utc, parse_metric_series, MetricSeries, app_metric_names, metric_names_without_refused, app_requests_from_metrics, AppInventoryEntry, ArgFastLaneRows, ARG_DEFENDER_PRICINGS_KQL,
    ARG_SQL_SERVERS_KQL, ARG_WEB_SITES_HOSTS_KQL, LA_AOAI_15M_KQL, LA_APPSVC_HTTP_15M_KQL,
    LA_APP_SERVICE_AUDIT_10M_KQL, LA_AUDIT_15M_KQL, LA_AZURE_ACTIVITY_10M_KQL, LA_EGRESS_15M_KQL,
    LA_KEYVAULT_15M_KQL, LA_RISK_EVENTS_15M_KQL, LA_SIGNIN_15M_KQL, LA_SP_SIGNIN_15M_KQL,
    classify_activity_log_coverage, dedupe_activity_rows, la_query_row_cap,
    la_source_affected_controls, merge_workspace_ids, subscription_diagnostic_settings_path,
    workspace_customer_id_map, ARG_LOG_ANALYTICS_WORKSPACES_KQL, COVERAGE_ARM_CONCURRENCY,
    LA_AZURE_ACTIVITY_PROBE_KQL, MAX_COVERAGE_SUBSCRIPTIONS,
};
use super::persistence::{
    build_upsert_baseline_series_sql, ACTIVITY_LOG_COVERAGE_BLOB_KEY, EGRESS_PATHS_BLOB_KEY, KUDU_KNOWN_BLOB_PREFIX,
    DISPATCH_LOG_BLOB_KEY, LEARNED_IDENTITIES_BLOB_KEY, SEEN_EVENTS_BLOB_KEY,
    KNOWN_SETTINGS_BLOB_KEY, SOURCE_POSITIONS_BLOB_KEY, STOPPED_SINCE_BLOB_KEY,
};
use super::telemetry_source::{KuduGetRequest, MandatoryTelemetrySource};
use super::{
    current_unix_ms, CoverageStateBlob, LaneAbstention, MandatoryEvaluationRequest,
    MandatoryMonitoringObserverState,
};

/// Source key of the weekly `AzureActivity` readability probe.
pub const LA_SOURCE_ACTIVITY_PROBE: &str = "la_azure_activity_probe";
/// Source key of the Activity Log copy in Log Analytics.
pub(crate) const LA_SOURCE_ACTIVITY: &str = "la_azure_activity_10m";
/// Workspace discovery cache TTL (`azure_log_observer` ontology/env discovery).
const WORKSPACE_DISCOVERY_TTL_MS: i64 = 15 * 60 * 1_000;

pub const LANE_FAST: &str = "fast_security";
pub const LANE_BASELINE: &str = "baseline_anomaly";
pub const LANE_WEEKLY: &str = "weekly_drift";
pub const LANE_KUDU: &str = "kudu_probe";
pub const LANE_EVALUATE_API: &str = "evaluate_api";
const MAX_KNOWN_ARTIFACTS: usize = 5_000;
/// Position "source" that notes when a log source last returned any row.
pub(crate) const ROWS_SEEN: &str = "rows_seen";
/// Queries one source may use per cycle; what is left is read in the next cycle.
const MAX_WINDOW_QUERIES: usize = 48;
/// A window longer than this is read in halves when the whole of it cannot be answered.
const SPLIT_AFTER_FAILURE_MS: i64 = 90 * 60 * 1_000;
const METRICS_CONCURRENCY: usize = 8;
pub(crate) const SOURCE_APP_METRICS: &str = "metrics_app_service";
/// Azure keeps metrics for 93 days; two days in quarters stay within one answer per app.
const MAX_METRIC_CATCH_UP_MS: i64 = 2 * DAY_MS;
const METRIC_SETTLE_MS: i64 = 5 * 60 * 1_000;
/// Sign-ins judged together, and the step between two such groups after a longer gap.
const SIGNIN_SPAN_MS: i64 = 60 * 60 * 1_000;
const SIGNIN_STEP_MS: i64 = 25 * 60 * 1_000;
pub(crate) const ARM_CONCURRENCY: usize = 4;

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
    pub(crate) per_call: Duration,
    started: Instant,
    pub(crate) errors: BTreeMap<String, String>,
    pub(crate) ok: BTreeSet<String>,
    pub(crate) needs_configuration: BTreeSet<String>,
    /// LA sources whose result reached the row cap this cycle (affected controls abstain).
    pub(crate) truncated: BTreeSet<String>,
    /// Sources that were not read completely for another reason (affected controls abstain).
    pub(crate) incomplete: BTreeMap<String, &'static str>,
    /// Read positions to take over once the evidence is judged: `(source, key, read through)`.
    pub(crate) advances: Vec<(String, String, i64)>,
    /// Log Analytics sources whose records came from Microsoft Graph, so their gaps lose nothing.
    pub(crate) replaced: BTreeSet<String>,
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
            truncated: BTreeSet::new(),
            incomplete: BTreeMap::new(),
            advances: Vec::new(),
            replaced: BTreeSet::new(),
        }
    }

    /// Remaining lane budget (multi-workspace queries fan out, so they get the lane deadline
    /// rather than the single-call budget; each LA request is itself bounded).
    pub(crate) fn remaining(&self) -> Option<Duration> {
        let now = Instant::now();
        (now < self.deadline).then(|| self.deadline - now)
    }

    /// Why a source gives no complete picture this cycle, or `None` when it does.
    pub(crate) fn gap_of(&self, source: &str) -> Option<&'static str> {
        if self.replaced.contains(source) {
            return None;
        }
        if self.truncated.contains(source) {
            return Some(ABSTAIN_LA_RESULT_TRUNCATED);
        }
        if self.errors.contains_key(source) {
            return Some(ABSTAIN_SOURCE_READ_FAILED);
        }
        if self.errors.contains_key(&format!("{source}_workspaces")) {
            return Some(ABSTAIN_SOURCE_READ_PARTIAL);
        }
        self.incomplete.get(source).copied()
    }

    /// Abstentions for every source that was not read completely.
    pub(crate) fn lane_abstentions(&self) -> Vec<LaneAbstention> {
        let sources: BTreeSet<&str> = self
            .truncated
            .iter()
            .chain(self.incomplete.keys())
            .map(String::as_str)
            .chain(self.errors.keys().map(|k| k.strip_suffix("_workspaces").unwrap_or(k)))
            .collect();
        sources
            .into_iter()
            .filter_map(|src| {
                let controls = la_source_affected_controls(src);
                let reason = self.gap_of(src)?;
                (!controls.is_empty()).then(|| LaneAbstention {
                    source: src.to_string(),
                    reason: String::from(reason),
                    controls: controls.iter().map(|c| (*c).to_string()).collect(),
                })
            })
            .collect()
    }

    pub(crate) fn new_for_api() -> Self {
        Self::new(Duration::from_secs(1), Duration::from_secs(1))
    }

    fn budget(&self) -> Option<Duration> {
        let now = Instant::now();
        (now < self.deadline).then(|| self.per_call.min(self.deadline - now))
    }

    pub(crate) async fn call<T>(&mut self, source: &str, fut: impl Future<Output = Result<T, String>>) -> Option<T> {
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

/// Splits sign-ins into groups of at most an hour, oldest first. The sign-in rules count over all
/// records they get, so a whole outage in one group would turn slow, ordinary failures into a burst.
/// Groups overlap by more than the longest pattern the rules look for.
fn group_signins(mut records: Vec<EntraSignInRecord>) -> Vec<Vec<EntraSignInRecord>> {
    records.sort_by_key(|r| r.timestamp_ms);
    let Some(newest) = records.iter().filter(|r| !r.is_context()).map(|r| r.timestamp_ms).max() else {
        return Vec::new();
    };
    let oldest = records.iter().filter(|r| !r.is_context()).map(|r| r.timestamp_ms).min().unwrap_or(newest);
    let mut groups = Vec::new();
    let mut end = newest;
    loop {
        let start = end - SIGNIN_SPAN_MS;
        let group: Vec<EntraSignInRecord> = records
            .iter()
            .filter(|r| r.timestamp_ms <= end && (r.timestamp_ms > start || r.is_context()))
            .cloned()
            .collect();
        let people: BTreeSet<String> =
            group.iter().filter(|r| !r.is_context()).map(|r| r.user_principal_name.to_ascii_lowercase()).collect();
        // Where these people were in the hours before belongs to the same journey.
        let before = records.iter().filter(|r| {
            !r.is_context()
                && r.error_code == Some(0)
                && r.timestamp_ms <= start
                && r.timestamp_ms > start - TRAVEL_MEMORY_MS
                && people.contains(&r.user_principal_name.to_ascii_lowercase())
        });
        let mut group = group;
        group.extend(before.map(|r| EntraSignInRecord { context_only: true, ..r.clone() }));
        if group.iter().any(|r| !r.is_context()) {
            groups.push(group);
        }
        if start <= oldest {
            break;
        }
        end -= SIGNIN_STEP_MS;
    }
    groups.reverse();
    groups
}

/// Bounded, single-line error text (never echoes payloads beyond 200 chars).
pub(crate) fn sanitize_error(e: &str) -> String {
    e.chars()
        .filter(|c| !c.is_control())
        .take(200)
        .collect()
}

pub(crate) async fn bounded<T>(per_call: Duration, fut: impl Future<Output = Result<T, String>>) -> Result<T, String> {
    tokio::time::timeout(per_call, fut)
        .await
        .map_err(|_| String::from("source_call_timeout"))?
}

/// Reasons of lane abstentions besides `la_result_truncated`.
pub const ABSTAIN_SOURCE_READ_FAILED: &str = "source_read_failed";
pub const ABSTAIN_SOURCE_READ_PARTIAL: &str = "source_partly_unreadable";
pub const ABSTAIN_COLLECTION_LIMIT: &str = "collection_limit_reached";
pub const ABSTAIN_CATCHING_UP: &str = "catching_up_after_a_gap";
pub const ABSTAIN_GAP_TOO_LONG: &str = "gap_longer_than_catch_up";
/// Some networks reach the internet unrecorded.
pub const ABSTAIN_PATHS_UNWATCHED: &str = "egress_paths_unwatched";
/// A firewall sends logs that say nothing about its traffic.
pub const ABSTAIN_FIREWALL_UNREAD: &str = "firewall_logs_unreadable";
/// Jumps in use are judged from metrics, but who called from where is only in the request logs.
pub const ABSTAIN_NO_REQUEST_LOGS: &str = "no_ai_request_logs";

/// What a source is called for people; other sources keep their short key.
fn source_text(source: &str) -> (&str, &str) {
    match source {
        "la_signin_15m" => ("sign-ins in Log Analytics", "Log Analytics의 로그인 기록"),
        "la_audit_15m" => ("Entra ID changes in Log Analytics", "Log Analytics의 Entra ID 변경 기록"),
        "la_sp_signin_15m" => ("service principal sign-ins in Log Analytics", "Log Analytics의 서비스 주체 로그인"),
        "la_risk_events_15m" => ("Identity Protection risks in Log Analytics", "Log Analytics의 Identity Protection 위험 기록"),
        "graph_interactive" | "graph_interactive_v1" => ("sign-ins of people in Microsoft Graph", "Microsoft Graph의 사용자 로그인"),
        "graph_automatic" => ("sign-ins that apps do for people in Microsoft Graph", "Microsoft Graph의 앱이 대신 한 로그인"),
        "graph_service_principal" => ("service principal sign-ins in Microsoft Graph", "Microsoft Graph의 서비스 주체 로그인"),
        "graph_managed_identity" => ("managed identity sign-ins in Microsoft Graph", "Microsoft Graph의 관리 ID 로그인"),
        "graph_directory_changes" => ("Entra ID changes in Microsoft Graph", "Microsoft Graph의 Entra ID 변경 기록"),
        "la_aoai_15m" => ("request logs of Azure OpenAI", "Azure OpenAI 요청 기록"),
        "metrics_ai_accounts" => ("use of AI accounts in Azure metrics", "Azure 메트릭의 AI 계정 사용량"),
        "la_firewall_15m" => ("firewall logs in Log Analytics", "Log Analytics의 방화벽 로그"),
        "la_cloud_ngfw_15m" => ("Palo Alto Cloud NGFW logs in Log Analytics", "Log Analytics의 Palo Alto Cloud NGFW 로그"),
        "arm_virtual_hubs" | "arg_virtual_hubs" => ("Virtual WAN hubs", "Virtual WAN 허브"),
        "flow_log_storage" => ("network flow logs in Storage", "Storage의 네트워크 흐름 로그"),
        "egress_paths" => ("ways to the internet", "인터넷으로 나가는 경로"),
        "arg_ai_accounts" => ("the list of AI accounts", "AI 계정 목록"),
        other => (other, other),
    }
}

fn abstention_text(reason: &str) -> (&'static str, &'static str) {
    match reason {
        ABSTAIN_LA_RESULT_TRUNCATED => ("the result reached its row cap", "결과가 최대 행 수에 도달했습니다"),
        ABSTAIN_SOURCE_READ_PARTIAL => ("a part of the source could not be read", "일부를 읽지 못했습니다"),
        ABSTAIN_NO_REQUEST_LOGS => (
            "no request logs arrive, so a new caller or address is not found; jumps in tokens, requests, and errors are",
            "요청 기록이 들어오지 않아 새 호출자나 새 IP는 찾지 못합니다. 토큰, 요청, 오류 급증은 찾습니다",
        ),
        ABSTAIN_FIREWALL_UNREAD => ("a firewall sends logs that cannot be judged", "판단할 수 없는 방화벽 로그가 들어옵니다"),
        ABSTAIN_PATHS_UNWATCHED => ("some networks reach the internet unrecorded", "인터넷 통신이 기록되지 않는 네트워크가 있습니다"),
        ABSTAIN_COLLECTION_LIMIT => ("there are more resources than one cycle reads", "한 번에 읽는 리소스 수를 넘었습니다"),
        ABSTAIN_CATCHING_UP => ("records from an earlier gap are still being read", "끊겼던 동안의 기록을 아직 읽는 중입니다"),
        ABSTAIN_GAP_TOO_LONG => ("the gap was too long to read it all again", "끊긴 기간이 너무 길어 모두 다시 읽지 못했습니다"),
        _ => ("the source could not be read", "읽지 못했습니다"),
    }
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

/// Applies one lane abstention: a single abstained finding (carrier = first control) and every
/// listed control that is `Compliant` / `Unobserved` becomes `Abstained` (`Violated` is kept).
pub(crate) fn abstain_controls(report: &mut MandatoryMonitoringReport, a: &LaneAbstention, now_ms: i64) {
    let Some(carrier) = a.controls.first() else {
        return;
    };
    for cid in &a.controls {
        let entry = report
            .control_statuses
            .entry(cid.clone())
            .or_insert(MandatoryEvaluationStatus::Unobserved);
        if matches!(
            *entry,
            MandatoryEvaluationStatus::Compliant | MandatoryEvaluationStatus::Unobserved
        ) {
            *entry = MandatoryEvaluationStatus::Abstained;
        }
    }
    report.findings.push(MandatoryControlFinding {
        control_id: carrier.clone(),
        priority: MandatoryPriority::Medium,
        severity: AttackPathSeverity::High,
        channel: MandatoryNotificationChannel::TeamsOnly,
        direct_azure_alert_sms: false,
        status: MandatoryEvaluationStatus::Abstained,
        actor: String::from("source-completeness-watchdog"),
        source_ip: String::new(),
        target_resource: format!("telemetry-source/{}", a.source),
        subscription_id: String::new(),
        event_time_ms: now_ms,
        title_en: format!(
            "Source `{}` is incomplete: {}; affected controls abstain this cycle ({})",
            source_text(&a.source).0, abstention_text(&a.reason).0, a.reason
        ),
        title_ko: format!(
            "근거 데이터(`{}`)를 다 확인하지 못했습니다. {}. 관련 관제는 확인될 때까지 판단을 보류합니다 ({}).",
            source_text(&a.source).1, abstention_text(&a.reason).1, a.reason
        ),
        evidence: vec![
            format!("abstain_reason={}", a.reason),
            format!("source={}", a.source),
            format!("affected_controls={}", a.controls.join(",")),
        ],
        governance_proposal_hint: None,
    });
    report.abstained_count = report
        .findings
        .iter()
        .filter(|f| f.status == MandatoryEvaluationStatus::Abstained)
        .count();
    report.unobserved_count = report
        .control_statuses
        .values()
        .filter(|&&s| s == MandatoryEvaluationStatus::Unobserved)
        .count();
}

impl MandatoryMonitoringObserverState {
    /// Configured workspaces plus `azure_log_observer` discovery (PostgreSQL only; cached 15m),
    /// deduplicated case-insensitively and capped at 64.
    pub(crate) async fn effective_workspace_ids(&self) -> Vec<String> {
        let mut out = self.collection.workspace_ids.clone();
        let Some(pg) = self.persistence.pg_config() else {
            return out;
        };
        let now = current_unix_ms();
        let cached = self.discovered_workspaces.read().await.clone();
        let discovered = if cached.0 > 0 && now.saturating_sub(cached.0) < WORKSPACE_DISCOVERY_TTL_MS {
            cached.1
        } else {
            let report =
                crate::azure_log_observer::discover_approved_log_workspaces_with_pg(pg, None).await;
            *self.discovered_workspaces.write().await = (now, report.queryable.clone());
            report.queryable
        };
        merge_workspace_ids(&mut out, discovered.iter().map(String::as_str));
        out
    }

    /// Flattened `workspace -> "source: reason"` (first failing source per workspace).
    pub(crate) async fn workspace_query_failures(&self) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        for (source, failures) in self.workspace_failures.read().await.iter() {
            for (ws, reason) in failures {
                out.entry(ws.clone())
                    .or_insert_with(|| format!("{source}: {reason}"));
            }
        }
        out
    }

    /// One LA query read in place across `workspaces` with per-workspace failure isolation,
    /// failure bookkeeping, and row-cap truncation detection.
    async fn la_multi(
        &self,
        run: &mut LaneRun,
        src: &dyn MandatoryTelemetrySource,
        workspaces: &[String],
        source: &str,
        kql: &str,
        timespan: &str,
    ) -> Option<Vec<Value>> {
        let Some(budget) = run.remaining() else {
            run.errors
                .insert(source.to_string(), String::from("lane_deadline_exceeded"));
            return None;
        };
        let m = match tokio::time::timeout(budget, src.query_log_analytics_multi(workspaces, kql, timespan)).await {
            Err(_) => {
                run.errors
                    .insert(source.to_string(), String::from("source_call_timeout"));
                return None;
            }
            Ok(Err(e)) => {
                run.errors.insert(source.to_string(), sanitize_error(&e));
                return None;
            }
            Ok(Ok(m)) => m,
        };
        let failed: BTreeMap<String, String> = m
            .failed_workspaces
            .iter()
            .map(|(w, r)| (w.clone(), sanitize_error(r)))
            .collect();
        let failed_n = failed.len();
        self.workspace_failures
            .write()
            .await
            .insert(source.to_string(), failed);
        if m.ok_workspaces.is_empty() {
            run.errors.insert(
                source.to_string(),
                format!("all_workspaces_failed: {failed_n} workspace(s)"),
            );
            return None;
        }
        run.ok.insert(source.to_string());
        if failed_n > 0 {
            run.errors.insert(
                format!("{source}_workspaces"),
                format!(
                    "{failed_n} of {} workspace(s) unreadable",
                    failed_n + m.ok_workspaces.len()
                ),
            );
        }
        if m.max_request_rows >= la_query_row_cap(kql) {
            run.truncated.insert(source.to_string());
            let mut lm = self.lane_metrics.write().await;
            lm.la_result_truncated = lm.la_result_truncated.saturating_add(1);
        }
        Some(m.rows)
    }

    /// Reads what arrived in `source` since its last complete read, workspace by workspace. A
    /// workspace that fails keeps its position; the others move on. A result that does not fit is
    /// read again in smaller parts.
    pub(crate) async fn la_window(
        &self,
        run: &mut LaneRun,
        src: &dyn MandatoryTelemetrySource,
        workspaces: &[String],
        source: &str,
        template: &str,
        overlap_ms: i64,
        now_ms: i64,
    ) -> Option<Vec<Value>> {
        let mut groups: BTreeMap<i64, Vec<String>> = BTreeMap::new();
        {
            let positions = self.source_positions.read().await;
            for ws in workspaces {
                let start = positions.start(source, ws, now_ms, overlap_ms);
                if start.gap_too_long {
                    run.incomplete.insert(source.to_string(), ABSTAIN_GAP_TOO_LONG);
                }
                groups.entry(start.since_ms).or_default().push(ws.clone());
            }
        }
        let mut rows = Vec::new();
        let mut failed: BTreeMap<String, String> = BTreeMap::new();
        let mut any_read = false;
        for (since_ms, group) in groups {
            let mut windows = vec![IngestionWindow::open_ended(since_ms, now_ms)];
            let mut read_through = since_ms;
            let mut queries = 0_usize;
            while let Some(window) = windows.pop() {
                let Some(budget) = run.remaining().filter(|_| queries < MAX_WINDOW_QUERIES) else {
                    run.incomplete.insert(source.to_string(), ABSTAIN_CATCHING_UP);
                    windows.push(window);
                    break;
                };
                queries += 1;
                let kql = window.render(template);
                let timespan = window.timespan();
                let answer = tokio::time::timeout(budget, src.query_log_analytics_multi(&group, &kql, &timespan));
                let answer = answer.await.unwrap_or_else(|_| Err(String::from("source_call_timeout")));
                let m = match answer {
                    Ok(m) => m,
                    // Too much for one answer: smaller parts can still succeed.
                    Err(e) if ["source_call_timeout", "la_body_read_error", "la_partial_result"].contains(&e.as_str())
                        && window.until_ms - window.since_ms > SPLIT_AFTER_FAILURE_MS =>
                    {
                        if let Some((older, newer)) = window.halves() {
                            windows.push(newer);
                            windows.push(older);
                        }
                        continue;
                    }
                    Err(e) => {
                        // What was read before the failure stays read.
                        for ws in group.iter().filter(|w| !failed.contains_key(*w)) {
                            run.advances.push((source.to_string(), ws.clone(), read_through));
                        }
                        for ws in &group {
                            failed.entry(ws.clone()).or_insert_with(|| sanitize_error(&e));
                        }
                        break;
                    }
                };
                failed.extend(m.failed_workspaces.iter().map(|(w, r)| (w.clone(), sanitize_error(r))));
                if m.ok_workspaces.is_empty() {
                    break;
                }
                any_read = true;
                if m.max_request_rows >= la_query_row_cap(template) {
                    if let Some((older, newer)) = window.halves() {
                        windows.push(newer);
                        windows.push(older);
                        continue;
                    }
                    run.truncated.insert(source.to_string());
                    let mut lm = self.lane_metrics.write().await;
                    lm.la_result_truncated = lm.la_result_truncated.saturating_add(1);
                }
                rows.extend(m.rows);
                read_through = window.until_ms.min(now_ms);
            }
            for ws in group.iter().filter(|w| !failed.contains_key(*w)) {
                run.advances.push((source.to_string(), ws.clone(), read_through));
            }
        }
        let failed_n = failed.len();
        let first_reason = failed.values().next().cloned();
        self.workspace_failures.write().await.insert(source.to_string(), failed);
        if !any_read {
            let reason = match first_reason {
                Some(r) if workspaces.len() == 1 && r == "source_call_timeout" => r,
                Some(_) => format!("all_workspaces_failed: {failed_n} workspace(s)"),
                None => String::from("lane_deadline_exceeded"),
            };
            run.errors.insert(source.to_string(), reason);
            return None;
        }
        run.ok.insert(source.to_string());
        if failed_n > 0 {
            run.errors.insert(
                format!("{source}_workspaces"),
                format!("{failed_n} of {} workspace(s) unreadable", workspaces.len()),
            );
        }
        if !rows.is_empty() {
            run.advances.push((String::from(ROWS_SEEN), source.to_string(), now_ms));
        }
        Some(rows)
    }

    /// Takes over the read positions of a finished cycle. While alerts are not saved the positions
    /// stay in memory only, so a restart reads the same evidence again.
    async fn commit_positions(&self, run: &mut LaneRun, now_ms: i64) {
        let snapshot = {
            let mut positions = self.source_positions.write().await;
            for (source, key, at) in run.advances.drain(..) {
                positions.advance(&source, &key, at);
            }
            positions.forget_unused(now_ms);
            positions.clone()
        };
        if self.alerts_are_safe().await {
            if let Ok(blob) = fdai_http_runtime::serde_json::to_value(&snapshot) {
                self.save_blob(SOURCE_POSITIONS_BLOB_KEY, &blob, now_ms).await;
            }
        }
    }

    /// Kinds whose table had rows within a day, for a cycle in which the tables cannot be counted.
    async fn identity_kinds_in_log_analytics(&self, now_ms: i64) -> BTreeSet<IdentityRecordKind> {
        let positions = self.source_positions.read().await;
        let recent = |k: &IdentityRecordKind| positions.read_through(ROWS_SEEN, k.table()).is_some_and(|at| now_ms - at <= DAY_MS);
        IdentityRecordKind::ALL.into_iter().filter(recent).collect()
    }

    /// Controls of the log sources that were read completely and are known to deliver rows. A
    /// source that answers with nothing and never delivered anything is not connected.
    async fn observed_log_controls(&self, run: &LaneRun, tables: &[TelemetryTableHealth], identity: &IdentitySourceStatus, paths: &[EgressPath], now_ms: i64) -> BTreeSet<String> {
        let positions = self.source_positions.read().await;
        let delivers = |source: &str, names: &[&str]| {
            run.ok.contains(source)
                && run.gap_of(source).is_none()
                && (run.advances.iter().any(|(s, k, _)| s == ROWS_SEEN && k == source)
                    || positions.read_through(ROWS_SEEN, source).is_some_and(|at| now_ms.saturating_sub(at) <= DAY_MS)
                    || tables.iter().any(|t| t.row_count_24h > 0 && names.iter().any(|n| t.table_name.eq_ignore_ascii_case(n))))
        };
        // A kind counts as watched when its own source answered completely.
        let watched = |kind: IdentityRecordKind, la: &str, graph: &str| match identity.source_of(kind) {
            IdentityRecordSource::LogAnalytics => run.ok.contains(la) && run.gap_of(la).is_none(),
            IdentityRecordSource::None => false,
            _ => run.gap_of(graph).is_none(),
        };
        let signins = watched(IdentityRecordKind::Interactive, "la_signin_15m", GRAPH_INTERACTIVE)
            && watched(IdentityRecordKind::Automatic, "la_signin_15m", GRAPH_AUTOMATIC);
        let audit = watched(IdentityRecordKind::DirectoryChange, "la_audit_15m", GRAPH_DIRECTORY);
        let sp = watched(IdentityRecordKind::ServicePrincipal, "la_sp_signin_15m", GRAPH_SERVICE_PRINCIPAL)
            && watched(IdentityRecordKind::ManagedIdentity, "la_sp_signin_15m", GRAPH_MANAGED_IDENTITY);
        [
            ("fdai.mon.ex-01", signins && run.gap_of("la_risk_events_15m").is_none()),
            ("fdai.mon.ex-02", signins && audit),
            // One recorded network says nothing about the next one.
            (
                "fdai.mon.ex-04",
                if paths.is_empty() {
                    delivers("la_egress_15m", &["AZFWApplicationRule", "AZFWNetworkRule", "NTANetAnalytics"])
                } else {
                    paths.iter().all(|p| p.watch == EgressWatch::Watched)
                },
            ),
            ("fdai.mon.ex-07", audit),
            ("fdai.mon.ex-08", sp),
            ("fdai.mon.ex-09", delivers("la_keyvault_15m", &["AZKVAuditLogs"])),
            ("fdai.mon.ex-10", run.ok.contains(SOURCE_AI_METRICS) && run.gap_of(SOURCE_AI_METRICS).is_none()),
            ("fdai.mon.ex-13", audit),
            ("fdai.mon.ex-14", audit),
            ("fdai.mon.ex-15", audit),
        ]
        .into_iter()
        .filter(|(_, observed)| *observed)
        .map(|(id, _)| String::from(id))
        .collect()
    }

    /// Whether request logs of AI accounts reached Log Analytics during the last day.
    async fn delivers_ai_request_logs(&self, run: &LaneRun, now_ms: i64) -> bool {
        run.advances.iter().any(|(s, k, _)| s == ROWS_SEEN && k == "la_aoai_15m")
            || self
                .source_positions
                .read()
                .await
                .read_through(ROWS_SEEN, "la_aoai_15m")
                .is_some_and(|at| now_ms.saturating_sub(at) <= DAY_MS)
    }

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

    /// Traffic before an app was stopped is not traffic of a stopped app, so the time counts.
    async fn note_stopped_apps(&self, inventory: &[AppInventoryEntry], now_ms: i64) {
        let key = |app: &AppInventoryEntry| app.resource_id.trim_end_matches('/').to_ascii_lowercase();
        let stopped: BTreeSet<String> = inventory.iter().filter(|a| a.is_stopped).map(key).collect();
        let changed = {
            let mut since = self.stopped_since.write().await;
            let before = since.clone();
            since.retain(|app, _| stopped.contains(app));
            for app in stopped {
                since.entry(app).or_insert(now_ms);
            }
            (*since != before).then(|| since.clone())
        };
        if let Some(blob) = changed.and_then(|s| fdai_http_runtime::serde_json::to_value(s).ok()) {
            self.save_blob(STOPPED_SINCE_BLOB_KEY, &blob, now_ms).await;
        }
    }

    async fn ensure_app_inventory(&self, src: &dyn MandatoryTelemetrySource, run: &mut LaneRun) -> Vec<AppInventoryEntry> {
        let cached = self.app_inventory.read().await.clone();
        if !cached.is_empty() {
            return cached;
        }
        let subs = self.monitored_subscriptions(current_unix_ms()).await;
        if subs.is_empty() {
            run.need("subscriptions");
            return Vec::new();
        }
        if let Some(rows) = run
            .call("arg_app_inventory", src.query_resource_graph(&subs, ARG_WEB_SITES_HOSTS_KQL))
            .await
        {
            let inv = build_app_inventory(&rows);
            self.note_stopped_apps(&inv, current_unix_ms()).await;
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
            LANE_BASELINE => {
                let report = self.run_baseline_lane_with(src.as_ref(), now).await;
                self.watch_log_volume(src.as_ref(), now).await;
                report
            }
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
        let subs = self.monitored_subscriptions(current_unix_ms()).await;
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
                let inventory = build_app_inventory(site_rows);
                self.note_stopped_apps(&inventory, now_ms).await;
                *self.app_inventory.write().await = inventory;
            }
            // G12: ARG may not index `microsoft.sql/servers/firewallrules`; bounded ARM fallback.
            let mut sql_fallback: Option<Vec<Value>> = Some(Vec::new());
            if let Some(nsg_rows) = nsg.as_ref() {
                if arg_missing_sql_firewall_rules(nsg_rows) {
                    match run.call("arg_sql_servers", src.query_resource_graph(&subs, ARG_SQL_SERVERS_KQL)).await {
                        Some(servers) => {
                            let mut ids: Vec<String> = servers
                                .iter()
                                .map(|r| super::collectors::s(r, "id"))
                                .filter(|s| !s.is_empty())
                                .collect();
                            // Always the same servers, otherwise their rules would look new or gone.
                            ids.sort();
                            if ids.len() > self.collection.max_sql_fw_fallback_servers {
                                run.incomplete.insert(String::from("arm_sql_firewall_rules"), ABSTAIN_COLLECTION_LIMIT);
                                ids.truncate(self.collection.max_sql_fw_fallback_servers);
                            }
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

        let direct = self.read_direct_activity(src, &mut run, now_ms).await;
        let activity_log_observed = direct.all_complete();
        let mut activity_rows = direct.rows;
        let mut app_deployments = Vec::new();
        let workspaces = self.effective_workspace_ids().await;
        if workspaces.is_empty() {
            run.need("workspace_id");
        } else {
            if let Some(rows) = self
                .la_window(&mut run, src, &workspaces, LA_SOURCE_ACTIVITY, LA_AZURE_ACTIVITY_10M_KQL, INGESTION_OVERLAP_MS, now_ms)
                .await
            {
                activity_rows.extend(rows);
            }
            if activity_log_observed {
                // The cap only cost rows that the complete direct read already has.
                run.truncated.remove(LA_SOURCE_ACTIVITY);
            }
            if let Some(rows) = self
                .la_window(&mut run, src, &workspaces, "la_app_service_audit_10m", LA_APP_SERVICE_AUDIT_10M_KQL, INGESTION_OVERLAP_MS, now_ms)
                .await
            {
                app_deployments = map_app_service_audit_rows(&rows, now_ms);
                app_deployments.sort_by_key(|d| d.timestamp_ms);
                app_deployments.dedup();
            }
        }

        // One event can arrive from ARM and from several workspaces: dedupe before mapping.
        let (activity_rows, dropped) = dedupe_activity_rows(activity_rows);
        if dropped > 0 {
            let mut m = self.lane_metrics.write().await;
            m.duplicate_activity_rows_dropped =
                m.duplicate_activity_rows_dropped.saturating_add(dropped as u64);
        }
        let mut arm_events = map_activity_rows_to_arm_events(&activity_rows, now_ms);
        dedupe_arm_events(&mut arm_events);
        self.read_missing_settings(src, &run, &mut arm_events).await;
        self.read_creation_times(src, &run, &mut arm_events).await;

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
            activity_log_observed,
            // Which subscriptions are covered decides about the Activity Log, not one failed copy of it.
            lane_abstentions: run
                .lane_abstentions()
                .into_iter()
                .filter(|a| a.source != LA_SOURCE_ACTIVITY || !self.collection.activity_log_direct || run.truncated.contains(LA_SOURCE_ACTIVITY))
                .collect(),
            ..MandatoryEvaluationRequest::default()
        };
        let report = if run.ok.is_empty() {
            None
        } else {
            Some(self.evaluate_cycle(req).await)
        };
        self.observe_learned(now_ms, |l| l.observe_cycle(now_ms, &learned_events, &[], &[], &[]))
            .await;
        self.commit_positions(&mut run, now_ms).await;
        self.record_lane_status(LANE_FAST, &run, report.as_ref(), None).await;
        report
    }

    /// Reads the Activity Log of every monitored subscription from ARM, so detection does not
    /// depend on a diagnostic setting that routes the log to a workspace.
    async fn read_direct_activity(
        &self,
        src: &dyn MandatoryTelemetrySource,
        run: &mut LaneRun,
        now_ms: i64,
    ) -> DirectActivityRead {
        if !self.collection.activity_log_direct {
            return DirectActivityRead::default();
        }
        let scopes = self.monitored_scopes(current_unix_ms()).await;
        if scopes.is_empty() {
            return DirectActivityRead::default();
        }
        // Half of what is left, so the workspace queries after this always get a turn.
        let deadline = Instant::now() + run.remaining().unwrap_or_default() / 2;
        let since: BTreeMap<String, i64> = {
            let positions = self.source_positions.read().await;
            scopes
                .iter()
                .map(|t| {
                    let start = positions.start(SOURCE_ACTIVITY_LOG_DIRECT, &t.subscription_id, now_ms, DIRECT_OVERLAP_MS);
                    if start.gap_too_long {
                        run.incomplete.insert(String::from(SOURCE_ACTIVITY_LOG_DIRECT), ABSTAIN_GAP_TOO_LONG);
                    }
                    (t.subscription_id.trim().to_ascii_lowercase(), start.since_ms)
                })
                .collect()
        };
        let read = read_activity_log_direct(src, &scopes, &since, now_ms, run.per_call, deadline).await;
        for (sub, at) in &read.read_through {
            run.advances.push((String::from(SOURCE_ACTIVITY_LOG_DIRECT), sub.clone(), *at));
        }
        if let Some(e) = read.first_error() {
            run.errors.insert(String::from(SOURCE_ACTIVITY_LOG_DIRECT), e);
        }
        if read.complete_count() > 0 {
            run.ok.insert(String::from(SOURCE_ACTIVITY_LOG_DIRECT));
        }
        self.remember_as_judged(&map_activity_rows_to_arm_events(&read.repeats, now_ms)).await;
        self.record_direct_read(&read, now_ms).await;
        read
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
        let subs = self.monitored_subscriptions(current_unix_ms()).await;
        let workspaces = self.effective_workspace_ids().await;
        // Metrics of a quarter are complete a few minutes after it ended.
        let (win_start, win_end) = last_complete_quarter_window(now_ms - METRIC_SETTLE_MS);

        let mut req = MandatoryEvaluationRequest {
            now_ms: Some(now_ms),
            ..MandatoryEvaluationRequest::default()
        };
        let mut aoai_usage = Vec::new();
        let mut signins = Vec::new();
        let mut identity_tables: BTreeSet<IdentityRecordKind> = BTreeSet::new();
        if workspaces.is_empty() {
            run.need("workspace_id");
        } else {
            let ws = workspaces.as_slice();
            // First, because it tells which kinds of Entra records this workspace has at all.
            let required = &self.config.policy.required_telemetry_tables;
            let mut tables = required.clone();
            tables.extend(IdentityRecordKind::ALL.iter().map(|k| String::from(k.table())).filter(|t| !required.iter().any(|r| r.eq_ignore_ascii_case(t))));
            if let Some(kql) = build_table_health_24h_kql(&tables) {
                if let Some(rows) = self.la_multi(&mut run, src, ws, "la_table_health_24h", &kql, "P1D").await {
                    let kinds = IdentityRecordKind::ALL.map(|k| String::from(k.table()));
                    for (kind, t) in IdentityRecordKind::ALL.into_iter().zip(map_table_health_rows(&kinds, &rows)) {
                        if t.row_count_24h > 0 {
                            identity_tables.insert(kind);
                            run.advances.push((String::from(ROWS_SEEN), t.table_name, now_ms));
                        }
                    }
                    let mut health = map_table_health_rows(required, &rows);
                    // A workspace that did not answer may hold the rows that are missing here.
                    if run.errors.contains_key("la_table_health_24h_workspaces") {
                        identity_tables.extend(self.identity_kinds_in_log_analytics(now_ms).await);
                        let before = self.last_table_health.read().await.clone();
                        health.retain_mut(|t| {
                            if t.row_count_24h > 0 {
                                return true;
                            }
                            let known = before.iter().find(|b| b.table_name.eq_ignore_ascii_case(&t.table_name));
                            t.row_count_24h = known.map_or(0, |b| b.row_count_24h);
                            known.is_some()
                        });
                    }
                    self.table_health_measured.store(true, std::sync::atomic::Ordering::Relaxed);
                    req.telemetry_table_health = health;
                } else {
                    identity_tables = self.identity_kinds_in_log_analytics(now_ms).await;
                }
            }
            if let Some(rows) = self.la_window(&mut run, src, ws, "la_signin_15m", LA_SIGNIN_15M_KQL, SIGNIN_OVERLAP_MS, now_ms).await {
                let mut ids = self.account_ids.write().await;
                for r in &rows {
                    ids.learn(r["UserPrincipalName"].as_str().unwrap_or(""), r["UserId"].as_str().unwrap_or(""));
                }
                drop(ids);
                signins = map_signin_rows(&rows, now_ms);
            }
            if let Some(rows) = self.la_window(&mut run, src, ws, "la_risk_events_15m", LA_RISK_EVENTS_15M_KQL, INGESTION_OVERLAP_MS, now_ms).await {
                req.entra_risk_events = map_risk_event_rows(&rows, now_ms);
            }
            if let Some(rows) = self.la_window(&mut run, src, ws, "la_sp_signin_15m", LA_SP_SIGNIN_15M_KQL, INGESTION_OVERLAP_MS, now_ms).await {
                req.sp_signin_samples = map_sp_signin_rows(&rows, now_ms);
            }
            if let Some(rows) = self.la_window(&mut run, src, ws, "la_audit_15m", LA_AUDIT_15M_KQL, INGESTION_OVERLAP_MS, now_ms).await {
                let (ca, sp) = map_audit_rows(&rows, now_ms);
                req.entra_ca_policy_events = ca;
                req.sp_audit_events = sp;
                req.entra_directory_events = map_directory_audit_rows(&rows, now_ms);
            }
            if let Some(rows) = self.la_window(&mut run, src, ws, "la_keyvault_15m", LA_KEYVAULT_15M_KQL, INGESTION_OVERLAP_MS, now_ms).await {
                req.kv_access_samples = map_keyvault_rows(&rows, now_ms);
            }
            if let Some(rows) = self.la_window(&mut run, src, ws, "la_aoai_15m", LA_AOAI_15M_KQL, INGESTION_OVERLAP_MS, now_ms).await {
                let (usage, per_caller) = map_aoai_rows(&rows, now_ms);
                aoai_usage = usage;
                req.aoai_usage_samples = per_caller;
            }
            if let Some(rows) = self.la_window(&mut run, src, ws, "la_egress_15m", LA_EGRESS_15M_KQL, INGESTION_OVERLAP_MS, now_ms).await {
                req.egress_flow_samples = map_egress_rows(&rows, now_ms);
            }
        }
        let mut ways_out = self.read_ways_out(src, &mut run, &subs).await;
        req.egress_evidence = self
            .read_egress_evidence(src, &mut run, (&subs, &workspaces), ways_out.as_mut(), &mut req.egress_flow_samples, now_ms)
            .await;
        let egress_paths = match &mut ways_out {
            Some(reading) => self.judge_ways_out(&run, reading, now_ms).await,
            None => Vec::new(),
        };
        let watched = egress_paths.iter().filter(|p| p.watch == EgressWatch::Watched).count();
        if watched > 0 && watched < egress_paths.len() {
            run.incomplete.insert(String::from(SOURCE_PATHS), ABSTAIN_PATHS_UNWATCHED);
        } else if ways_out.as_ref().is_some_and(|r| r.has_unread_logs()) {
            // Flow logs may still show the traffic, but not the threats that this firewall found.
            run.incomplete.insert(String::from(SOURCE_PATHS), ABSTAIN_FIREWALL_UNREAD);
        }

        let graph = self.read_identity_from_graph(&mut run, src, &identity_tables, now_ms).await;
        signins.extend(graph.signins);
        let mut signin_groups = group_signins(dedupe_signins(signins));
        req.entra_signins = signin_groups.pop().unwrap_or_default();
        req.entra_risk_events.extend(graph.risk_events);
        req.sp_signin_samples.extend(graph.sp_signins);
        if !graph.directory_rows.is_empty() {
            let (ca, sp) = map_audit_rows(&graph.directory_rows, now_ms);
            req.entra_ca_policy_events.extend(ca);
            req.sp_audit_events.extend(sp);
            req.entra_directory_events.extend(map_directory_audit_rows(&graph.directory_rows, now_ms));
        }
        use IdentityRecordKind as Kind;
        for (la_source, kinds) in [
            ("la_signin_15m", &[Kind::Interactive, Kind::Automatic][..]),
            ("la_risk_events_15m", &[Kind::RiskEvent]),
            ("la_sp_signin_15m", &[Kind::ServicePrincipal, Kind::ManagedIdentity]),
            ("la_audit_15m", &[Kind::DirectoryChange]),
        ] {
            if kinds.iter().all(|k| graph.status.from_graph(*k)) {
                run.replaced.insert(String::from(la_source));
            }
        }
        let any_identity = Kind::ALL.iter().any(|k| graph.status.from_graph(*k));
        *self.identity_sources.write().await = graph.status.clone();
        req.identity_sources = graph.status;

        // App Service / slot metrics (pq-01): every complete quarter since the last one judged.
        let mut inventory = self.ensure_app_inventory(src, &mut run).await;
        inventory.sort_by(|a, b| a.resource_id.cmp(&b.resource_id));
        if inventory.len() > self.collection.max_metric_apps {
            run.incomplete.insert(String::from(SOURCE_APP_METRICS), ABSTAIN_COLLECTION_LIMIT);
            inventory.truncate(self.collection.max_metric_apps);
        }
        if !inventory.is_empty() {
            req.app_traffic_samples = self.read_app_traffic(src, &mut run, &workspaces, inventory, (win_start, win_end), now_ms).await;
        }

        // Language model use of every account, with or without request logs.
        let usage = self.read_ai_usage(src, &mut run, &subs, aoai_usage, win_end).await;
        let has_accounts = !usage.is_empty() || !req.aoai_usage_samples.is_empty();
        req.aoai_usage_samples.extend(usage);
        if has_accounts && run.gap_of("la_aoai_15m").is_none() && !self.delivers_ai_request_logs(&run, now_ms).await {
            run.incomplete.insert(String::from("la_aoai_15m"), ABSTAIN_NO_REQUEST_LOGS);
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

        req.lane_abstentions = run.lane_abstentions();
        if !workspaces.is_empty() || any_identity {
            req.observed_controls =
                Some(self.observed_log_controls(&run, &req.telemetry_table_health, &req.identity_sources, &egress_paths, now_ms).await);
        }
        let sp = req.sp_signin_samples.clone();
        let kv = req.kv_access_samples.clone();
        let aoai = req.aoai_usage_samples.clone();
        for entra_signins in signin_groups {
            let earlier = MandatoryEvaluationRequest {
                now_ms: Some(now_ms),
                entra_signins,
                observed_controls: Some(BTreeSet::new()),
                ..MandatoryEvaluationRequest::default()
            };
            self.evaluate_cycle(earlier).await;
        }
        let report = if run.ok.is_empty() {
            None
        } else {
            Some(self.evaluate_cycle(req).await)
        };
        self.observe_learned(now_ms, |l| l.observe_cycle(now_ms, &[], &sp, &kv, &aoai)).await;
        self.persist_dirty_baselines(now_ms).await;
        if let (Some(reading), Some(_)) = (&ways_out, &report) {
            // Until its alert is saved, a changed way out must look changed again.
            if self.alerts_are_safe().await {
                self.commit_ways_out(reading, egress_paths, now_ms).await;
            }
        }
        self.commit_positions(&mut run, now_ms).await;
        self.record_lane_status(LANE_BASELINE, &run, report.as_ref(), None).await;
        report
    }

    /// Traffic of every app for each complete quarter since the last judged one. An app whose metrics
    /// cannot be read keeps its position, so the missing quarters are judged later.
    async fn read_app_traffic(
        &self,
        src: &dyn MandatoryTelemetrySource,
        run: &mut LaneRun,
        workspaces: &[String],
        apps: Vec<AppInventoryEntry>,
        (win_start, win_end): (i64, i64),
        now_ms: i64,
    ) -> Vec<AppServiceTrafficSample> {
        let earliest = win_end - MAX_METRIC_CATCH_UP_MS;
        let starts: Vec<(AppInventoryEntry, i64)> = {
            let positions = self.source_positions.read().await;
            apps.into_iter()
                .map(|app| {
                    let start = positions.read_through(SOURCE_APP_METRICS, &app.resource_id).unwrap_or(win_start);
                    if start < earliest {
                        run.incomplete.insert(String::from(SOURCE_APP_METRICS), ABSTAIN_GAP_TOO_LONG);
                    }
                    (app, start.max(earliest))
                })
                .filter(|(_, start)| *start < win_end)
                .collect()
        };
        let Some(oldest) = starts.iter().map(|(_, start)| *start).min() else {
            // This quarter was judged already.
            run.ok.insert(String::from(SOURCE_APP_METRICS));
            return Vec::new();
        };
        let mut http_counts = BTreeMap::new();
        if !workspaces.is_empty() {
            let kql = LA_APPSVC_HTTP_15M_KQL.replace("__BINS__", &format!("datetime({})", format_iso_utc(oldest)));
            let timespan = format!("{}/{}", format_iso_utc(oldest), format_iso_utc(now_ms));
            if let Some(rows) = self.la_multi(run, src, workspaces, "la_appsvc_http_15m", &kql, &timespan).await {
                http_counts = map_http_log_counts(&rows, win_start);
            }
        }
        let per_call = run.per_call;
        let results: Vec<(AppInventoryEntry, i64, Result<Value, String>, Option<Result<Value, String>>)> = stream::iter(starts)
            .map(|(app, start)| async move {
                let (names_a, names_b) = app_metric_names(&app);
                let a = build_metrics_path(&app.resource_id, names_a, start, win_end);
                let ra = bounded(per_call, src.arm_get(&a)).await;
                let rb = match names_b {
                    Some(nb) => {
                        let b = build_metrics_path(&app.resource_id, nb, start, win_end);
                        let mut answer = bounded(per_call, src.arm_get(&b)).await;
                        if let Some(left) = answer.as_ref().err().and_then(|e| metric_names_without_refused(nb, e)) {
                            let b = build_metrics_path(&app.resource_id, &left, start, win_end);
                            answer = bounded(per_call, src.arm_get(&b)).await;
                        }
                        Some(answer)
                    }
                    None => None,
                };
                (app, start, ra, rb)
            })
            .buffer_unordered(METRICS_CONCURRENCY)
            .collect()
            .await;
        let stopped_since = self.stopped_since.read().await.clone();
        let mut store = self.baselines.write().await;
        let mut samples = Vec::new();
        for (app, start, ra, rb) in results {
            let series_a = match ra {
                Ok(v) => parse_metric_series(&v, win_start),
                Err(e) => {
                    run.errors.insert(String::from(SOURCE_APP_METRICS), sanitize_error(&e));
                    continue;
                }
            };
            run.ok.insert(String::from(SOURCE_APP_METRICS));
            let (series_b, fold_b) = match rb {
                Some(Ok(v)) => (parse_metric_series(&v, win_start), true),
                Some(Err(e)) => {
                    run.errors.insert(String::from(SOURCE_APP_METRICS), sanitize_error(&e));
                    (MetricSeries::new(), false)
                }
                None => (MetricSeries::new(), false),
            };
            let key = app.resource_id.trim_end_matches('/').to_ascii_lowercase();
            let nothing = BTreeMap::new();
            let mut at = start;
            while at < win_end {
                let ma = series_a.get(&at).unwrap_or(&nothing);
                let mb = series_b.get(&at).unwrap_or(&nothing);
                let mut sample = AppServiceTrafficSample {
                    resource_id: app.resource_id.clone(),
                    subscription_id: app.subscription_id.clone(),
                    is_slot_or_staging: app.is_slot,
                    is_stopped: app.is_stopped && stopped_since.get(&key).is_some_and(|since| *since <= at),
                    timestamp_ms: at,
                    requests_count: app_requests_from_metrics(&app, ma),
                    http_log_count: http_counts.get(&(key.clone(), at)).copied().unwrap_or(0),
                    bytes_sent: ma.get("BytesSent").copied().unwrap_or(0.0).round() as u64,
                    cpu_time_ms: (mb.get("CpuTime").copied().unwrap_or(0.0) * 1_000.0).round() as u64,
                    app_connections: mb.get("AppConnections").copied().unwrap_or(0.0).round() as u64,
                    ..AppServiceTrafficSample::default()
                };
                store.apply_and_fold_traffic(&mut sample, fold_b);
                samples.push(sample);
                at += QUARTER_HOUR_MS;
            }
            if fold_b || app.is_flex_consumption {
                run.advances.push((String::from(SOURCE_APP_METRICS), app.resource_id.clone(), win_end));
            }
        }
        samples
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
        let subs = self.monitored_subscriptions(current_unix_ms()).await;
        if subs.is_empty() {
            run.need("subscriptions");
            self.record_lane_status(LANE_WEEKLY, &run, None, None).await;
            return None;
        }
        // Per-subscription Activity Log workspace coverage (read in place; stored + alerted on change).
        let coverage = self.run_activity_log_coverage(src, &mut run, &subs, now_ms).await;
        let Some(site_rows) = run.call("arg_sites", src.query_resource_graph(&subs, ARG_WEB_SITES_AND_SLOTS_KQL)).await else {
            self.record_lane_status(LANE_WEEKLY, &run, None, None).await;
            return None;
        };
        let scm_map = run
            .call("arg_basic_auth", src.query_resource_graph(&subs, ARG_BASIC_AUTH_POLICIES_KQL))
            .await
            .map(|rows| extract_basic_auth_map_from_arg_rows(&rows).0)
            .unwrap_or_default();

        let mut apps: Vec<Value> =
            site_rows.iter().filter(|r| !super::collectors::s(r, "id").is_empty()).cloned().collect();
        if apps.len() > self.collection.max_weekly_apps {
            run.incomplete.insert(String::from("arm_appsettings_list"), ABSTAIN_COLLECTION_LIMIT);
            apps.truncate(self.collection.max_weekly_apps);
        }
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
            activity_log_coverage: coverage,
            lane_abstentions: run.lane_abstentions(),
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
        let mut apps = inventory;
        apps.sort_by(|a, b| a.resource_id.cmp(&b.resource_id));
        let unread_apps = apps.split_off(apps.len().min(self.collection.max_kudu_apps));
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
        let mut known_now = Vec::new();
        for app in unread_apps {
            abstained.push(kudu_abstained_finding(&app, now_ms, ABSTAIN_COLLECTION_LIMIT));
        }
        for (app, outcome) in outcomes {
            match outcome {
                Ok((snap, known)) => {
                    let key = app.resource_id.trim_end_matches('/').to_ascii_lowercase();
                    known_now.push((key, known));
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
            // New files count as known only when the alert about them can no longer be lost.
            let safe = self.alerts_are_safe().await;
            for (key, known) in known_now {
                let blob = fdai_http_runtime::serde_json::to_value(&known).ok().filter(|_| safe);
                if let Some(blob) = blob {
                    self.save_blob(&format!("{KUDU_KNOWN_BLOB_PREFIX}{key}"), &blob, now_ms).await;
                }
                self.kudu_known.write().await.insert(key, known);
            }
            append_abstained_findings(&mut r, abstained);
            self.remember_control_results(&r).await;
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
        let load = |key| self.persistence.load_state_blobs(key, false, now_ms);
        let first = |blobs: Vec<(String, Value)>| blobs.into_iter().next().map(|(_, blob)| blob);
        if let Some(blob) = first(load(DISPATCH_LOG_BLOB_KEY).await?) {
            if let Ok(saved) = fdai_http_runtime::serde_json::from_value(blob) {
                self.dispatch_log.lock().await.hydrate(saved);
            }
        }
        if let Some(blob) = first(load(SOURCE_POSITIONS_BLOB_KEY).await?) {
            if let Ok(saved) = fdai_http_runtime::serde_json::from_value(blob) {
                self.source_positions.write().await.hydrate(saved);
            }
        }
        if let Some(blob) = first(load(SEEN_EVENTS_BLOB_KEY).await?) {
            if let Ok(saved) = fdai_http_runtime::serde_json::from_value::<BTreeMap<String, (i64, bool)>>(blob) {
                let mut seen = self.seen_events.write().await;
                for (key, value) in saved {
                    seen.entry(key).or_insert(value);
                }
            }
        }
        if let Some(blob) = first(load(KNOWN_SETTINGS_BLOB_KEY).await?) {
            if let Ok(saved) = fdai_http_runtime::serde_json::from_value(blob) {
                self.known_settings.write().await.hydrate(saved);
            }
        }
        if let Some(blob) = first(load(STOPPED_SINCE_BLOB_KEY).await?) {
            if let Ok(saved) = fdai_http_runtime::serde_json::from_value::<BTreeMap<String, i64>>(blob) {
                *self.stopped_since.write().await = saved;
            }
        }
        if let Some(blob) = first(load(EGRESS_PATHS_BLOB_KEY).await?) {
            if let Ok(saved) = fdai_http_runtime::serde_json::from_value(blob) {
                *self.egress_state.write().await = saved;
            }
        }
        for (key, blob) in self.persistence.load_state_blobs(KUDU_KNOWN_BLOB_PREFIX, true, now_ms).await? {
            if let Ok(k) = fdai_http_runtime::serde_json::from_value::<KuduKnownArtifacts>(blob) {
                let app = key.trim_start_matches(KUDU_KNOWN_BLOB_PREFIX).to_string();
                self.kudu_known.write().await.entry(app).or_insert(k);
            }
        }
        for (_, blob) in self
            .persistence
            .load_state_blobs(ACTIVITY_LOG_COVERAGE_BLOB_KEY, false, now_ms)
            .await?
        {
            if let Ok(c) = fdai_http_runtime::serde_json::from_value::<CoverageStateBlob>(blob) {
                let mut guard = self.coverage.write().await;
                if guard.report.is_none() {
                    *guard = c;
                }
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
        Ok(())
    }
}

/// Stable digest of the non-covered subscription set (`None` when fully covered).
#[must_use]
pub fn coverage_gap_digest(report: &ActivityLogCoverageReport) -> Option<String> {
    let mut lines: Vec<String> = report
        .non_covered()
        .map(|s| {
            format!(
                "{}|{}|{}",
                s.subscription_id.trim().to_ascii_lowercase(),
                s.state.as_str(),
                s.detail
            )
        })
        .collect();
    if lines.is_empty() {
        return None;
    }
    lines.sort();
    lines.dedup();
    let hash = fdai_http_runtime::ring::digest::digest(
        &fdai_http_runtime::ring::digest::SHA256,
        lines.join("\n").as_bytes(),
    );
    let mut hex = String::with_capacity(64);
    for b in hash.as_ref() {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{b:02x}");
    }
    Some(hex)
}

impl MandatoryMonitoringObserverState {
    /// Weekly coverage check: workspace readability probe + ARG workspace map + bounded ARM
    /// diagnostic-settings reads, classified per subscription (`covered` / `unreadable` /
    /// `unrouted`). Stores, persists, and alerts (Console-only) when the non-covered set changes.
    pub(crate) async fn run_activity_log_coverage(
        &self,
        src: &dyn MandatoryTelemetrySource,
        run: &mut LaneRun,
        subs: &[String],
        now_ms: i64,
    ) -> Option<ActivityLogCoverageReport> {
        let workspaces = self.effective_workspace_ids().await;
        let configured: BTreeSet<String> = workspaces.iter().map(|w| w.to_ascii_lowercase()).collect();
        let mut readable: BTreeSet<String> = BTreeSet::new();
        if workspaces.is_empty() {
            run.need("workspace_id");
        } else if self
            .la_multi(run, src, &workspaces, LA_SOURCE_ACTIVITY_PROBE, LA_AZURE_ACTIVITY_PROBE_KQL, "PT1H")
            .await
            .is_some()
        {
            let failed: BTreeSet<String> = self
                .workspace_failures
                .read()
                .await
                .get(LA_SOURCE_ACTIVITY_PROBE)
                .map(|f| f.keys().map(|w| w.to_ascii_lowercase()).collect())
                .unwrap_or_default();
            readable = configured.difference(&failed).cloned().collect();
        }
        let customer_ids = run
            .call(
                "arg_log_analytics_workspaces",
                src.query_resource_graph(subs, ARG_LOG_ANALYTICS_WORKSPACES_KQL),
            )
            .await
            .map(|rows| workspace_customer_id_map(&rows))
            .unwrap_or_default();

        let per_call = run.per_call;
        let deadline = run.deadline;
        let targets: Vec<String> = subs.iter().take(MAX_COVERAGE_SUBSCRIPTIONS).cloned().collect();
        let results: Vec<(String, Result<Value, String>)> = stream::iter(targets)
            .map(|sub| async move {
                if Instant::now() >= deadline {
                    return (sub, Err(String::from("lane_deadline_exceeded")));
                }
                let r = match subscription_diagnostic_settings_path(&sub) {
                    Some(path) => bounded(per_call, src.arm_get(&path)).await,
                    None => Err(String::from("invalid_subscription_id")),
                };
                (sub, r)
            })
            .buffered(COVERAGE_ARM_CONCURRENCY)
            .collect()
            .await;
        let mut entries = Vec::with_capacity(results.len());
        let mut diag_errors = 0_usize;
        for (sub, r) in results {
            if let Err(e) = &r {
                diag_errors += 1;
                run.errors
                    .insert(String::from("arm_diagnostic_settings"), sanitize_error(e));
            }
            let diag = r.as_ref().map_err(String::as_str);
            entries.push(classify_activity_log_coverage(&sub, diag, &customer_ids, &configured, &readable));
        }
        if diag_errors < entries.len() {
            run.ok.insert(String::from("arm_diagnostic_settings"));
        }
        let report = ActivityLogCoverageReport {
            evaluated_at_ms: now_ms,
            subscriptions: entries,
        };
        self.store_activity_log_coverage(report.clone(), now_ms).await;
        Some(report)
    }

    /// Stores + persists the coverage snapshot; dispatches ONE Console-only (`Medium`) alert when
    /// the non-covered set changes (idempotent across restarts via the persisted digest).
    pub(crate) async fn store_activity_log_coverage(&self, report: ActivityLogCoverageReport, now_ms: i64) {
        // Store the routing facts as they are, but alert only on what nobody can read: a
        // subscription read directly from ARM is not a gap.
        let gaps = self.effective_coverage(Some(report.clone()), now_ms).await.unwrap_or_else(|| report.clone());
        let digest = coverage_gap_digest(&gaps);
        let previous = self.coverage.read().await.alerted_digest.clone();
        let should_alert = digest.is_some() && digest != previous;
        // The gap counts as reported only when the Console has the alert; otherwise the next check
        // reports it again.
        let alerted_digest = match &digest {
            Some(hex) if should_alert && !self.dispatch_coverage_alert(&gaps, hex).await => previous,
            _ => digest.clone(),
        };
        let blob = CoverageStateBlob { report: Some(report), alerted_digest };
        *self.coverage.write().await = blob.clone();
        if let Ok(v) = fdai_http_runtime::serde_json::to_value(&blob) {
            self.save_blob(ACTIVITY_LOG_COVERAGE_BLOB_KEY, &v, now_ms).await;
        }
    }

    async fn dispatch_coverage_alert(&self, report: &ActivityLogCoverageReport, digest_hex: &str) -> bool {
        use crate::operational_alert_dispatcher::{dispatch_security_alert, AlertSeverity, OperationalAlertEvent};
        let unreadable = report.count(ActivityLogCoverageState::Unreadable);
        let unrouted = report.count(ActivityLogCoverageState::Unrouted);
        let subs: Vec<&str> = report
            .non_covered()
            .take(10)
            .map(|s| s.subscription_id.as_str())
            .collect();
        let event = OperationalAlertEvent {
            source: String::from("mandatory_monitoring_observer"),
            alert_kind: String::from("fdai.mon.activity_log_coverage_gap"),
            // Medium = Console only (never paged / webhooked): a coverage gap is an
            // operational configuration issue, not a security violation.
            severity: AlertSeverity::Medium,
            subscription_id: String::new(),
            resource_id: String::from("mandatory-monitoring/activity-log-coverage"),
            title: format!(
                "Activity Log coverage gap: {unreadable} unreadable, {unrouted} unrouted subscription(s)"
            ),
            summary: format!(
                "Activity Log 수집 범위 공백: 읽을 수 없는 작업 영역 {unreadable}개 구독, Log Analytics 미전송 {unrouted}개 구독 [{}]",
                subs.join(", ")
            ),
            recommended_guard: Some(String::from(
                "Grant Log Analytics Reader on the destination workspace and add it to FDAI_MANDATORY_WORKSPACE_IDS, or add a subscription diagnostic setting to an existing central workspace.",
            )),
            evidence_digest: format!("sha256:{digest_hex}"),
            observed_at: fdai_http_runtime::format_utc_rfc3339_now(),
        };
        let mut pg_client = self.persistence.checkout_client().await;
        let stored = dispatch_security_alert(pg_client.as_mut(), event, "").await.is_ok();
        let mut m = self.lane_metrics.write().await;
        m.activity_log_coverage_alerts_emitted = m.activity_log_coverage_alerts_emitted.saturating_add(1);
        stored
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

/// Decodes a persisted ARM ring, oldest event first. Its age does not matter: after a long stop the
/// events before it still belong together with those read next.
#[must_use]
pub fn decode_arm_ring_blob(
    blob: &Value,
) -> Vec<fdai_domain_core::subscription_security_shield::mandatory_monitoring::MandatoryArmEvent> {
    let mut out: Vec<fdai_domain_core::subscription_security_shield::mandatory_monitoring::MandatoryArmEvent> = blob
        .get("events")
        .cloned()
        .and_then(|v| fdai_http_runtime::serde_json::from_value(v).ok())
        .unwrap_or_default();
    out.sort_by_key(|e| e.timestamp_ms);
    out
}
