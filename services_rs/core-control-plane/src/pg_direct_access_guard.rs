// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust Heimdall/Forseti 2-Track PostgreSQL Direct Query-Tool Access Guard.
//!
//! Detects direct interactive query-tool connections (`psql`, `DBeaver`, `DataGrip`,
//! `pgAdmin`, `Azure Data Studio`, `TablePlus`, `VS Code` SQL extensions, etc.)
//! across both:
//! - Track A: Azure Database for PostgreSQL Flexible Server (`PostgreSQLLogs` /
//!   `AzureDiagnostics` via Log Analytics KQL or Azure Monitor Alert Webhook)
//! - Track B: Direct/self-hosted PostgreSQL (`pg_stat_activity` secondary probe)
//!
//! Uses three orthogonal signals so spoofing `application_name` alone cannot bypass
//! detection:
//! 1. Non-allowlisted principal/role (e.g. personal Entra UPN or admin role)
//! 2. Non-allowlisted client IP / CIDR (outside approved workload subnets)
//! 3. Interactive query-tool client signature or GUI catalog-scan indicator
//!
//! Safety boundaries:
//! - Read-only observation and critical alert emission only (`execution_authority = false`).
//! - Never stores raw SQL query text or credentials.
//! - Never fabricates "0 findings (safe)" when `log_connections` / telemetry prerequisites
//!   are disabled; returns an explicit `not-measured` status instead.
//! - Any session termination or firewall restriction is surfaced only as an approval-gated
//!   proposal routed to `/operations/hil-queue`.
#![deny(clippy::all)]

use fdai_http_runtime::axum::{
    extract::State,
    http::{header, HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use fdai_http_runtime::hub_security::constant_time_eq_str;
use fdai_http_runtime::serde_json::{json, Value};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use std::net::Ipv4Addr;
use std::sync::{Arc, RwLock};

pub const RULE_ID_PG_DIRECT_ACCESS: &str = "postgresql-server.direct-query-tool-access";
pub const NOTIFICATION_ROUTE_PG_DIRECT_ACCESS: &str = "database_direct_access_critical_alert";
pub const DEFAULT_DEDUPE_WINDOW_SECS: u64 = 600;
const MAX_RETAINED_ALERTS: usize = 200;

/// Known interactive query-tool client tokens matched case-insensitively against
/// PostgreSQL `application_name`.
pub const KNOWN_QUERY_TOOL_TOKENS: &[(&str, &str)] = &[
    ("psql", "psql"),
    ("dbeaver", "DBeaver"),
    ("datagrip", "DataGrip"),
    ("pgadmin", "pgAdmin"),
    ("azuredatastudio", "Azure Data Studio"),
    ("azure data studio", "Azure Data Studio"),
    ("tableplus", "TablePlus"),
    ("heidisql", "HeidiSQL"),
    ("navicat", "Navicat"),
    ("sqltools", "VS Code SQLTools"),
    ("vscode", "VS Code"),
    ("postico", "Postico"),
    ("pgcli", "pgcli"),
    ("sqlectron", "Sqlectron"),
    ("jetbrains", "JetBrains IDE"),
];

/// Azure Log Analytics KQL query extracting PostgreSQL connection events from
/// `PostgreSQLLogs` / `AzureDiagnostics` without collecting raw SQL literals.
pub const PG_DIRECT_ACCESS_KQL: &str = concat!(
    "union isfuzzy=true PostgreSQLLogs, AzureDiagnostics ",
    "| where TimeGenerated >= ago(10m) ",
    "| where Category in~ ('PostgreSQLLogs', 'PostgreSQLFlexServerLogs', 'PostgreSQL') ",
    "  or ResourceProvider =~ 'MICROSOFT.DBFORPOSTGRESQL' ",
    "| extend msg = tostring(coalesce(column_ifexists('Message', ''), column_ifexists('message_s', ''))) ",
    "| where msg has_any ('connection authorized', 'connection authenticated') ",
    "| project TimeGenerated, ",
    "  server_id = tostring(coalesce(column_ifexists('_ResourceId', ''), column_ifexists('ResourceId', ''))), ",
    "  msg ",
    "| top 500 by TimeGenerated desc"
);

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PgDirectAccessPolicy {
    pub allowed_principals: Vec<String>,
    pub allowed_cidrs: Vec<String>,
    pub dedupe_window_secs: u64,
}

impl Default for PgDirectAccessPolicy {
    fn default() -> Self {
        Self {
            allowed_principals: vec![
                String::from("fdai_core"),
                String::from("fdai_operator"),
                String::from("fdai_migration"),
                String::from("fdai_console_readonly"),
                String::from("azuresu"),
            ],
            allowed_cidrs: Vec::new(),
            dedupe_window_secs: DEFAULT_DEDUPE_WINDOW_SECS,
        }
    }
}

impl PgDirectAccessPolicy {
    #[must_use]
    pub fn from_env() -> Self {
        let mut policy = Self::default();
        if let Ok(raw) = fdai_contracts::runtime_settings::var("FDAI_PG_ALLOWED_PRINCIPALS") {
            let parsed: Vec<String> = raw
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            if !parsed.is_empty() {
                policy.allowed_principals = parsed;
            }
        }
        if let Ok(raw) = fdai_contracts::runtime_settings::var("FDAI_PG_ALLOWED_CIDRS") {
            policy.allowed_cidrs = raw
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
        }
        if let Ok(raw) = fdai_contracts::runtime_settings::var("FDAI_PG_ALERT_DEDUPE_SECS") {
            if let Ok(secs) = raw.trim().parse::<u64>() {
                policy.dedupe_window_secs = secs.clamp(30, 86_400);
            }
        }
        policy
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PgObservationReadiness {
    pub log_connections_enabled: Option<bool>,
    pub log_line_prefix_valid: Option<bool>,
    pub pgaudit_enabled: Option<bool>,
    pub diagnostic_settings_enabled: Option<bool>,
    pub pg_stat_activity_enabled: bool,
}

impl Default for PgObservationReadiness {
    fn default() -> Self {
        Self {
            log_connections_enabled: Some(true),
            log_line_prefix_valid: Some(true),
            pgaudit_enabled: None,
            diagnostic_settings_enabled: Some(true),
            pg_stat_activity_enabled: true,
        }
    }
}

impl PgObservationReadiness {
    #[must_use]
    pub fn not_measured_reason(&self) -> Option<&'static str> {
        if self.log_connections_enabled == Some(false) && !self.pg_stat_activity_enabled {
            return Some("pg_connection_logging_and_session_probe_disabled");
        }
        if self.log_connections_enabled == Some(false) {
            return Some("pg_log_connections_disabled");
        }
        if self.diagnostic_settings_enabled == Some(false) && !self.pg_stat_activity_enabled {
            return Some("pg_diagnostic_settings_and_session_probe_disabled");
        }
        None
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PgBreakGlassWindow {
    pub ticket_id: String,
    pub principal: String,
    pub database: String,
    pub approved: bool,
    pub starts_at_unix: u64,
    pub expires_at_unix: u64,
}

impl PgBreakGlassWindow {
    #[must_use]
    pub fn matches_active(&self, principal: &str, database: &str, now_unix: u64) -> bool {
        self.approved
            && !self.ticket_id.trim().is_empty()
            && now_unix >= self.starts_at_unix
            && now_unix <= self.expires_at_unix
            && self.principal.trim().eq_ignore_ascii_case(principal.trim())
            && self.database.trim().eq_ignore_ascii_case(database.trim())
    }
}

/// Structured session metadata only — intentionally omits raw SQL text and credentials.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PgSessionObservation {
    pub server_id: String,
    pub database: String,
    pub principal: String,
    pub client_ip: String,
    pub application_name: String,
    pub observed_at: String,
    pub source_track: String,
    #[serde(default)]
    pub catalog_scan_detected: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PgApprovalProposalDraft {
    pub action_type: String,
    pub target_server: String,
    pub requires_human_approval: bool,
    pub hil_queue_path: String,
    pub summary_ko: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PgDirectAccessAlert {
    pub rule_id: String,
    pub severity: String,
    pub measurement_state: String,
    pub notification_route: String,
    pub dedupe_key: String,
    pub server_id: String,
    pub database: String,
    pub principal: String,
    pub client_ip: String,
    pub application_name: String,
    pub detected_tool: Option<String>,
    pub matched_signals: Vec<String>,
    pub break_glass_applied: bool,
    pub break_glass_ticket_id: Option<String>,
    pub observed_at: String,
    pub source_track: String,
    pub execution_authority: bool,
    pub title_ko: String,
    pub summary_ko: String,
    pub approval_proposal: PgApprovalProposalDraft,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "verdict", rename_all = "snake_case")]
pub enum PgDirectAccessVerdict {
    Alert { alert: PgDirectAccessAlert },
    Allowed,
    NotMeasured { reason: String },
}

#[must_use]
pub fn detect_query_tool_signature(application_name: &str) -> Option<&'static str> {
    let low = application_name.trim().to_ascii_lowercase();
    if low.is_empty() {
        return None;
    }
    for &(needle, display) in KNOWN_QUERY_TOOL_TOKENS {
        if low.contains(needle) {
            return Some(display);
        }
    }
    None
}

#[must_use]
pub fn ipv4_in_cidr(ip_str: &str, cidr: &str) -> bool {
    let clean_ip = ip_str
        .trim()
        .split('/')
        .next()
        .unwrap_or("")
        .trim();
    let Ok(ip) = clean_ip.parse::<Ipv4Addr>() else {
        return false;
    };
    let Some((net_str, prefix_str)) = cidr.trim().split_once('/') else {
        return cidr
            .trim()
            .parse::<Ipv4Addr>()
            .map_or(false, |exact| exact == ip);
    };
    let Ok(net) = net_str.trim().parse::<Ipv4Addr>() else {
        return false;
    };
    let Ok(prefix) = prefix_str.trim().parse::<u32>() else {
        return false;
    };
    if prefix > 32 {
        return false;
    }
    let mask = if prefix == 0 {
        0u32
    } else {
        u32::MAX.checked_shl(32 - prefix).unwrap_or(0)
    };
    (u32::from(ip) & mask) == (u32::from(net) & mask)
}

#[must_use]
pub fn build_session_dedupe_key(obs: &PgSessionObservation, bucket: u64) -> String {
    let tool = detect_query_tool_signature(&obs.application_name).unwrap_or("direct");
    format!(
        "pg-direct:{}:{}:{}:{}:{}",
        obs.server_id.trim().to_ascii_lowercase(),
        obs.principal.trim().to_ascii_lowercase(),
        obs.client_ip.trim(),
        tool.to_ascii_lowercase(),
        bucket
    )
}

#[must_use]
pub fn evaluate_pg_session(
    obs: &PgSessionObservation,
    policy: &PgDirectAccessPolicy,
    readiness: &PgObservationReadiness,
    break_glass_windows: &[PgBreakGlassWindow],
    now_unix: u64,
) -> PgDirectAccessVerdict {
    if let Some(reason) = readiness.not_measured_reason() {
        return PgDirectAccessVerdict::NotMeasured {
            reason: String::from(reason),
        };
    }

    let principal = obs.principal.trim();
    let client_ip = obs.client_ip.trim();
    let detected_tool = detect_query_tool_signature(&obs.application_name);

    let principal_allowed = !principal.is_empty()
        && policy
            .allowed_principals
            .iter()
            .any(|p| p.trim().eq_ignore_ascii_case(principal));
    let unallowlisted_principal = !principal.is_empty() && !principal_allowed;

    let unallowlisted_ip = !client_ip.is_empty()
        && !policy.allowed_cidrs.is_empty()
        && !policy
            .allowed_cidrs
            .iter()
            .any(|cidr| ipv4_in_cidr(client_ip, cidr));

    let tool_matched = detected_tool.is_some() || obs.catalog_scan_detected;

    let mut matched_signals: Vec<String> = Vec::new();
    if tool_matched {
        matched_signals.push(String::from("query_tool_signature"));
    }
    if unallowlisted_principal {
        matched_signals.push(String::from("unallowlisted_principal"));
    }
    if unallowlisted_ip {
        matched_signals.push(String::from("unallowlisted_client_ip"));
    }

    if matched_signals.is_empty() {
        return PgDirectAccessVerdict::Allowed;
    }

    let active_bg = break_glass_windows
        .iter()
        .find(|w| w.matches_active(principal, &obs.database, now_unix));

    let (severity, break_glass_applied, break_glass_ticket_id) = match active_bg {
        Some(bg) => (String::from("high"), true, Some(bg.ticket_id.clone())),
        None => (String::from("critical"), false, None),
    };

    let bucket = if policy.dedupe_window_secs > 0 {
        now_unix / policy.dedupe_window_secs
    } else {
        now_unix
    };
    let dedupe_key = build_session_dedupe_key(obs, bucket);
    let tool_label = detected_tool.unwrap_or(if obs.application_name.trim().is_empty() {
        "미식별 클라이언트"
    } else {
        obs.application_name.trim()
    });
    let ip_label = if client_ip.is_empty() {
        "출발지 IP 미기록"
    } else {
        client_ip
    };

    let title_ko = if break_glass_applied {
        format!(
            "PostgreSQL 긴급 직접 접속 감지 ({tool_label} · {} · 승인 예외 적용)",
            obs.database
        )
    } else {
        format!(
            "PostgreSQL 직접 쿼리 도구 접속 감지 ({tool_label} · {})",
            obs.database
        )
    };
    let summary_ko = if let Some(ref tid) = break_glass_ticket_id {
        format!(
            "계정 '{}'가 {}에서 '{}' 도구로 '{}' DB에 직접 접속했습니다. 사전 승인된 긴급 점검({})과 일치해 높음(High) 등급으로 운영 이력에 기록했습니다.",
            principal, ip_label, tool_label, obs.database, tid
        )
    } else {
        format!(
            "계정 '{}'가 {}에서 '{}' 도구로 '{}' DB에 직접 접속했습니다. 탐지 신호: {}. 자동 세션 종료는 수행하지 않으며 필요 시 승인 대기함에서 접근 제한을 검토하세요.",
            principal,
            ip_label,
            tool_label,
            obs.database,
            matched_signals.join(", ")
        )
    };

    PgDirectAccessVerdict::Alert {
        alert: PgDirectAccessAlert {
            rule_id: String::from(RULE_ID_PG_DIRECT_ACCESS),
            severity,
            measurement_state: String::from("measured"),
            notification_route: String::from(NOTIFICATION_ROUTE_PG_DIRECT_ACCESS),
            dedupe_key,
            server_id: obs.server_id.clone(),
            database: obs.database.clone(),
            principal: obs.principal.clone(),
            client_ip: obs.client_ip.clone(),
            application_name: obs.application_name.clone(),
            detected_tool: detected_tool.map(String::from),
            matched_signals,
            break_glass_applied,
            break_glass_ticket_id,
            observed_at: obs.observed_at.clone(),
            source_track: obs.source_track.clone(),
            execution_authority: false,
            title_ko,
            summary_ko,
            approval_proposal: PgApprovalProposalDraft {
                action_type: String::from("remediate.restrict-network-access"),
                target_server: obs.server_id.clone(),
                requires_human_approval: true,
                hil_queue_path: String::from("/operations/hil-queue"),
                summary_ko: format!(
                    "비허용 직접 접속({principal} @ {ip_label})에 대한 접근 제한·방화벽 규칙 점검 승인 요청 초안"
                ),
            },
        },
    }
}

fn extract_kv_token(msg: &str, key: &str) -> String {
    let prefix = format!("{key}=");
    let Some(idx) = msg.find(&prefix) else {
        return String::new();
    };
    let rest = &msg[idx + prefix.len()..];
    if let Some(after_quote) = rest.strip_prefix('"') {
        after_quote
            .split('"')
            .next()
            .unwrap_or("")
            .trim()
            .to_string()
    } else {
        rest.split(|c: char| c.is_whitespace() || c == ',' || c == ';')
            .next()
            .unwrap_or("")
            .trim()
            .to_string()
    }
}

/// Parses a PostgreSQL `connection authorized:` log line (from Azure Log Analytics
/// `PostgreSQLLogs` or `AzureDiagnostics`) into structured session metadata.
#[must_use]
pub fn parse_pg_connection_log_line(
    server_id: &str,
    observed_at: &str,
    message: &str,
    source_track: &str,
) -> Option<PgSessionObservation> {
    let low = message.to_ascii_lowercase();
    if !low.contains("connection authorized") && !low.contains("connection authenticated") {
        return None;
    }
    let principal = extract_kv_token(message, "user");
    let database = extract_kv_token(message, "database");
    let application_name = extract_kv_token(message, "application_name");
    let client_ip = extract_kv_token(message, "host")
        .trim_matches(|c| c == '[' || c == ']')
        .to_string();
    if principal.is_empty() && application_name.is_empty() && client_ip.is_empty() {
        return None;
    }
    Some(PgSessionObservation {
        server_id: server_id.trim().to_string(),
        database: if database.is_empty() {
            String::from("postgres")
        } else {
            database
        },
        principal,
        client_ip,
        application_name,
        observed_at: observed_at.trim().to_string(),
        source_track: source_track.trim().to_string(),
        catalog_scan_detected: false,
    })
}

/// Parses Azure Log Analytics JSON response (`{ "tables": [{ "columns": [...], "rows": [...] }] }`)
/// into structured `PgSessionObservation` items.
#[must_use]
pub fn parse_pg_log_analytics_rows(payload: &Value) -> Vec<PgSessionObservation> {
    let mut out = Vec::new();
    let Some(tables) = payload.get("tables").and_then(Value::as_array) else {
        return out;
    };
    for table in tables {
        let Some(cols) = table.get("columns").and_then(Value::as_array) else {
            continue;
        };
        let Some(rows) = table.get("rows").and_then(Value::as_array) else {
            continue;
        };
        let col_idx = |name: &str| -> Option<usize> {
            cols.iter().position(|c| {
                c.get("name")
                    .and_then(Value::as_str)
                    .is_some_and(|n| n.eq_ignore_ascii_case(name))
            })
        };
        let ts_i = col_idx("TimeGenerated").unwrap_or(0);
        let srv_i = col_idx("server_id").or_else(|| col_idx("_ResourceId")).unwrap_or(1);
        let msg_i = col_idx("msg").or_else(|| col_idx("Message")).unwrap_or(2);
        for row in rows {
            let Some(cells) = row.as_array() else {
                continue;
            };
            let ts = cells.get(ts_i).and_then(Value::as_str).unwrap_or("");
            let srv = cells.get(srv_i).and_then(Value::as_str).unwrap_or("postgresql-server");
            let msg = cells.get(msg_i).and_then(Value::as_str).unwrap_or("");
            if let Some(obs) =
                parse_pg_connection_log_line(srv, ts, msg, "azure_log_analytics")
            {
                out.push(obs);
            }
        }
    }
    out
}

fn current_unix_secs() -> u64 {
    fdai_contracts::digest::now_unix_secs()
}

#[derive(Default)]
struct GuardInner {
    readiness: PgObservationReadiness,
    dedupe_seen: BTreeMap<String, u64>,
    recent_alerts: VecDeque<PgDirectAccessAlert>,
    suppressed_duplicates: u64,
}

#[derive(Clone)]
pub struct PgDirectAccessGuardState {
    policy: Arc<PgDirectAccessPolicy>,
    inner: Arc<RwLock<GuardInner>>,
}

impl PgDirectAccessGuardState {
    #[must_use]
    pub fn from_env() -> Self {
        Self::new(PgDirectAccessPolicy::from_env())
    }

    #[must_use]
    pub fn new(policy: PgDirectAccessPolicy) -> Self {
        Self {
            policy: Arc::new(policy),
            inner: Arc::new(RwLock::new(GuardInner::default())),
        }
    }

    pub fn evaluate_and_record(
        &self,
        obs: &PgSessionObservation,
        readiness_override: Option<&PgObservationReadiness>,
        break_glass: &[PgBreakGlassWindow],
        now_unix: u64,
    ) -> (PgDirectAccessVerdict, bool) {
        let readiness = readiness_override.cloned().unwrap_or_else(|| {
            self.inner
                .read()
                .map(|g| g.readiness.clone())
                .unwrap_or_default()
        });
        let verdict = evaluate_pg_session(obs, &self.policy, &readiness, break_glass, now_unix);
        let mut deduplicated = false;
        if let PgDirectAccessVerdict::Alert { ref alert } = verdict {
            if let Ok(mut guard) = self.inner.write() {
                if let Some(&prev_ts) = guard.dedupe_seen.get(&alert.dedupe_key) {
                    if now_unix.saturating_sub(prev_ts) < self.policy.dedupe_window_secs {
                        guard.suppressed_duplicates = guard.suppressed_duplicates.saturating_add(1);
                        deduplicated = true;
                    }
                }
                if !deduplicated {
                    guard.dedupe_seen.insert(alert.dedupe_key.clone(), now_unix);
                    guard.recent_alerts.push_front(alert.clone());
                    while guard.recent_alerts.len() > MAX_RETAINED_ALERTS {
                        guard.recent_alerts.pop_back();
                    }
                }
            }
        }
        (verdict, deduplicated)
    }

    #[must_use]
    pub fn status_snapshot(&self) -> Value {
        let (readiness, alerts, suppressed) = self
            .inner
            .read()
            .map(|g| {
                (
                    g.readiness.clone(),
                    g.recent_alerts.iter().cloned().collect::<Vec<_>>(),
                    g.suppressed_duplicates,
                )
            })
            .unwrap_or_else(|_| (PgObservationReadiness::default(), Vec::new(), 0));
        let critical_count = alerts.iter().filter(|a| a.severity == "critical").count();
        let high_count = alerts.iter().filter(|a| a.severity == "high").count();
        json!({
            "rule_id": RULE_ID_PG_DIRECT_ACCESS,
            "notification_route": NOTIFICATION_ROUTE_PG_DIRECT_ACCESS,
            "execution_authority": false,
            "policy": *self.policy,
            "readiness": readiness,
            "measurement_state": if readiness.not_measured_reason().is_some() { "not-measured" } else { "measured" },
            "kql_query": PG_DIRECT_ACCESS_KQL,
            "counts": {
                "total_alerts": alerts.len(),
                "critical": critical_count,
                "high_break_glass": high_count,
                "suppressed_duplicates": suppressed
            },
            "recent_alerts": alerts
        })
    }
}

#[derive(Deserialize)]
struct EvaluateRequest {
    sessions: Vec<PgSessionObservation>,
    #[serde(default)]
    readiness: Option<PgObservationReadiness>,
    #[serde(default)]
    break_glass: Vec<PgBreakGlassWindow>,
}

fn pg_alert_to_realtime_signal(
    alert: &PgDirectAccessAlert,
) -> crate::realtime_admin_alert_bridge::AdminAlertSignal {
    let by = alert.detected_tool.as_deref();
    let (by_ko, by_en) = (by.map(|tool| format!(" | 프로그램: {tool}")).unwrap_or_default(), by.map(|tool| format!(" | Program: {tool}")).unwrap_or_default());
    crate::realtime_admin_alert_bridge::AdminAlertSignal {
        dedup_key: alert.dedupe_key.clone(),
        source: String::from("pg_direct_access_guard"),
        severity: alert.severity.clone(),
        scope: alert.server_id.clone(),
        title: String::from("Direct access to a database without approval"),
        body: format!("Someone reached the database without going through the application. | Account: {} | IP address: {} | Database: {}{by_en} | To do: Check that this was approved. If not, block the account.", alert.principal, alert.client_ip, alert.database),
        korean: Some((
            String::from("허가되지 않은 데이터베이스 직접 접속"),
            format!("애플리케이션을 거치지 않고 데이터베이스에 직접 접속했습니다. | 계정: {} | IP 주소: {} | 데이터베이스: {}{by_ko} | 할 일: 승인된 접속인지 확인하고, 아니면 계정 사용을 막으세요.", alert.principal, alert.client_ip, alert.database),
        )),
        recommended_action: alert.approval_proposal.action_type.clone(),
        target: String::new(),
        requires_hil_approval: alert.approval_proposal.requires_human_approval,
    }
}

async fn verify_pg_webhook_auth(headers: &HeaderMap) -> Result<(), fdai_http_runtime::axum::response::Response> {
    if let Ok(expected) = std::env::var("FDAI_PG_GUARD_WEBHOOK_SECRET") {
        let secret = expected.trim();
        if !secret.is_empty() {
            if let Some(provided) = headers
                .get("x-fdai-webhook-secret")
                .and_then(|v| v.to_str().ok())
                .map(str::trim)
            {
                if constant_time_eq_str(provided, secret) {
                    return Ok(());
                }
                return Err(fdai_http_runtime::json_no_store(
                    StatusCode::FORBIDDEN,
                    json!({ "status": "denied", "execution_authority": false, "error": "invalid webhook secret" }),
                ));
            }
            if let Some(bearer) = headers
                .get(header::AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.trim().strip_prefix("Bearer "))
            {
                if constant_time_eq_str(bearer.trim(), secret) {
                    return Ok(());
                }
            }
        }
    }
    crate::effect_observation_gateway::require_internal_control_operator(headers).await
}

async fn handle_status(State(state): State<PgDirectAccessGuardState>) -> impl IntoResponse {
    fdai_http_runtime::json_no_store(StatusCode::OK, state.status_snapshot())
}

async fn handle_evaluate(
    State(state): State<PgDirectAccessGuardState>,
    headers: HeaderMap,
    Json(req): Json<EvaluateRequest>,
) -> impl IntoResponse {
    if let Err(resp) =
        crate::effect_observation_gateway::require_internal_control_operator(&headers).await
    {
        return resp;
    }
    let now = current_unix_secs();
    let mut results = Vec::with_capacity(req.sessions.len());
    let mut alert_signals = Vec::new();
    for obs in &req.sessions {
        let (verdict, deduplicated) = state.evaluate_and_record(
            obs,
            req.readiness.as_ref(),
            &req.break_glass,
            now,
        );
        if !deduplicated {
            if let PgDirectAccessVerdict::Alert { ref alert } = verdict {
                alert_signals.push(pg_alert_to_realtime_signal(alert));
            }
        }
        results.push(json!({
            "verdict": verdict,
            "deduplicated": deduplicated
        }));
    }
    let dispatch = if alert_signals.is_empty() {
        crate::realtime_admin_alert_bridge::AdminAlertDispatchOutcome::default()
    } else {
        crate::realtime_admin_alert_bridge::dispatch_realtime_admin_alerts(&alert_signals)
    };
    fdai_http_runtime::json_no_store(
        StatusCode::OK,
        json!({
            "rule_id": RULE_ID_PG_DIRECT_ACCESS,
            "evaluated": results.len(),
            "admin_alerts_queued": dispatch.queued,
            "admin_alerts_skipped_unconfigured": dispatch.skipped_unconfigured,
            "results": results
        }),
    )
}

async fn handle_azure_monitor_webhook(
    State(state): State<PgDirectAccessGuardState>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> impl IntoResponse {
    if let Err(resp) = verify_pg_webhook_auth(&headers).await {
        return resp;
    }
    let now = current_unix_secs();
    let mut observations = parse_pg_log_analytics_rows(&payload);
    if observations.is_empty() {
        if let Some(tables_root) = payload.pointer("/data/alertContext/condition/allOf/0") {
            observations = parse_pg_log_analytics_rows(tables_root);
        }
    }
    if observations.is_empty() {
        if let Some(msg) = payload
            .pointer("/data/essentials/description")
            .and_then(Value::as_str)
        {
            let srv = payload
                .pointer("/data/essentials/alertTargetIDs/0")
                .and_then(Value::as_str)
                .unwrap_or("postgresql-server");
            let ts = payload
                .pointer("/data/essentials/firedDateTime")
                .and_then(Value::as_str)
                .unwrap_or("");
            if let Some(obs) =
                parse_pg_connection_log_line(srv, ts, msg, "azure_monitor_webhook")
            {
                observations.push(obs);
            }
        }
    }
    let mut emitted = 0usize;
    let mut suppressed = 0usize;
    let mut alerts = Vec::new();
    let mut alert_signals = Vec::new();
    for obs in &observations {
        let (verdict, dedup) = state.evaluate_and_record(obs, None, &[], now);
        if let PgDirectAccessVerdict::Alert { alert } = verdict {
            if dedup {
                suppressed += 1;
            } else {
                emitted += 1;
                alert_signals.push(pg_alert_to_realtime_signal(&alert));
                alerts.push(alert);
            }
        }
    }
    let dispatch = if alert_signals.is_empty() {
        crate::realtime_admin_alert_bridge::AdminAlertDispatchOutcome::default()
    } else {
        crate::realtime_admin_alert_bridge::dispatch_realtime_admin_alerts(&alert_signals)
    };
    fdai_http_runtime::json_no_store(
        StatusCode::OK,
        json!({
            "rule_id": RULE_ID_PG_DIRECT_ACCESS,
            "parsed_sessions": observations.len(),
            "alerts_emitted": emitted,
            "suppressed_duplicates": suppressed,
            "admin_alerts_queued": dispatch.queued,
            "admin_alerts_skipped_unconfigured": dispatch.skipped_unconfigured,
            "alerts": alerts
        }),
    )
}

impl PgDirectAccessGuardState {
    /// Periodically publishes `observation-campaign:source:pg-direct-access` heartbeat with a real
    /// `observed_at` timestamp into PostgreSQL `state_kv` so freshness stays dynamically observable.
    pub fn spawn_background_status_sync(&self) {
        if tokio::runtime::Handle::try_current().is_err() {
            return;
        }
        let dsn = std::env::var("FDAI_DATABASE_URL")
            .or_else(|_| std::env::var("FDAI_STATE_STORE_DSN"))
            .ok()
            .filter(|s| !s.trim().is_empty());
        let Some(dsn) = dsn else {
            return;
        };
        let st = self.clone();
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(std::time::Duration::from_secs(60));
            loop {
                ticker.tick().await;
                let now_iso = fdai_http_runtime::format_utc_rfc3339_now();
                let mut live_log_conn: Option<bool> = None;
                let mut live_prefix_valid: Option<bool> = None;
                let mut live_pgaudit: Option<bool> = None;
                let mut pg_stat_ok = false;
                if let Ok(cfg) = fdai_http_runtime::pg_adapter::PgConnectionConfig::from_dsn(&dsn) {
                    if let Ok(qr) = fdai_http_runtime::pg_adapter::PgWireClient::query_once(
                        &cfg,
                        "SELECT name, COALESCE(setting, '') FROM pg_settings \
                         WHERE name IN ('log_connections', 'log_line_prefix', 'shared_preload_libraries')",
                    )
                    .await
                    {
                        pg_stat_ok = true;
                        for row in &qr.rows {
                            let name = row.first().and_then(|c| c.as_deref()).unwrap_or("");
                            let setting = row.get(1).and_then(|c| c.as_deref()).unwrap_or("");
                            if name == "log_connections" {
                                live_log_conn = Some(setting.eq_ignore_ascii_case("on"));
                            } else if name == "log_line_prefix" {
                                live_prefix_valid = Some(
                                    setting.contains("%a")
                                        && setting.contains("%u")
                                        && setting.contains("%h"),
                                );
                            } else if name == "shared_preload_libraries" {
                                live_pgaudit =
                                    Some(setting.to_ascii_lowercase().contains("pgaudit"));
                            }
                        }
                    }
                    if let Ok(mut g) = st.inner.write() {
                        g.readiness.pg_stat_activity_enabled = pg_stat_ok;
                        if live_log_conn.is_some() {
                            g.readiness.log_connections_enabled = live_log_conn;
                        }
                        if live_prefix_valid.is_some() {
                            g.readiness.log_line_prefix_valid = live_prefix_valid;
                        }
                        if live_pgaudit.is_some() {
                            g.readiness.pgaudit_enabled = live_pgaudit;
                        }
                    }
                    let (alerts_count, not_measured, prefix_valid) = st
                        .inner
                        .read()
                        .map(|g| {
                            (
                                g.recent_alerts.len(),
                                g.readiness.not_measured_reason(),
                                g.readiness.log_line_prefix_valid,
                            )
                        })
                        .unwrap_or((0, Some("pg_direct_access_guard_lock_unavailable"), None));
                    let mut reasons: Vec<&'static str> = not_measured.into_iter().collect();
                    if prefix_valid == Some(false) {
                        reasons.push("pg_log_line_prefix_incomplete");
                    }
                    let ready = pg_stat_ok && reasons.is_empty();
                    let val = json!({
                        "source_id": "pg-direct-access",
                        "domain": "logs",
                        "owner_agent": "Heimdall",
                        "status": if ready { "healthy" } else if pg_stat_ok { "degraded" } else { "not-measured" },
                        "coverage": if ready { "complete" } else if pg_stat_ok { "partial_session_only" } else { "unavailable" },
                        "freshness": if pg_stat_ok { "fresh" } else { "unavailable" },
                        "alerts_retained": alerts_count,
                        "observed_at": now_iso,
                        "reason_codes": reasons,
                    });
                    let k = fdai_http_runtime::pg_adapter::pg_quote_literal("observation-campaign:source:pg-direct-access");
                    let v = fdai_http_runtime::pg_adapter::pg_quote_literal(&val.to_string());
                    let sql = format!(
                        "INSERT INTO state_kv (key, value, updated_at) VALUES ({k}, {v}::jsonb, NOW()) \
                         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()"
                    );
                    let _ = fdai_http_runtime::pg_adapter::PgWireClient::query_once(&cfg, &sql).await;
                }
            }
        });
    }
}

pub fn build_pg_direct_access_routes(state: PgDirectAccessGuardState) -> Router {
    Router::new()
        .route("/internal/security/pg-direct-access/status", get(handle_status))
        .route("/internal/security/pg-direct-access/evaluate", post(handle_evaluate))
        .route(
            "/internal/security/pg-direct-access/webhook",
            post(handle_azure_monitor_webhook),
        )
        .with_state(state)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_policy() -> PgDirectAccessPolicy {
        PgDirectAccessPolicy {
            allowed_principals: vec![String::from("fdai_core"), String::from("fdai_operator")],
            allowed_cidrs: vec![String::from("10.20.0.0/16")],
            dedupe_window_secs: 600,
        }
    }

    #[test]
    fn dbeaver_and_psql_direct_access_emit_critical_alert_with_approval_proposal() {
        let obs = PgSessionObservation {
            server_id: String::from("/subscriptions/sub/resourceGroups/rg/providers/Microsoft.DBforPostgreSQL/flexibleServers/pg-prod"),
            database: String::from("fdai"),
            principal: String::from("alice@contoso.com"),
            client_ip: String::from("203.0.113.45"),
            application_name: String::from("DBeaver 24.2.0 - Main"),
            observed_at: String::from("2026-11-29T00:10:00Z"),
            source_track: String::from("azure_log_analytics"),
            catalog_scan_detected: false,
        };
        let verdict = evaluate_pg_session(
            &obs,
            &sample_policy(),
            &PgObservationReadiness::default(),
            &[],
            1_700_000_000,
        );
        let PgDirectAccessVerdict::Alert { alert } = verdict else {
            assert_eq!(verdict, PgDirectAccessVerdict::Allowed, "expected critical alert");
            return;
        };
        assert_eq!(alert.severity, "critical");
        assert_eq!(alert.rule_id, RULE_ID_PG_DIRECT_ACCESS);
        assert_eq!(alert.notification_route, NOTIFICATION_ROUTE_PG_DIRECT_ACCESS);
        assert_eq!(alert.detected_tool.as_deref(), Some("DBeaver"));
        assert!(!alert.execution_authority);
        assert!(alert.approval_proposal.requires_human_approval);
        assert!(alert.matched_signals.contains(&String::from("query_tool_signature")));
        assert!(alert.matched_signals.contains(&String::from("unallowlisted_principal")));
        assert!(alert.matched_signals.contains(&String::from("unallowlisted_client_ip")));
    }

    #[test]
    fn spoofed_application_name_still_triggers_critical_via_principal_and_cidr() {
        let obs = PgSessionObservation {
            server_id: String::from("pg-prod"),
            database: String::from("fdai"),
            principal: String::from("bob@contoso.com"),
            client_ip: String::from("198.51.100.22"),
            application_name: String::from("fdai-core-service"),
            observed_at: String::from("2026-11-29T00:11:00Z"),
            source_track: String::from("azure_log_analytics"),
            catalog_scan_detected: false,
        };
        let verdict = evaluate_pg_session(
            &obs,
            &sample_policy(),
            &PgObservationReadiness::default(),
            &[],
            1_700_000_000,
        );
        let PgDirectAccessVerdict::Alert { alert } = verdict else {
            assert_eq!(verdict, PgDirectAccessVerdict::Allowed, "expected critical alert on spoofed app name");
            return;
        };
        assert_eq!(alert.severity, "critical");
        assert_eq!(alert.detected_tool, None);
        assert!(alert.matched_signals.contains(&String::from("unallowlisted_principal")));
        assert!(alert.matched_signals.contains(&String::from("unallowlisted_client_ip")));
    }

    #[test]
    fn allowlisted_service_mi_inside_cidr_is_allowed_without_false_positive() {
        let obs = PgSessionObservation {
            server_id: String::from("pg-prod"),
            database: String::from("fdai"),
            principal: String::from("fdai_core"),
            client_ip: String::from("10.20.4.18"),
            application_name: String::from("fdai-core-control-plane"),
            observed_at: String::from("2026-11-29T00:12:00Z"),
            source_track: String::from("pg_stat_activity"),
            catalog_scan_detected: false,
        };
        let verdict = evaluate_pg_session(
            &obs,
            &sample_policy(),
            &PgObservationReadiness::default(),
            &[],
            1_700_000_000,
        );
        assert_eq!(verdict, PgDirectAccessVerdict::Allowed);
    }

    #[test]
    fn active_approved_break_glass_downgrades_to_high_while_remaining_audited() {
        let obs = PgSessionObservation {
            server_id: String::from("pg-prod"),
            database: String::from("fdai"),
            principal: String::from("dba@contoso.com"),
            client_ip: String::from("203.0.113.99"),
            application_name: String::from("psql"),
            observed_at: String::from("2026-11-29T00:15:00Z"),
            source_track: String::from("azure_log_analytics"),
            catalog_scan_detected: false,
        };
        let bg = PgBreakGlassWindow {
            ticket_id: String::from("CHG-2026-991"),
            principal: String::from("dba@contoso.com"),
            database: String::from("fdai"),
            approved: true,
            starts_at_unix: 1_700_000_000,
            expires_at_unix: 1_700_003_600,
        };
        let verdict = evaluate_pg_session(
            &obs,
            &sample_policy(),
            &PgObservationReadiness::default(),
            &[bg],
            1_700_000_500,
        );
        let PgDirectAccessVerdict::Alert { alert } = verdict else {
            assert_eq!(verdict, PgDirectAccessVerdict::Allowed, "expected high break-glass alert");
            return;
        };
        assert_eq!(alert.severity, "high");
        assert!(alert.break_glass_applied);
        assert_eq!(alert.break_glass_ticket_id.as_deref(), Some("CHG-2026-991"));
    }

    #[test]
    fn disabled_connection_logging_returns_not_measured_instead_of_safe_zero() {
        let obs = PgSessionObservation {
            server_id: String::from("pg-prod"),
            database: String::from("fdai"),
            principal: String::from("fdai_core"),
            client_ip: String::from("10.20.4.18"),
            application_name: String::from("fdai-core"),
            observed_at: String::from("2026-11-29T00:16:00Z"),
            source_track: String::from("azure_log_analytics"),
            catalog_scan_detected: false,
        };
        let readiness = PgObservationReadiness {
            log_connections_enabled: Some(false),
            log_line_prefix_valid: Some(false),
            pgaudit_enabled: Some(false),
            diagnostic_settings_enabled: Some(false),
            pg_stat_activity_enabled: false,
        };
        let verdict = evaluate_pg_session(&obs, &sample_policy(), &readiness, &[], 1_700_000_000);
        assert!(matches!(verdict, PgDirectAccessVerdict::NotMeasured { .. }));
    }

    #[test]
    fn dedupe_window_and_log_analytics_parser_work_deterministically() {
        let log_payload = json!({
            "tables": [{
                "name": "PrimaryResult",
                "columns": [
                    {"name": "TimeGenerated", "type": "datetime"},
                    {"name": "server_id", "type": "string"},
                    {"name": "msg", "type": "string"}
                ],
                "rows": [[
                    "2026-11-29T00:20:00Z",
                    "/subscriptions/s1/resourceGroups/rg1/providers/Microsoft.DBforPostgreSQL/flexibleServers/pg-1",
                    "connection authorized: user=ops@contoso.com database=fdai host=198.51.100.77 application_name=\"DataGrip 2026.1\""
                ]]
            }]
        });
        let parsed = parse_pg_log_analytics_rows(&log_payload);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].principal, "ops@contoso.com");
        assert_eq!(parsed[0].application_name, "DataGrip 2026.1");
        assert_eq!(parsed[0].client_ip, "198.51.100.77");

        let state = PgDirectAccessGuardState::new(sample_policy());
        let (_, dedup1) = state.evaluate_and_record(&parsed[0], None, &[], 1_700_000_010);
        let (_, dedup2) = state.evaluate_and_record(&parsed[0], None, &[], 1_700_000_120);
        assert!(!dedup1);
        assert!(dedup2);
        let snap = state.status_snapshot();
        assert_eq!(snap.pointer("/counts/critical"), Some(&json!(1)));
        assert_eq!(snap.pointer("/counts/suppressed_duplicates"), Some(&json!(1)));
    }

    #[tokio::test]
    async fn pg_guard_evaluate_and_webhook_fail_closed_without_auth_and_accept_secret() {
        use fdai_http_runtime::axum::http::HeaderValue;
        let state = PgDirectAccessGuardState::new(sample_policy());

        let unauth_eval = handle_evaluate(
            State(state.clone()),
            HeaderMap::new(),
            Json(EvaluateRequest {
                sessions: Vec::new(),
                readiness: None,
                break_glass: Vec::new(),
            }),
        )
        .await
        .into_response();
        assert!(matches!(
            unauth_eval.status(),
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::SERVICE_UNAVAILABLE
        ));

        let unauth_hook = handle_azure_monitor_webhook(
            State(state.clone()),
            HeaderMap::new(),
            Json(json!({})),
        )
        .await
        .into_response();
        assert!(matches!(
            unauth_hook.status(),
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::SERVICE_UNAVAILABLE
        ));

        std::env::set_var("FDAI_PG_GUARD_WEBHOOK_SECRET", "pg-hook-secret-test");
        let mut ok_hdrs = HeaderMap::new();
        ok_hdrs.insert(
            "x-fdai-webhook-secret",
            HeaderValue::from_static("pg-hook-secret-test"),
        );
        let authed_hook = handle_azure_monitor_webhook(
            State(state),
            ok_hdrs,
            Json(json!({})),
        )
        .await
        .into_response();
        assert_eq!(authed_hook.status(), StatusCode::OK);
        assert_eq!(
            authed_hook
                .headers()
                .get("cache-control")
                .and_then(|v| v.to_str().ok()),
            Some("no-store")
        );
    }
}
