// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Unified Operational Alert & Notification Dispatcher (`operational_alert_dispatcher`).
//!
//! Converges high-signal events from all FDAI observation, distillation, and analysis layers
//! (`two_layer_rca`, `preventive_guard_gap`, `unauthorized_change`, `service_health_outage`,
//! `cost_anomaly_spike`, `backup_job_failure`, `credential_expiring`, `capacity_running_out`, `nsg_risky_port`, `log_error_burst`,
//! `k8s_workload_anomaly`, `realtime_ingress`) into one fail-safe pipeline:
//! 1. State-delta & escalation gate (0s first/escalation emit, 300s identical-repeat coalescing).
//! 2. Durable PostgreSQL feed (`state_kv` `runtime:operational-alert:*`) + `pg_notify('fdai_operational_alerts', ...)`.
//! 3. Bounded 3s HTTPS-only SSRF-guarded one-way Webhook / Slack dispatch (`secrets_exposed = false`,
//!    `execution_authority = false`).
//! 4. Operator HTTP endpoints (`GET /internal/alerts/status`, `GET /internal/alerts/recent`,
//!    `POST /internal/alerts/ack`, `POST /internal/alerts/mail-check`).
//!
//! Forseti persists each new high-severity Finding and its Console alert together before
//! applying the external dispatch gate. That commit is not a receipt for external delivery.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_http_runtime::axum::{
    extract::DefaultBodyLimit,
    http::{header, HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use fdai_http_runtime::http_body_util::{BodyExt, Full, Limited};
use fdai_http_runtime::hyper::{body::Bytes, Method, Request};
use fdai_http_runtime::hyper_rustls::HttpsConnectorBuilder;
use fdai_http_runtime::hyper_util::{client::legacy::Client, rt::TokioExecutor};
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgWireClient};
use fdai_http_runtime::ring::digest::{digest, SHA256};
use fdai_http_runtime::serde::{Deserialize, Serialize};
use fdai_http_runtime::serde_json::{json, Value};
use fdai_http_runtime::{format_utc_rfc3339_now, AuthError, OperatorAuthenticator, OperatorRole};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt::Write as _;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const OPERATIONAL_ALERT_NOTIFY_CHANNEL: &str = "fdai_operational_alerts";
const ALERT_COOLDOWN_SECS: u64 = 300;
const STEADY_STATE_COOLDOWN_SECS: u64 = 3600;
const BURST_WINDOW_SECS: u64 = 60;
const BURST_MAX_PER_KIND: usize = 3;
const BURST_MAX_GLOBAL: usize = 6;
const WEBHOOK_TIMEOUT_SECS: u64 = 5;
const WEBHOOK_ERROR_BODY_LIMIT: usize = 1024;
const CIRCUIT_PERMANENT_4XX_COOLDOWN_SECS: u64 = 900;
const CIRCUIT_TRANSIENT_COOLDOWN_SECS: u64 = 180;
const CIRCUIT_TRANSIENT_THRESHOLD: u32 = 3;
const MAX_DEDUP_KEYS: usize = 2048;
const MAX_OVER_KEYS: usize = 20_000;
const MAX_RECENT_ALERTS: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AlertSeverity {
    Low = 1,
    Medium = 2,
    High = 3,
    Critical = 4,
}

impl AlertSeverity {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Critical => "critical",
        }
    }

    #[must_use]
    pub fn parse_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "critical" | "sev0" | "sev1" | "p0" => Self::Critical,
            "high" | "sev2" | "p1" | "error" => Self::High,
            "medium" | "sev3" | "p2" | "warning" => Self::Medium,
            _ => Self::Low,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OperationalAlertEvent {
    pub source: String,
    pub alert_kind: String,
    pub severity: AlertSeverity,
    pub subscription_id: String,
    pub resource_id: String,
    pub title: String,
    pub summary: String,
    pub recommended_guard: Option<String>,
    pub evidence_digest: String,
    pub observed_at: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlertDeltaDecision {
    EmitFirst,
    EmitEscalated,
    EmitCooldownExpired,
    SuppressCooldown,
}

#[derive(Clone, Debug, Serialize)]
pub struct StoredOperationalAlert {
    pub alert_id: String,
    pub event: OperationalAlertEvent,
    pub decision: &'static str,
    pub webhook_dispatched: bool,
    pub acknowledged: bool,
    pub recorded_at: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct WebhookDispatchOutcome {
    pub ok: bool,
    pub http_status: Option<u16>,
    pub error_code: Option<String>,
    pub error_detail: Option<String>,
    pub latency_ms: u64,
    pub permanent_client_error: bool,
    /// The request never left, so another try cannot create a duplicate.
    pub not_sent: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
struct ChannelCircuitState {
    mode: String,
    consecutive_failures: u32,
    opened_until_unix: u64,
    last_http_status: Option<u16>,
    last_error_code: Option<String>,
    last_error_detail: Option<String>,
    last_latency_ms: u64,
    last_attempt_at: String,
    total_ok: u64,
    total_failed: u64,
    total_circuit_skipped: u64,
}

#[derive(Default)]
struct AlertDispatcherLedger {
    last_seen: BTreeMap<String, (u64, AlertSeverity)>,
    last_digest: BTreeMap<String, String>,
    /// Alerts that this process already ended or found ended in the database.
    over: BTreeSet<String>,
    burst_by_kind: BTreeMap<String, VecDeque<u64>>,
    burst_global: VecDeque<u64>,
    burst_critical: VecDeque<u64>,
    channel_circuits: BTreeMap<String, ChannelCircuitState>,
    recent: VecDeque<StoredOperationalAlert>,
    total_emitted: u64,
    total_suppressed: u64,
    total_burst_suppressed: u64,
    total_deferred: u64,
    total_webhook_ok: u64,
    total_webhook_failed: u64,
    total_webhook_circuit_skipped: u64,
    last_webhook_channel: Option<String>,
    last_webhook_http_status: Option<u16>,
    last_webhook_error_code: Option<String>,
    last_webhook_error: Option<String>,
    last_webhook_failed_at: Option<String>,
}

static ALERT_LEDGER: OnceLock<Mutex<AlertDispatcherLedger>> = OnceLock::new();

fn ledger() -> &'static Mutex<AlertDispatcherLedger> {
    ALERT_LEDGER.get_or_init(|| Mutex::new(AlertDispatcherLedger::default()))
}

fn current_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn sha256_hex(input: &str) -> String {
    let d = digest(&SHA256, input.as_bytes());
    let mut out = String::with_capacity(64);
    for b in d.as_ref() {
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

#[must_use]
pub fn evaluate_alert_delta_gate(
    prev: Option<(u64, AlertSeverity)>,
    now_secs: u64,
    severity: AlertSeverity,
    cooldown_secs: u64,
) -> AlertDeltaDecision {
    match prev {
        None => AlertDeltaDecision::EmitFirst,
        Some((_, prev_sev)) if severity > prev_sev => AlertDeltaDecision::EmitEscalated,
        Some((last_secs, _)) if now_secs.saturating_sub(last_secs) >= cooldown_secs => {
            AlertDeltaDecision::EmitCooldownExpired
        }
        Some(_) => AlertDeltaDecision::SuppressCooldown,
    }
}

/// Evaluates state-delta gating while suppressing identical steady-state evidence repeats
/// for `steady_state_cooldown_secs` (1h) instead of re-firing every sweep interval.
#[must_use]
pub fn evaluate_alert_delta_gate_with_digest(
    prev: Option<(u64, AlertSeverity)>,
    prev_digest: Option<&str>,
    now_secs: u64,
    severity: AlertSeverity,
    current_digest: &str,
    cooldown_secs: u64,
    steady_state_cooldown_secs: u64,
) -> AlertDeltaDecision {
    match prev {
        None => AlertDeltaDecision::EmitFirst,
        Some((_, prev_sev)) if severity > prev_sev => AlertDeltaDecision::EmitEscalated,
        Some((last_secs, _)) => {
            let elapsed = now_secs.saturating_sub(last_secs);
            let same_digest = !current_digest.trim().is_empty()
                && prev_digest.is_some_and(|d| d.trim() == current_digest.trim());
            let effective_cooldown = if same_digest {
                steady_state_cooldown_secs.max(cooldown_secs)
            } else {
                cooldown_secs
            };
            if elapsed >= effective_cooldown {
                AlertDeltaDecision::EmitCooldownExpired
            } else {
                AlertDeltaDecision::SuppressCooldown
            }
        }
    }
}

/// Extracts structured error code and sanitized message from a webhook HTTP error body.
#[must_use]
pub fn parse_webhook_error_body(status: u16, body: &str) -> (String, String, bool) {
    let trimmed = body.trim();
    let parsed = fdai_http_runtime::serde_json::from_str::<Value>(trimmed).ok();
    let code = parsed
        .as_ref()
        .and_then(|v| {
            v.pointer("/error/code")
                .or_else(|| v.get("code"))
                .or_else(|| v.get("error"))
                .and_then(Value::as_str)
        })
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(64).collect::<String>())
        .unwrap_or_else(|| format!("http_{status}"));
    let raw_msg = parsed
        .as_ref()
        .and_then(|v| {
            v.pointer("/error/message")
                .or_else(|| v.get("message"))
                .and_then(Value::as_str)
        })
        .unwrap_or(trimmed);
    let detail: String = raw_msg
        .chars()
        .filter(|c| !c.is_control() || *c == ' ')
        .take(220)
        .collect();
    let permanent_4xx = matches!(status, 400 | 401 | 403 | 404 | 405 | 410 | 422)
        || code.eq_ignore_ascii_case("WorkflowTriggerIsNotEnabled");
    (
        code,
        if detail.is_empty() {
            format!("HTTP {status}")
        } else {
            detail
        },
        permanent_4xx,
    )
}

/// Takes one slot of the shared per-kind and global webhook budget; `false` when it is used up.
/// Critical alerts have a budget of the same size for themselves, so that others never hold them up.
fn take_burst_slot(ledger: &mut AlertDispatcherLedger, kind_key: &str, severity: AlertSeverity, now_secs: u64) -> bool {
    let cutoff = now_secs.saturating_sub(BURST_WINDOW_SECS);
    let (all, kind_key) = if severity == AlertSeverity::Critical {
        (&mut ledger.burst_critical, format!("{kind_key}|critical"))
    } else {
        (&mut ledger.burst_global, kind_key.to_string())
    };
    while all.front().is_some_and(|&ts| ts < cutoff) {
        all.pop_front();
    }
    let kind_queue = ledger.burst_by_kind.entry(kind_key).or_default();
    while kind_queue.front().is_some_and(|&ts| ts < cutoff) {
        kind_queue.pop_front();
    }
    if kind_queue.len() >= BURST_MAX_PER_KIND || all.len() >= BURST_MAX_GLOBAL {
        return false;
    }
    kind_queue.push_back(now_secs);
    all.push_back(now_secs);
    true
}

fn check_and_record_burst_gate(
    ledger: &mut AlertDispatcherLedger,
    kind_key: &str,
    severity: AlertSeverity,
    now_secs: u64,
) -> bool {
    let permitted = take_burst_slot(ledger, kind_key, severity, now_secs);
    if !permitted {
        ledger.total_burst_suppressed = ledger.total_burst_suppressed.saturating_add(1);
        ledger.total_suppressed = ledger.total_suppressed.saturating_add(1);
    }
    permitted
}

fn is_channel_circuit_open(ledger: &mut AlertDispatcherLedger, channel: &str, now_secs: u64) -> bool {
    let Some(st) = ledger.channel_circuits.get_mut(channel) else {
        return false;
    };
    if st.mode == "open" && now_secs < st.opened_until_unix {
        st.total_circuit_skipped = st.total_circuit_skipped.saturating_add(1);
        ledger.total_webhook_circuit_skipped = ledger.total_webhook_circuit_skipped.saturating_add(1);
        return true;
    }
    if st.mode == "open" && now_secs >= st.opened_until_unix {
        st.mode = String::from("half_open");
    }
    false
}

fn record_channel_outcome(
    ledger: &mut AlertDispatcherLedger,
    channel: &str,
    outcome: &WebhookDispatchOutcome,
    now_secs: u64,
    now_iso: &str,
) -> (String, String) {
    let st = ledger
        .channel_circuits
        .entry(channel.to_string())
        .or_insert_with(|| ChannelCircuitState {
            mode: String::from("closed"),
            ..ChannelCircuitState::default()
        });
    st.last_http_status = outcome.http_status;
    st.last_error_code = outcome.error_code.clone();
    st.last_error_detail = outcome.error_detail.clone();
    st.last_latency_ms = outcome.latency_ms;
    st.last_attempt_at = now_iso.to_string();
    if outcome.ok {
        st.mode = String::from("closed");
        st.consecutive_failures = 0;
        st.opened_until_unix = 0;
        st.total_ok = st.total_ok.saturating_add(1);
        ledger.total_webhook_ok = ledger.total_webhook_ok.saturating_add(1);
        return (String::from("closed"), String::from("healthy"));
    }
    st.consecutive_failures = st.consecutive_failures.saturating_add(1);
    st.total_failed = st.total_failed.saturating_add(1);
    ledger.total_webhook_failed = ledger.total_webhook_failed.saturating_add(1);
    ledger.last_webhook_channel = Some(channel.to_string());
    ledger.last_webhook_http_status = outcome.http_status;
    ledger.last_webhook_error_code = outcome.error_code.clone();
    ledger.last_webhook_error = outcome.error_detail.clone();
    ledger.last_webhook_failed_at = Some(now_iso.to_string());
    let reason = match (&outcome.error_code, outcome.http_status) {
        (Some(code), Some(http)) => format!("{code} (HTTP {http})"),
        (Some(code), None) => code.clone(),
        (None, Some(http)) => format!("http_{http}"),
        (None, None) => String::from("webhook_failed"),
    };
    if outcome.permanent_client_error {
        st.mode = String::from("open");
        st.opened_until_unix = now_secs.saturating_add(CIRCUIT_PERMANENT_4XX_COOLDOWN_SECS);
    } else if st.consecutive_failures >= CIRCUIT_TRANSIENT_THRESHOLD {
        st.mode = String::from("open");
        st.opened_until_unix = now_secs.saturating_add(CIRCUIT_TRANSIENT_COOLDOWN_SECS);
    }
    (st.mode.clone(), reason)
}

#[must_use]
pub fn validate_outbound_webhook_url(raw: &str) -> Result<String, &'static str> {
    let s = raw.trim();
    if s.is_empty() || s.len() > 1024 || s.chars().any(char::is_control) {
        return Err("invalid_webhook_url");
    }
    if !s.starts_with("https://") {
        return Err("webhook_requires_https");
    }
    let after = &s["https://".len()..];
    let authority = after.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err("webhook_authority_rejected");
    }
    let host = if authority.starts_with('[') {
        authority
            .split(']')
            .next()
            .map(|s| format!("{s}]"))
            .unwrap_or_default()
            .to_ascii_lowercase()
    } else {
        authority
            .split(':')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
    };
    let is_rfc1918_172 = host
        .strip_prefix("172.")
        .and_then(|rest| rest.split('.').next())
        .and_then(|oct| oct.parse::<u8>().ok())
        .is_some_and(|n| (16..=31).contains(&n));
    let is_private_v6 = host == "[::1]"
        || host == "[::]"
        || host.starts_with("[fe80:")
        || host.starts_with("[fc")
        || host.starts_with("[fd");
    if host.is_empty()
        || host == "localhost"
        || host.ends_with(".local")
        || host.ends_with(".internal")
        || host.starts_with("127.")
        || host.starts_with("10.")
        || host.starts_with("169.254.")
        || host.starts_with("192.168.")
        || is_rfc1918_172
        || is_private_v6
        || host == "0.0.0.0"
        || fdai_domain_core::azure_resource_hot_causal_shield::is_obfuscated_private_or_metadata_ip(&host)
    {
        return Err("webhook_ssrf_host_blocked");
    }
    Ok(s.to_string())
}

#[must_use]
pub fn evict_oldest_dedup_key(last_seen: &mut BTreeMap<String, (u64, AlertSeverity)>) -> Option<String> {
    let oldest = last_seen
        .iter()
        .min_by_key(|(_, (ts, _))| *ts)
        .map(|(k, _)| k.clone())?;
    last_seen.remove(&oldest);
    Some(oldest)
}

#[must_use]
pub fn sanitize_console_base_url(raw: &str) -> Option<String> {
    let s = raw.trim().trim_end_matches('/');
    if s.is_empty() || s.len() > 512 || s.chars().any(char::is_control) {
        return None;
    }
    if fdai_contracts::loopback::is_https_or_loopback_http_url(s) {
        return Some(s.to_string());
    }
    None
}

#[must_use]
pub fn build_console_alert_deep_link(
    base_url: Option<&str>,
    alert_id: &str,
    ev: &OperationalAlertEvent,
) -> String {
    let kind = ev.alert_kind.trim().to_ascii_lowercase();
    if let Some(path) = incident_shares::link_path(ev).or_else(|| approval_notices::link_path(ev)).or_else(|| unanswered_alerts::link_path(ev)).or_else(|| standing_alerts::link_path(ev)) {
        return base_url.and_then(sanitize_console_base_url).unwrap_or_default() + &path;
    }
    let route = if kind.contains("nsg")
        || kind.contains("security")
        || kind.contains("database_direct_access")
        || kind.contains("vuln")
    {
        "/operations/vulnerability-risk"
    } else if kind.contains("cost") {
        "/overview/cost-governance"
    } else if kind == "unauthorized_change" {
        // The calendar lists the changes, and the messages can be reduced or switched off there.
        "/operations/change-calendar"
    } else if kind.contains("guard") || kind.contains("policy") {
        "/governance/rules"
    } else if kind.starts_with("alert_mute_") {
        // The notice is no alert. The list of mutes shows what it is about.
        let base = base_url.and_then(sanitize_console_base_url).unwrap_or_default();
        return base + "/operations/alert-quality?list=muted";
    } else {
        "/operations/live"
    };
    let clean_id: String = alert_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(64)
        .collect();
    let path = format!("{route}?alert={clean_id}");
    match base_url.and_then(sanitize_console_base_url) {
        Some(base) => format!("{base}{path}"),
        None => path,
    }
}

fn render_event(alert_id: &str, ev: &OperationalAlertEvent, console_url: &str, settings: &MailSettings) -> RenderedMail {
    let work = settings.planned_work(&ev.resource_id);
    render_alert_mail(&alert_text(alert_id, ev, console_url, settings.lang, &work))
}

fn email_payload(
    alert_id: &str,
    severity: &str,
    mail: &RenderedMail,
    console_url: &str,
    recipients: &[String],
) -> Value {
    json!({
        "channel": "email",
        "alert_id": alert_id,
        "severity": severity,
        "to": recipients,
        "subject": mail.subject,
        "body_text": mail.text,
        "body_html": mail.html,
        "console_url": console_url,
        "execution_authority": false,
    })
}

/// The Console's address for links in alerts. A value that an operator or the deployment set wins over
/// the address the Console had when someone saved the alert recipient.
fn console_base(settings: &MailSettings) -> Option<String> {
    ["FDAI_CONSOLE_PUBLIC_URL", "FDAI_CONSOLE_ORIGIN"]
        .into_iter()
        .filter_map(|name| fdai_contracts::runtime_settings::var(name).ok())
        .chain(settings.console_origin.clone())
        .find_map(|raw| sanitize_console_base_url(&raw))
}

#[must_use]
pub fn build_operational_alert_persist_sql(
    alert_id: &str,
    ev: &OperationalAlertEvent,
) -> String {
    let console_base = fdai_contracts::runtime_settings::var("FDAI_CONSOLE_PUBLIC_URL")
        .ok()
        .or_else(|| fdai_contracts::runtime_settings::var("FDAI_CONSOLE_ORIGIN").ok());
    let console_url = build_console_alert_deep_link(console_base.as_deref(), alert_id, ev);
    let kv_key = format!("runtime:operational-alert:{alert_id}");
    let kv_val = json!({
        "id": format!("ALT-{alert_id}"),
        "alert_id": alert_id,
        "detected_at": ev.observed_at,
        "first_detected_at": ev.observed_at,
        "source_table": ev.source,
        "surface": ev.source,
        "telemetry_kind": "operational_alert",
        "category": ev.alert_kind,
        "severity": ev.severity.as_str(),
        "state": "open",
        "rule_id": format!("fdai.alert.{}", ev.alert_kind),
        "vector": ev.title,
        "observation": ev.summary,
        "recommended_guard": ev.recommended_guard,
        "evidence_digest": ev.evidence_digest,
        "subscription": ev.subscription_id,
        "resource": ev.resource_id,
        "resource_ref": ev.resource_id,
        "console_url": console_url,
        "execution_authority": false,
        "secrets_exposed": false,
        "synthetic": false,
    });
    let notify_payload = json!({
        "alert_id": alert_id,
        "source": ev.source,
        "kind": ev.alert_kind,
        "severity": ev.severity.as_str(),
        "resource_id": ev.resource_id,
        "title": ev.title,
        "console_url": console_url,
        "observed_at": ev.observed_at,
    })
    .to_string();
    let k_q = pg_quote_literal(&kv_key);
    let v_q = pg_quote_literal(&kv_val.to_string());
    let (kept, told) = (stored_alert::KEPT_SQL, stored_alert::NOW_SQL);
    let ch_q = pg_quote_literal(OPERATIONAL_ALERT_NOTIFY_CHANNEL);
    let p_q = pg_quote_literal(&notify_payload);
    format!(
        "INSERT INTO state_kv (key, value, updated_at) VALUES ({k_q}, {v_q}::jsonb || jsonb_build_object('told_at', {told}), NOW()) \
         ON CONFLICT (key) DO UPDATE SET \
         value = {kept}, \
         updated_at = NOW(); \
         SELECT pg_notify({ch_q}, {p_q});"
    )
}

#[must_use]
pub fn build_operational_alert_ack_sql(alert_id: &str, acked_at_iso: &str) -> Option<String> {
    let clean = alert_id.trim();
    if clean.is_empty() || clean.len() > 64 || !clean.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return None;
    }
    let kv_key = format!("runtime:operational-alert:{clean}");
    let k_q = pg_quote_literal(&kv_key);
    let ts_q = pg_quote_literal(acked_at_iso);
    let ch_q = pg_quote_literal(OPERATIONAL_ALERT_NOTIFY_CHANNEL);
    let p_q = pg_quote_literal(&json!({"alert_id": clean, "state": "acknowledged", "acknowledged_at": acked_at_iso}).to_string());
    Some(format!(
        "UPDATE state_kv \
         SET value = jsonb_set(jsonb_set(value, '{{state}}', '\"acknowledged\"'::jsonb, true), '{{acknowledged_at}}', to_jsonb({ts_q}::text), true), \
             updated_at = NOW() \
         WHERE key = {k_q}; \
         SELECT pg_notify({ch_q}, {p_q});"
    ))
}

#[must_use]
pub fn build_operational_alert_resolve_sql(alert_id: &str, resolved_at_iso: &str) -> Option<String> {
    let clean = alert_id.trim();
    if clean.is_empty() || clean.len() > 64 || !clean.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return None;
    }
    let kv_key = format!("runtime:operational-alert:{clean}");
    let k_q = pg_quote_literal(&kv_key);
    let ts_q = pg_quote_literal(resolved_at_iso);
    let ch_q = pg_quote_literal(OPERATIONAL_ALERT_NOTIFY_CHANNEL);
    let p_q = pg_quote_literal(&json!({"alert_id": clean, "state": "resolved", "resolved_at": resolved_at_iso}).to_string());
    Some(format!(
        "WITH ended AS (UPDATE state_kv \
         SET value = jsonb_set(jsonb_set(value, '{{state}}', '\"resolved\"'::jsonb, true), '{{resolved_at}}', to_jsonb({ts_q}::text), true), \
             updated_at = NOW() \
         WHERE key = {k_q} AND COALESCE(value->>'state', 'open') IN ('open', 'acknowledged') RETURNING key) \
         SELECT pg_notify({ch_q}, {p_q}) FROM ended;"
    ))
}

/// Ends an open alert once its condition is over, and lets a recurrence emit at once.
///
/// The first call for a condition also asks the database, because an alert that was raised before a
/// restart is known only there. Later calls for a condition that is over cost nothing.
pub async fn resolve_operational_alert(
    pg_client: Option<&mut PgWireClient>,
    source: &str,
    alert_kind: &str,
    resource_id: &str,
) -> bool {
    resolve_alert_key(pg_client, dedup_key(source, alert_kind, resource_id, None)).await
}

/// Like [`resolve_operational_alert`] for an alert that [`dispatch_conditional_alert`] raised.
pub(crate) async fn resolve_conditional_alert(
    client: &mut PgWireClient,
    source: &str,
    alert_kind: &str,
    resource_id: &str,
    condition: &str,
) -> bool {
    resolve_alert_key(Some(client), dedup_key(source, alert_kind, resource_id, Some(condition))).await
}

fn remember_over(key: String) {
    if let Ok(mut g) = ledger().lock() {
        // A forgotten key costs one more statement.
        if g.over.len() >= MAX_OVER_KEYS {
            g.over.clear();
        }
        g.over.insert(key);
    }
}

/// Lets the next call for an ended condition ask the database again. A caller that ended alerts in a
/// transaction calls this when the transaction is rolled back.
pub(crate) fn forget_ended_alerts() {
    if let Ok(mut g) = ledger().lock() {
        g.over.clear();
    }
}

async fn resolve_alert_key(pg_client: Option<&mut PgWireClient>, key: String) -> bool {
    let (had_active, known_over) = ledger()
        .lock()
        .map(|mut g| {
            g.last_digest.remove(&key);
            (g.last_seen.remove(&key).is_some(), g.over.contains(&key))
        })
        .unwrap_or((false, false));
    if !had_active && known_over {
        return false;
    }
    let alert_id = sha256_hex(&key)[..16].to_string();
    let Some(sql) = build_operational_alert_resolve_sql(&alert_id, &format_utc_rfc3339_now()) else {
        return false;
    };
    if execute_alert_pg_sql(pg_client, &sql).await.is_ok() {
        remember_over(key);
    }
    had_active
}

/// Ends the open alerts of one kind for which `is_over` returns true. It gets the alert ID and the
/// evidence digest.
pub(crate) async fn resolve_open_alerts(
    client: &mut PgWireClient,
    source: &str,
    alert_kind: &str,
    is_over: impl Fn(&str, &str) -> bool,
) -> Result<usize, String> {
    let open = client
        .simple_query(&format!(
            "SELECT value->>'alert_id', value->>'evidence_digest' FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' \
               AND value->>'surface' = {} AND value->>'category' = {} \
               AND COALESCE(value->>'state', 'open') IN ('open', 'acknowledged')",
            pg_quote_literal(source),
            pg_quote_literal(alert_kind)
        ))
        .await?;
    let cell = |row: &'_ Vec<Option<String>>, column: usize| row.get(column).cloned().flatten().unwrap_or_default();
    let ids = open.rows.iter().map(|row| (cell(row, 0), cell(row, 1))).filter(|(id, evidence)| is_over(id, evidence));
    let mut ended = 0;
    for (id, _) in ids {
        let Some(sql) = build_operational_alert_resolve_sql(&id, &format_utc_rfc3339_now()) else { continue };
        client.simple_query(&sql).await?;
        ended += 1;
        if let Ok(mut g) = ledger().lock() {
            let key = g.last_seen.keys().find(|key| sha256_hex(key)[..16] == *id).cloned();
            if let Some(key) = key {
                g.last_digest.remove(&key);
                g.last_seen.remove(&key);
            }
        }
    }
    Ok(ended)
}

/// Ends the alert that an older version raised for a resource without naming the condition, if its
/// title says that it is about this condition.
pub(crate) async fn retire_unconditional_alert(
    client: &mut PgWireClient,
    source: &str,
    alert_kind: &str,
    resource_id: &str,
    title: &str,
) {
    let key = dedup_key(source, alert_kind, resource_id, None);
    let checked = format!("{key}|{title}");
    if ledger().lock().map_or(true, |g| g.over.contains(&checked)) {
        return;
    }
    let sql = format!(
        "UPDATE state_kv SET value = value || jsonb_build_object('state', 'resolved', 'resolved_at', {}::text), \
             updated_at = NOW() \
         WHERE key = {} AND value->>'vector' = {} \
           AND COALESCE(value->>'state', 'open') IN ('open', 'acknowledged')",
        pg_quote_literal(&format_utc_rfc3339_now()),
        pg_quote_literal(&format!("runtime:operational-alert:{}", &sha256_hex(&key)[..16])),
        pg_quote_literal(title)
    );
    if client.simple_query(&sql).await.is_ok() {
        remember_over(checked);
    }
}

mod chat_channels;
mod stored_alert;
mod graph_mail;
pub(crate) use chat_channels::{chat_signal, split_fallbacks, takes_slack_blocks, telegram_request};
use chat_channels::{alert_text, chat_alert};
use fdai_adapter_cloud::alert_mail::chat::{slack_message, teams_card};
use fdai_contracts::telegram;
use fdai_adapter_cloud::alert_mail::{
    render_alert_mail, MailTiming, RenderedMail,
};
use graph_mail::{
    email_target, load_mail_settings, recent_mail_settings, relay_configured, send_timeout, send_to_target, MailSettings,
};

/// Resolves an open alert from durable state alone, so it also works after a restart when the
/// in-memory dedup ledger is empty. An alert that a person acknowledged ends too, because its condition is
/// over.
pub async fn resolve_persisted_operational_alert(
    client: &mut PgWireClient,
    source: &str,
    alert_kind: &str,
    resource_id: &str,
) -> Result<(), String> {
    let dedup_key = dedup_key(source, alert_kind, resource_id, None);
    let alert_id = sha256_hex(&dedup_key)[..16].to_string();
    let sql = build_operational_alert_resolve_sql(&alert_id, &format_utc_rfc3339_now())
        .ok_or_else(|| String::from("alert_id_invalid"))?;
    client.simple_query(&sql).await?;
    if let Ok(mut g) = ledger().lock() {
        g.last_digest.remove(&dedup_key);
        g.last_seen.remove(&dedup_key);
    }
    Ok(())
}

/// Extracts validated custom alert email from Console `settings:integrations:v1` JSON payload.
#[must_use]
pub fn extract_console_custom_email_from_json(raw: &str) -> Option<String> {
    let val = fdai_http_runtime::serde_json::from_str::<Value>(raw).ok()?;
    if val.get("email_mode").and_then(Value::as_str) != Some("custom") {
        return None;
    }
    let addr = val.get("custom_email").and_then(Value::as_str)?.trim();
    if addr.len() <= 254
        && !addr.chars().any(|c| c.is_control() || c.is_whitespace())
        && addr.contains('@')
        && addr.split('@').count() == 2
    {
        Some(addr.to_string())
    } else {
        None
    }
}

#[must_use]
pub fn build_alert_delivery_receipt_sql(
    delivery_id: &str,
    alert_id: &str,
    channel: &str,
    state: &str,
    outcome: &WebhookDispatchOutcome,
    scope_ref: &str,
    now_iso: &str,
) -> String {
    let kv_key = format!("runtime:alert-delivery:{delivery_id}");
    let kv_val = json!({
        "delivery_id": delivery_id,
        "alert_id": alert_id,
        "channel_kind": channel,
        "state": state,
        "attempt_count": 1,
        "scope_ref": scope_ref,
        "conversation_id": format!("alert:{alert_id}"),
        "http_status": outcome.http_status,
        "last_error_code": outcome.error_code.clone().unwrap_or_default(),
        "error_detail": outcome.error_detail.clone().unwrap_or_default(),
        "latency_ms": outcome.latency_ms,
        "duplicate_risk": false,
        "created_at": now_iso,
        "terminal_at": (state != "accepted").then_some(now_iso),
        "execution_authority": false,
        "secrets_exposed": false,
    });
    let k_q = pg_quote_literal(&kv_key);
    let v_q = pg_quote_literal(&kv_val.to_string());
    format!(
        "INSERT INTO state_kv (key, value, updated_at) VALUES ({k_q}, {v_q}::jsonb, NOW()) \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW();"
    )
}

#[must_use]
pub fn build_channel_breaker_upsert_sql(
    channel: &str,
    mode: &str,
    reason: &str,
    now_iso: &str,
) -> String {
    let clean_ch = match channel {
        "teams" | "slack" | "telegram" | "webhook" | "email" => channel,
        _ => "webhook",
    };
    let adapter_id = format!("adapter:{clean_ch}-primary");
    let kv_key = format!("runtime:alert-channel-breaker:{clean_ch}");
    let kv_val = json!({
        "adapter_id": adapter_id,
        "channel_kind": clean_ch,
        "mode": mode,
        "reason": reason,
        "updated_at": now_iso,
        "execution_authority": false,
        "secrets_exposed": false,
    });
    let k_q = pg_quote_literal(&kv_key);
    let v_q = pg_quote_literal(&kv_val.to_string());
    let upsert_kv = format!(
        "INSERT INTO state_kv (key, value, updated_at) VALUES ({k_q}, {v_q}::jsonb, NOW()) \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW();"
    );
    if matches!(clean_ch, "telegram" | "webhook" | "email") {
        // The conversation breaker table only admits web, Slack, and Teams.
        return upsert_kv;
    }
    let aid_q = pg_quote_literal(&adapter_id);
    let ch_q = pg_quote_literal(clean_ch);
    let mode_q = pg_quote_literal(mode);
    let reason_q = pg_quote_literal(reason);
    format!(
        "{upsert_kv} INSERT INTO conversation_adapter_breaker (adapter_id, channel_kind, mode, failure_timestamps, revision, updated_at, updated_by, reason) \
         VALUES ({aid_q}, {ch_q}, {mode_q}, '[]'::jsonb, 1, NOW(), 'core-alert-dispatcher', {reason_q}) \
         ON CONFLICT (adapter_id) DO UPDATE SET mode = EXCLUDED.mode, revision = conversation_adapter_breaker.revision + 1, updated_at = NOW(), updated_by = 'core-alert-dispatcher', reason = EXCLUDED.reason;"
    )
}

async fn post_webhook_bounded(url: &str, payload: &Value) -> WebhookDispatchOutcome {
    let started = Instant::now();
    let valid_url = match validate_outbound_webhook_url(url) {
        Ok(u) => u,
        Err(code) => {
            return WebhookDispatchOutcome {
                ok: false,
                http_status: None,
                error_code: Some(code.to_string()),
                error_detail: Some(code.to_string()),
                latency_ms: 0,
                permanent_client_error: true,
                not_sent: false,
            };
        }
    };
    let https = HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_only()
        .enable_http1()
        .build();
    let client = Client::builder(TokioExecutor::new()).build::<_, Full<Bytes>>(https);
    let Ok(req) = Request::builder()
        .method(Method::POST)
        .uri(&valid_url)
        .header(header::CONTENT_TYPE, "application/json; charset=utf-8")
        .header(header::USER_AGENT, "fdai-operational-alert-dispatcher/1.0")
        .body(Full::new(Bytes::from(payload.to_string())))
    else {
        return WebhookDispatchOutcome {
            ok: false,
            http_status: None,
            error_code: Some(String::from("webhook_request_build_failed")),
            error_detail: Some(String::from("Failed to construct outbound webhook HTTP request")),
            latency_ms: started.elapsed().as_millis() as u64,
            permanent_client_error: true,
            not_sent: false,
        };
    };
    match tokio::time::timeout(Duration::from_secs(WEBHOOK_TIMEOUT_SECS), client.request(req)).await
    {
        Ok(Ok(resp)) => {
            let status = resp.status().as_u16();
            let ok = resp.status().is_success();
            let body_text = match tokio::time::timeout(
                Duration::from_millis(1200),
                Limited::new(resp.into_body(), WEBHOOK_ERROR_BODY_LIMIT).collect(),
            )
            .await
            {
                Ok(Ok(collected)) => String::from_utf8_lossy(&collected.to_bytes()).to_string(),
                _ => String::new(),
            };
            let latency_ms = started.elapsed().as_millis() as u64;
            if ok {
                WebhookDispatchOutcome {
                    ok: true,
                    http_status: Some(status),
                    error_code: None,
                    error_detail: None,
                    latency_ms,
                    permanent_client_error: false,
                    not_sent: false,
                }
            } else {
                let (mut code, mut detail, permanent) = parse_webhook_error_body(status, &body_text);
                if valid_url.starts_with(telegram::API_BASE) {
                    if let Some(said) = telegram::failure(status, &body_text) {
                        (code, detail) = said;
                    }
                }
                WebhookDispatchOutcome {
                    ok: false,
                    http_status: Some(status),
                    error_code: Some(code),
                    error_detail: Some(detail),
                    latency_ms,
                    permanent_client_error: permanent,
                    not_sent: false,
                }
            }
        }
        Ok(Err(err)) => WebhookDispatchOutcome {
            ok: false,
            http_status: None,
            error_code: Some(String::from("webhook_transport_error")),
            error_detail: Some(err.to_string().chars().take(180).collect()),
            latency_ms: started.elapsed().as_millis() as u64,
            permanent_client_error: false,
            not_sent: false,
        },
        Err(_) => WebhookDispatchOutcome {
            ok: false,
            http_status: None,
            error_code: Some(String::from("webhook_timeout")),
            error_detail: Some(format!(
                "Outbound webhook request timed out after {WEBHOOK_TIMEOUT_SECS}s"
            )),
            latency_ms: started.elapsed().as_millis() as u64,
            permanent_client_error: false,
            not_sent: false,
        },
    }
}

async fn execute_alert_pg_sql(
    pg_client: Option<&mut PgWireClient>,
    sql: &str,
) -> Result<(), &'static str> {
    if let Some(client) = pg_client {
        return client
            .simple_query(sql)
            .await
            .map(|_| ())
            .map_err(|_| "alert_database_write_failed");
    }
    let dsn = std::env::var("FDAI_DATABASE_URL")
        .or_else(|_| std::env::var("FDAI_STATE_STORE_DSN"))
        .map_err(|_| "alert_database_unconfigured")?;
    let cfg = fdai_http_runtime::pg_adapter::PgConnectionConfig::from_dsn(dsn.trim())
        .map_err(|_| "alert_database_config_invalid")?;
    let mut client = PgWireClient::connect(&cfg)
        .await
        .map_err(|_| "alert_database_connection_failed")?;
    client
        .simple_query(sql)
        .await
        .map(|_| ())
        .map_err(|_| "alert_database_write_failed")
}

fn alert_delivery_id(channel: &str, binding: &str, alert_id: &str, now_secs: u64) -> String {
    format!("dlv-{channel}-{binding}-{alert_id}-{now_secs}")
}

pub async fn dispatch_operational_alert(
    pg_client: Option<&mut PgWireClient>,
    event: OperationalAlertEvent,
) -> AlertDeltaDecision {
    dispatch_alert(pg_client, event, AlertPart::Whole).await
}

/// Dispatches a security alert that must not be lost. `Err` means the Console has no record of it, so
/// the caller has to try again. Repeats are coalesced per `actor`, so a
/// second person acting on the same resource is a new alert, and a delivery that cannot be sent
/// now (webhook budget used up, channel breaker open, HTTP 429) is queued instead of dropped.
pub(crate) async fn dispatch_security_alert(
    pg_client: Option<&mut PgWireClient>,
    event: OperationalAlertEvent,
    actor: &str,
) -> Result<AlertDeltaDecision, &'static str> {
    dispatch_alert_checked(pg_client, event, AlertPart::Actor(actor)).await
}

/// Raises an alert about one of several conditions that a resource can have at the same time, such as
/// one metric. Each `condition` has its own alert, so a healthy metric cannot end the alert of another.
pub(crate) async fn dispatch_conditional_alert(
    client: Option<&mut PgWireClient>,
    event: OperationalAlertEvent,
    condition: &str,
) -> AlertDeltaDecision {
    dispatch_alert(client, event, AlertPart::Condition(condition)).await
}

/// What tells apart the alerts of one source, kind, and resource.
#[derive(Clone, Copy)]
enum AlertPart<'a> {
    Whole,
    Condition(&'a str),
    /// A security alert that must not be lost.
    Actor(&'a str),
}

/// ID of the alert of one condition.
pub(crate) fn conditional_alert_id(source: &str, alert_kind: &str, resource_id: &str, condition: &str) -> String {
    sha256_hex(&dedup_key(source, alert_kind, resource_id, Some(condition)))[..16].to_string()
}

/// ID of an alert that stands for a resource as a whole.
pub(crate) fn whole_alert_id(source: &str, alert_kind: &str, resource_id: &str) -> String {
    sha256_hex(&dedup_key(source, alert_kind, resource_id, None))[..16].to_string()
}

fn dedup_key(source: &str, alert_kind: &str, resource_id: &str, part: Option<&str>) -> String {
    let parts = [source, alert_kind, resource_id].into_iter().chain(part.filter(|part| !part.trim().is_empty()));
    parts.map(|part| part.trim().to_ascii_lowercase()).collect::<Vec<_>>().join("|")
}

/// ID of the alert of an event. `part` is empty for an alert that stands for the resource as a whole.
pub(crate) fn alert_id(event: &OperationalAlertEvent, part: &str) -> String {
    sha256_hex(&alert_dedup_key(event, Some(part)))[..16].to_string()
}

/// Lets the next dispatch of this alert send a message at once.
pub(crate) fn forget_sent_alert(event: &OperationalAlertEvent, part: &str) {
    let key = alert_dedup_key(event, Some(part));
    if let Ok(mut guard) = ledger().lock() {
        guard.last_seen.remove(&key);
        guard.last_digest.remove(&key);
    }
}

fn alert_dedup_key(event: &OperationalAlertEvent, part: Option<&str>) -> String {
    dedup_key(&event.source, &event.alert_kind, &event.resource_id, part)
}

pub(crate) mod alert_desks;
mod alert_digest;
mod alert_exceptions;
pub(crate) mod alert_mutes;
mod amended_alerts;
mod approval_notices;
mod unanswered_alerts;
mod incident_shares;
pub(crate) use amended_alerts::{amend_security_alert, forget_told_alert, reopen_security_alert};
pub(crate) mod change_alerts;
mod shared_message;
mod standing_alerts;
pub(crate) use standing_alerts::note_lasting;
pub(crate) use shared_message::{record_security_alert, send_security_alert};
mod finding_delivery;
use finding_delivery::defer_delivery;
pub(crate) use finding_delivery::{
    enqueue_finding_deliveries, ensure_delivery_worker, record_committed_finding_alert,
    spawn_finding_delivery_worker,
};

async fn dispatch_alert(
    pg_client: Option<&mut PgWireClient>,
    event: OperationalAlertEvent,
    part: AlertPart<'_>,
) -> AlertDeltaDecision {
    // The failure is logged; these alerts are raised again while their cause lasts.
    dispatch_alert_checked(pg_client, event, part).await.unwrap_or(AlertDeltaDecision::EmitFirst)
}

/// Notes the work of people on the resource in the stored alert. Both values are quoted literals.
fn planned_work_sql(alert_id: &str, work: &Value) -> String {
    if work.as_array().is_none_or(Vec::is_empty) {
        return String::new();
    }
    let key = pg_quote_literal(&format!("runtime:operational-alert:{alert_id}"));
    let work = pg_quote_literal(&json!({"planned_work": work}).to_string());
    format!(" UPDATE state_kv SET value = value || {work}::jsonb WHERE key = {key};")
}

/// Stores the alert for the Console. A process that has no database at all has nothing to fail.
async fn store_alert(
    pg_client: Option<&mut PgWireClient>,
    alert_id: &str,
    event: &OperationalAlertEvent,
) -> Result<(), &'static str> {
    let mut persist_sql = build_operational_alert_persist_sql(alert_id, event);
    let work = recent_mail_settings().await.planned_work(&event.resource_id);
    persist_sql.push_str(&planned_work_sql(alert_id, &work));
    match execute_alert_pg_sql(pg_client, &persist_sql).await {
        Err("alert_database_unconfigured") | Ok(()) => Ok(()),
        Err(code) => {
            eprintln!("[operational-alert-dispatcher] alert={alert_id} stage=console_persist code={code}");
            Err(code)
        }
    }
}

/// The ID of the alert, and whether its message is new or a repeat.
fn admit_alert(event: &OperationalAlertEvent, part: Option<&str>, now_secs: u64) -> (String, AlertDeltaDecision) {
    let dedup_key = alert_dedup_key(event, part);
    let alert_id = sha256_hex(&dedup_key)[..16].to_string();
    let decision = if let Ok(mut guard) = ledger().lock() {
        let prev = guard.last_seen.get(&dedup_key).copied();
        let prev_digest = guard.last_digest.get(&dedup_key).map(String::as_str);
        let dec = evaluate_alert_delta_gate_with_digest(
            prev,
            prev_digest,
            now_secs,
            event.severity,
            &event.evidence_digest,
            ALERT_COOLDOWN_SECS,
            STEADY_STATE_COOLDOWN_SECS,
        );
        if dec == AlertDeltaDecision::SuppressCooldown {
            guard.total_suppressed = guard.total_suppressed.saturating_add(1);
        } else {
            if guard.last_seen.len() >= MAX_DEDUP_KEYS && !guard.last_seen.contains_key(&dedup_key) {
                if let Some(evicted) = evict_oldest_dedup_key(&mut guard.last_seen) {
                    guard.last_digest.remove(&evicted);
                }
            }
            guard.over.remove(&dedup_key);
            guard.last_seen.insert(dedup_key.clone(), (now_secs, event.severity));
            guard
                .last_digest
                .insert(dedup_key, event.evidence_digest.clone());
            guard.total_emitted = guard.total_emitted.saturating_add(1);
        }
        dec
    } else {
        AlertDeltaDecision::EmitFirst
    };
    (alert_id, decision)
}

async fn dispatch_alert_checked(
    mut pg_client: Option<&mut PgWireClient>,
    event: OperationalAlertEvent,
    part: AlertPart<'_>,
) -> Result<AlertDeltaDecision, &'static str> {
    let (deferrable, part) = match part {
        AlertPart::Whole => (false, None),
        AlertPart::Condition(condition) => (false, Some(condition)),
        AlertPart::Actor(actor) => (true, Some(actor)),
    };
    let now_secs = current_unix_secs();
    let (alert_id, decision) = admit_alert(&event, part, now_secs);
    if decision == AlertDeltaDecision::SuppressCooldown {
        // A second act in the same minutes sends no second message, but the Console shows it.
        if deferrable {
            store_alert(pg_client.as_deref_mut(), &alert_id, &event).await?;
            is_muted(pg_client, &alert_id, &event).await;
        }
        return Ok(decision);
    }

    let is_told = standing_alerts::is_told(pg_client.as_deref_mut(), &alert_id, &event).await;
    let stored = store_alert(pg_client.as_deref_mut(), &alert_id, &event).await;

    if is_told {
        remember_recent(alert_id, event, decision, false);
        return stored.map(|()| decision);
    }
    if is_muted(pg_client.as_deref_mut(), &alert_id, &event).await {
        // The next one after the end of the mute is told at once.
        forget_sent_alert(&event, part.unwrap_or_default());
        remember_recent(alert_id, event, decision, false);
        return stored.map(|()| decision);
    }
    let webhook_ok = send_alert(pg_client, &alert_id, &event, deferrable, now_secs).await;
    remember_recent(alert_id, event, decision, webhook_ok);
    stored.map(|()| decision)
}

/// Whether a person muted the message of this alert. Without a database nothing is muted.
async fn is_muted(pg_client: Option<&mut PgWireClient>, alert_id: &str, event: &OperationalAlertEvent) -> bool {
    match pg_client {
        Some(client) => alert_mutes::keeps_quiet(client, alert_id, event).await,
        None => false,
    }
}

/// Sends one message to every channel that is set up. `true` when a channel accepted it.
async fn send_alert(
    mut pg_client: Option<&mut PgWireClient>,
    alert_id: &str,
    event: &OperationalAlertEvent,
    deferrable: bool,
    now_secs: u64,
) -> bool {
    let kind_key = format!(
        "{}|{}",
        event.source.trim().to_ascii_lowercase(),
        event.alert_kind.trim().to_ascii_lowercase()
    );
    let mut webhook_ok = false;
    let mut dispatch_targets = collect_alert_targets(alert_id, event).await;
    // The mail settings decide about mail. Every other channel carries high and critical alerts only.
    dispatch_targets.retain(|target| target.0 == "email" || event.severity >= AlertSeverity::High);
    if !dispatch_targets.is_empty() {
        // Only an alert that goes somewhere uses the budget, so the others cannot hold it up.
        let within_budget = ledger().lock().map_or(true, |mut guard| {
            if deferrable {
                take_burst_slot(&mut guard, &kind_key, event.severity, now_secs)
            } else {
                check_and_record_burst_gate(&mut guard, &kind_key, event.severity, now_secs)
            }
        });
        for target in dispatch_targets {
            // Someone chose to get this alert by mail at once, so a mail waits instead of being dropped.
            let deferrable = deferrable || target.0 == "email";
            if !within_budget {
                if !deferrable {
                    continue;
                }
                // Without a queue the Console record is missing too, so over budget beats lost.
                if defer_delivery(alert_id, event, &target, now_secs).await {
                    continue;
                }
            }
            let (channel, binding, url, payload) = &target;
            let (channel, binding) = (*channel, *binding);
            let circuit_open = ledger()
                .lock()
                .map(|mut g| is_channel_circuit_open(&mut g, channel, now_secs))
                .unwrap_or(false);
            if circuit_open {
                if deferrable {
                    defer_delivery(alert_id, event, &target, now_secs).await;
                }
                continue;
            }
            let outcome = send_to_target(url, payload).await;
            let now_iso = format_utc_rfc3339_now();
            let retry_later = outcome.http_status == Some(429)
                || (outcome.not_sent && !outcome.permanent_client_error);
            if deferrable && retry_later {
                defer_delivery(alert_id, event, &target, now_secs).await;
            }
            if outcome.ok {
                webhook_ok = true;
            } else {
                eprintln!(
                    "[operational-alert-dispatcher] channel={} alert={} http={:?} code={} latency_ms={} detail={}",
                    channel,
                    alert_id,
                    outcome.http_status,
                    outcome.error_code.as_deref().unwrap_or("unknown"),
                    outcome.latency_ms,
                    outcome.error_detail.as_deref().unwrap_or("")
                );
            }
            let (breaker_mode, breaker_reason) = ledger()
                .lock()
                .map(|mut g| record_channel_outcome(&mut g, channel, &outcome, now_secs, &now_iso))
                .unwrap_or_else(|_| (String::from("closed"), String::from("ledger_poisoned")));
            let delivery_id = alert_delivery_id(channel, binding, alert_id, now_secs);
            let delivery_state = if outcome.ok { "accepted" } else { "failed" };
            let receipt_sql = build_alert_delivery_receipt_sql(
                &delivery_id,
                alert_id,
                channel,
                delivery_state,
                &outcome,
                &event.subscription_id,
                &now_iso,
            );
            let breaker_sql =
                build_channel_breaker_upsert_sql(channel, &breaker_mode, &breaker_reason, &now_iso);
            let combined_sql = format!("{receipt_sql} {breaker_sql}");
            if let Err(code) = execute_alert_pg_sql(pg_client.as_deref_mut(), &combined_sql).await {
                eprintln!("[operational-alert-dispatcher] alert={alert_id} delivery={delivery_id} stage=receipt_persist code={code}");
            }
        }
    }
    webhook_ok
}

fn remember_recent(alert_id: String, event: OperationalAlertEvent, decision: AlertDeltaDecision, webhook_ok: bool) {
    let decision_label = match decision {
        AlertDeltaDecision::EmitFirst => "emit_first",
        AlertDeltaDecision::EmitEscalated => "emit_escalated",
        AlertDeltaDecision::EmitCooldownExpired => "emit_cooldown_expired",
        AlertDeltaDecision::SuppressCooldown => "suppress_cooldown",
    };
    if let Ok(mut guard) = ledger().lock() {
        if guard.recent.len() >= MAX_RECENT_ALERTS {
            guard.recent.pop_front();
        }
        guard.recent.push_back(StoredOperationalAlert {
            alert_id,
            event,
            decision: decision_label,
            webhook_dispatched: webhook_ok,
            acknowledged: false,
            recorded_at: format_utc_rfc3339_now(),
        });
    }
}

type AlertTarget = (&'static str, &'static str, String, Value);

async fn collect_alert_targets(alert_id: &str, event: &OperationalAlertEvent) -> Vec<AlertTarget> {
    let settings = recent_mail_settings().await;
    let console_url =
        build_console_alert_deep_link(console_base(&settings).as_deref(), alert_id, event);
    let webhook_payload = json!({
        "text": format!(
            "[FDAI {}] {} ({}) — {} | target={} | detail={}",
            event.severity.as_str().to_ascii_uppercase(),
            event.title,
            event.alert_kind,
            event.summary,
            event.resource_id,
            console_url
        ),
        "alert_id": alert_id,
        "severity": event.severity.as_str(),
        "source": event.source,
        "alert_kind": event.alert_kind,
        "resource_id": event.resource_id,
        "recommended_guard": event.recommended_guard,
        "console_url": console_url,
        "observed_at": event.observed_at,
        "execution_authority": false,
    });
    let chat = chat_alert(alert_id, event, &console_url, &settings);
    let mut seen_urls = std::collections::BTreeSet::<String>::new();
    let mut dispatch_targets = Vec::new();
    for (env_key, channel, binding) in [
        ("FDAI_ALERT_WEBHOOK_URL", "webhook", "default"),
        ("FDAI_SLACK_OPS_WEBHOOK_URL", "slack", "ops"),
        ("FDAI_SLACK_WEBHOOK_URL", "slack", "default"),
    ] {
        if let Ok(raw_url) = fdai_contracts::runtime_settings::var(env_key) {
            let trimmed = raw_url.trim().to_string();
            if !trimmed.is_empty() && seen_urls.insert(trimmed.clone()) {
                let payload = if takes_slack_blocks(&trimmed) {
                    slack_message(&chat)
                } else if crate::realtime_admin_alert_bridge::is_teams_webhook_url(&trimmed) {
                    teams_card(&chat)
                } else {
                    webhook_payload.clone()
                };
                dispatch_targets.push((channel, binding, trimmed, payload));
            }
        }
    }
    for (env_key, binding) in [
        ("FDAI_TEAMS_OPS_ENDPOINT", "ops"),
        ("FDAI_TEAMS_WEBHOOK_URL", "default"),
    ] {
        if let Ok(teams_url) = fdai_contracts::runtime_settings::var(env_key) {
            let trimmed = teams_url.trim().to_string();
            if !trimmed.is_empty() && seen_urls.insert(trimmed.clone()) {
                dispatch_targets.push(("teams", binding, trimmed, teams_card(&chat)));
            }
        }
    }
    if let Some((url, chat_id)) = telegram::alert_destination() {
        let (url, body) = telegram_request(&chat, &url, &chat_id);
        dispatch_targets.push(("telegram", "default", url, body));
    }
    match instant_mail(alert_id, event, &console_url, &settings) {
        Ok(target) => dispatch_targets.extend(target.filter(|t| seen_urls.insert(t.2.clone()))),
        Err(code) => {
            eprintln!("[operational-alert-dispatcher] channel=email alert={alert_id} code={code}");
        }
    }
    let on_call = unanswered_alerts::on_call_target(alert_id, event, &console_url, &settings, &dispatch_targets);
    dispatch_targets.extend(on_call);
    dispatch_targets
}

/// The mail for this one alert, if its severity is set to leave at once.
fn instant_mail(
    alert_id: &str,
    event: &OperationalAlertEvent,
    console_url: &str,
    settings: &MailSettings,
) -> Result<Option<AlertTarget>, &'static str> {
    let severity = event.severity.as_str();
    if event.source == standing_alerts::SOURCE {
        // The mail has the same list in its digest.
        return Ok(None);
    }
    // That somebody muted alerts must reach everybody who gets any alert by mail.
    // So must an incident that an operator shares.
    let is_notice = matches!(event.source.as_str(), alert_mutes::SOURCE | incident_shares::SOURCE | approval_notices::SOURCE)
        && !settings.levels.are_all_off();
    if settings.levels.timing(severity) != MailTiming::Now && !is_notice {
        return Ok(None);
    }
    let mail = render_event(alert_id, event, console_url, settings);
    email_target(alert_id, severity, &mail, console_url, settings)
}

async fn require_alert_operator(
    headers: &HeaderMap,
    required: &[OperatorRole],
) -> Result<(), (StatusCode, Json<Value>)> {
    let auth = OperatorAuthenticator::from_env_for_request().await.map_err(|err| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"status": "auth_unavailable", "execution_authority": false, "error": err})),
        )
    })?;
    let hdr = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok());
    auth.require_any(hdr, required)
        .await
        .map(|_| ())
        .map_err(|err| {
            let code = match err {
                AuthError::Unauthenticated(_) => StatusCode::UNAUTHORIZED,
                AuthError::Forbidden(_) => StatusCode::FORBIDDEN,
            };
            (code, Json(json!({"status": "denied", "execution_authority": false, "error": err.message()})))
        })
}

pub fn build_operational_alert_routes() -> Router {
    Router::new()
        .route(
            "/internal/alerts/status",
            get(|| async {
                let check_env = |k: &str| {
                    fdai_contracts::runtime_settings::var(k)
                        .ok()
                        .is_some_and(|v| validate_outbound_webhook_url(&v).is_ok())
                };
                let slack_configured =
                    check_env("FDAI_SLACK_OPS_WEBHOOK_URL") || check_env("FDAI_SLACK_WEBHOOK_URL");
                let teams_configured =
                    check_env("FDAI_TEAMS_OPS_ENDPOINT") || check_env("FDAI_TEAMS_WEBHOOK_URL");
                let mail = graph_mail::status().await;
                let email_configured = if relay_configured() {
                    check_env("FDAI_EMAIL_WEBHOOK_URL")
                } else {
                    mail.ready
                };
                let telegram_configured = telegram::alert_destination().is_some();
                let webhook_configured = check_env("FDAI_ALERT_WEBHOOK_URL")
                    || slack_configured
                    || teams_configured
                    || telegram_configured
                    || email_configured;
                let console_url_configured = console_base(&load_mail_settings().await).is_some();
                let snap = ledger()
                    .lock()
                    .map(|g| {
                        json!({
                            "status": "ready",
                            "notify_channel": OPERATIONAL_ALERT_NOTIFY_CHANNEL,
                            "cooldown_secs": ALERT_COOLDOWN_SECS,
                            "steady_state_cooldown_secs": STEADY_STATE_COOLDOWN_SECS,
                            "burst_window_secs": BURST_WINDOW_SECS,
                            "burst_max_per_kind": BURST_MAX_PER_KIND,
                            "burst_max_global": BURST_MAX_GLOBAL,
                            "max_dedup_keys": MAX_DEDUP_KEYS,
                            "webhook_configured": webhook_configured,
                            "slack_configured": slack_configured,
                            "teams_configured": teams_configured,
                            "telegram_configured": telegram_configured,
                            "email_configured": email_configured,
                            "email_transport": mail.transport,
                            "email_settings_error": mail.settings_error,
                            "console_public_url_configured": console_url_configured,
                            "secrets_exposed": false,
                            "execution_authority": false,
                            "total_emitted": g.total_emitted,
                            "total_suppressed": g.total_suppressed,
                            "total_burst_suppressed": g.total_burst_suppressed,
                            "total_deferred": g.total_deferred,
                            "total_webhook_ok": g.total_webhook_ok,
                            "total_webhook_failed": g.total_webhook_failed,
                            "total_webhook_circuit_skipped": g.total_webhook_circuit_skipped,
                            "last_webhook_channel": g.last_webhook_channel,
                            "last_webhook_http_status": g.last_webhook_http_status,
                            "last_webhook_error_code": g.last_webhook_error_code,
                            "last_webhook_error": g.last_webhook_error,
                            "last_webhook_failed_at": g.last_webhook_failed_at,
                            "channel_breakers": g.channel_circuits,
                            "recent_count": g.recent.len(),
                        })
                    })
                    .unwrap_or_else(|_| {
                        json!({
                            "status": "ready",
                            "notify_channel": OPERATIONAL_ALERT_NOTIFY_CHANNEL,
                            "secrets_exposed": false,
                            "execution_authority": false,
                        })
                    });
                (StatusCode::OK, Json(snap))
            }),
        )
        .route(
            "/internal/alerts/recent",
            get(|headers: HeaderMap| async move {
                if let Err(resp) = require_alert_operator(
                    &headers,
                    &[OperatorRole::Reader, OperatorRole::Contributor, OperatorRole::Approver, OperatorRole::Owner],
                )
                .await
                {
                    return resp.into_response();
                }
                let mut items: Vec<Value> = ledger()
                    .lock()
                    .map(|g| g.recent.iter().rev().filter_map(|x| fdai_http_runtime::serde_json::to_value(x).ok()).collect())
                    .unwrap_or_default();
                if items.is_empty() {
                    if let Ok(dsn) = std::env::var("FDAI_DATABASE_URL").or_else(|_| std::env::var("FDAI_STATE_STORE_DSN")) {
                        if let Ok(cfg) = fdai_http_runtime::pg_adapter::PgConnectionConfig::from_dsn(dsn.trim()) {
                            if let Ok(mut c) = PgWireClient::connect(&cfg).await {
                                let sql = "SELECT value::text FROM state_kv \
                                           WHERE key LIKE 'runtime:operational-alert:%' \
                                           ORDER BY updated_at DESC LIMIT 32";
                                if let Ok(qr) = c.simple_query(sql).await {
                                    for r in qr.rows {
                                        if let Some(raw) = r.first().and_then(|v| v.as_deref()) {
                                            if let Ok(v) = fdai_http_runtime::serde_json::from_str::<Value>(raw) {
                                                items.push(v);
                                            }
                                        }
                                    }
                                }
                                let _ = c.terminate().await;
                            }
                        }
                    }
                }
                (StatusCode::OK, Json(json!({"items": items, "execution_authority": false}))).into_response()
            }),
        )
        .route(
            "/internal/alerts/ack",
            post(|headers: HeaderMap, Json(body): Json<Value>| async move {
                if let Err(resp) = require_alert_operator(
                    &headers,
                    &[OperatorRole::Contributor, OperatorRole::Approver, OperatorRole::Owner],
                )
                .await
                {
                    return resp.into_response();
                }
                let target_id = body.get("alert_id").and_then(Value::as_str).unwrap_or("").trim();
                let mut found = false;
                if !target_id.is_empty() {
                    if let Ok(mut g) = ledger().lock() {
                        for item in &mut g.recent {
                            if item.alert_id == target_id {
                                item.acknowledged = true;
                                found = true;
                            }
                        }
                    }
                    if let Some(ack_sql) = build_operational_alert_ack_sql(target_id, &format_utc_rfc3339_now()) {
                        if let Ok(dsn) = std::env::var("FDAI_DATABASE_URL").or_else(|_| std::env::var("FDAI_STATE_STORE_DSN")) {
                            if let Ok(cfg) = fdai_http_runtime::pg_adapter::PgConnectionConfig::from_dsn(dsn.trim()) {
                                if let Ok(mut c) = PgWireClient::connect(&cfg).await {
                                    if c.simple_query(&ack_sql).await.is_ok() {
                                        found = true;
                                    }
                                    let _ = c.terminate().await;
                                }
                            }
                        }
                    }
                }
                (StatusCode::OK, Json(json!({"acknowledged": found, "alert_id": target_id, "execution_authority": false}))).into_response()
            }),
        )
        .route("/internal/alerts/mail-check", post(graph_mail::check_route))
        .layer(DefaultBodyLimit::max(64 * 1024))
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_adapter_cloud::alert_mail::MailLang;

    #[test]
    fn webhook_url_rejects_disguised_local_lookalike_hosts() {
        assert!(validate_outbound_webhook_url("https://hooks.slack.com/services/T/B/x").is_ok());
        for bad in [
            "https://2130706433/hook",
            "https://0x7f.0.0.1/hook",
            "https://127.1/hook",
            "https://localhost./hook",
            "https://[::ffff:127.0.0.1]/hook",
        ] {
            assert_eq!(validate_outbound_webhook_url(bad), Err("webhook_ssrf_host_blocked"), "{bad}");
        }
    }

    #[test]
    fn console_base_url_rejects_local_lookalike_hosts() {
        for ok in ["https://console.example.com/", "http://127.0.0.1:5290", "http://localhost"] {
            assert!(sanitize_console_base_url(ok).is_some(), "{ok}");
        }
        for bad in ["http://127.0.0.1.evil.example", "http://localhost.evil.example", "http://127.0.0.1@evil.example"] {
            assert!(sanitize_console_base_url(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn simultaneous_receipts_for_distinct_bindings_of_the_same_channel_do_not_collide() {
        let alert = "alert-test";
        for channel in ["slack", "teams", "telegram"] {
            let ops = alert_delivery_id(channel, "ops", alert, 1000);
            let default = alert_delivery_id(channel, "default", alert, 1000);
            assert_ne!(ops, default);
            assert_eq!(ops, alert_delivery_id(channel, "ops", alert, 1000));
        }
    }

    #[test]
    fn telegram_keeps_its_own_breaker_outside_the_conversation_table() {
        let sql = build_channel_breaker_upsert_sql("telegram", "open", "telegram_chat_not_found", "2026-01-01T00:00:00Z");
        assert!(sql.contains("runtime:alert-channel-breaker:telegram"));
        assert!(!sql.contains("conversation_adapter_breaker"));
    }

    #[test]
    fn provider_acceptance_does_not_close_the_delivery_receipt() {
        let outcome = WebhookDispatchOutcome {
            ok: true,
            http_status: Some(202),
            error_code: None,
            error_detail: None,
            latency_ms: 10,
            permanent_client_error: false,
            not_sent: false,
        };
        let sql = build_alert_delivery_receipt_sql(
            "delivery-test",
            "alert-test",
            "teams",
            "accepted",
            &outcome,
            "scope-test",
            "2026-01-01T00:00:00Z",
        );
        assert!(sql.contains(r#""state":"accepted""#));
        assert!(sql.contains(r#""terminal_at":null"#));
    }

    #[test]
    fn alert_delta_gate_suppresses_repeats_and_immediately_emits_escalations() {
        assert_eq!(evaluate_alert_delta_gate(None, 1000, AlertSeverity::Medium, 300), AlertDeltaDecision::EmitFirst);
        assert_eq!(
            evaluate_alert_delta_gate(Some((1000, AlertSeverity::Medium)), 1120, AlertSeverity::Medium, 300),
            AlertDeltaDecision::SuppressCooldown
        );
        assert_eq!(
            evaluate_alert_delta_gate(Some((1000, AlertSeverity::Medium)), 1005, AlertSeverity::High, 300),
            AlertDeltaDecision::EmitEscalated
        );
        assert_eq!(
            evaluate_alert_delta_gate(Some((1000, AlertSeverity::Medium)), 1301, AlertSeverity::Medium, 300),
            AlertDeltaDecision::EmitCooldownExpired
        );
    }

    #[test]
    fn outbound_webhook_validator_enforces_https_and_blocks_ssrf_targets() {
        assert!(validate_outbound_webhook_url("https://hooks.slack.com/services/T00/B00/XXX").is_ok());
        assert!(validate_outbound_webhook_url("http://hooks.slack.com/services/T00/B00/XXX").is_err());
        assert!(validate_outbound_webhook_url("https://169.254.169.254/metadata").is_err());
        assert!(validate_outbound_webhook_url("https://127.0.0.1:8080/hook").is_err());
        assert!(validate_outbound_webhook_url("https://user:pass@hooks.example.com/a").is_err());
        assert!(validate_outbound_webhook_url("https://172.16.0.1/hook").is_err());
        assert!(validate_outbound_webhook_url("https://172.31.255.1/hook").is_err());
        assert!(validate_outbound_webhook_url("https://[fe80::1]/hook").is_err());
        assert!(validate_outbound_webhook_url("https://[fd12:3456::1]:8443/hook").is_err());
        assert!(validate_outbound_webhook_url("https://[::1]:8443/hook").is_err());
    }

    #[test]
    fn operational_alert_sql_upserts_kv_and_notifies_pg_channel() {
        let ev = OperationalAlertEvent {
            source: String::from("temporal_causal_worker"),
            alert_kind: String::from("two_layer_rca"),
            severity: AlertSeverity::High,
            subscription_id: String::from("scope-1"),
            resource_id: String::from("scope-1/vm-a"),
            title: String::from("Root cause identified"),
            summary: String::from("cpu_saturation -> latency_degradation"),
            recommended_guard: Some(String::from("azure_capacity_watermark_and_autoscale_guard")),
            evidence_digest: String::from("sha256:0000"),
            observed_at: String::from("2026-12-09T01:00:00Z"),
        };
        let sql = build_operational_alert_persist_sql("abc1234567890def", &ev);
        assert!(sql.contains("runtime:operational-alert:abc1234567890def"));
        assert!(sql.contains("pg_notify('fdai_operational_alerts'"));
        assert!(sql.contains("\"execution_authority\":false"));
        assert!(sql.contains("COALESCE(state_kv.value->>'state', 'open') = 'acknowledged'"));

        let ack_sql = build_operational_alert_ack_sql("abc1234567890def", "2026-12-09T01:05:00Z").unwrap();
        assert!(ack_sql.contains("\"acknowledged\""));
        assert!(ack_sql.contains("runtime:operational-alert:abc1234567890def"));
        assert!(build_operational_alert_ack_sql("bad;sql", "2026-12-09T01:05:00Z").is_none());

        let res_sql = build_operational_alert_resolve_sql("abc1234567890def", "2026-12-09T01:10:00Z").unwrap();
        assert!(res_sql.contains("\"resolved\""));
        assert!(res_sql.contains("COALESCE(value->>'state', 'open') IN ('open', 'acknowledged')"));
    }

    #[test]
    fn console_deep_link_routes_security_cost_governance_and_live_alerts() {
        let base_ev = OperationalAlertEvent {
            source: String::from("shield"),
            alert_kind: String::from("nsg_risky_port"),
            severity: AlertSeverity::Critical,
            subscription_id: String::from("scope-1"),
            resource_id: String::from("scope-1/nsg-prod"),
            title: String::from("Public SSH exposed"),
            summary: String::from("0.0.0.0/0 -> 22"),
            recommended_guard: Some(String::from("restrict_nsg_source")),
            evidence_digest: String::from("sha256:1111"),
            observed_at: String::from("2026-12-11T00:00:00Z"),
        };
        assert_eq!(
            build_console_alert_deep_link(Some("https://console.example.com/"), "alt01", &base_ev),
            "https://console.example.com/operations/vulnerability-risk?alert=alt01"
        );
        let mut cost_ev = base_ev.clone();
        cost_ev.alert_kind = String::from("cost_anomaly_spike");
        assert_eq!(
            build_console_alert_deep_link(None, "alt02", &cost_ev),
            "/overview/cost-governance?alert=alt02"
        );
        let mut gov_ev = base_ev.clone();
        gov_ev.alert_kind = String::from("unauthorized_change");
        assert_eq!(
            build_console_alert_deep_link(Some("http://evil.example.com"), "alt03", &gov_ev),
            "/operations/change-calendar?alert=alt03"
        );
        let card = teams_card(&chat_alert(
            "alt01",
            &base_ev,
            "https://console.example.com/operations/vulnerability-risk?alert=alt01",
            &MailSettings::speaking(MailLang::En),
        ));
        assert_eq!(card["execution_authority"], json!(false));
        assert_eq!(
            card["attachments"][0]["content"]["actions"][0]["url"],
            json!("https://console.example.com/operations/vulnerability-risk?alert=alt01")
        );
        let link = "https://console.example.com/operations/vulnerability-risk?alert=alt01";
        let mail = render_event("alt01", &base_ev, link, &MailSettings::speaking(MailLang::En));
        let to = [String::from("oncall@example.com")];
        let email = email_payload("alt01", base_ev.severity.as_str(), &mail, link, &to);
        assert!(email["body_html"].as_str().is_some_and(|html| html.contains(
            "href=\"https://console.example.com/operations/vulnerability-risk?alert=alt01\""
        )));
        assert_eq!(email["execution_authority"], json!(false));
        assert_eq!(email["to"][0], json!("oncall@example.com"));
    }

    #[test]
    fn a_saved_console_address_makes_the_mail_link_work() {
        let settings = |origin: &str| {
            let mut settings = MailSettings::default();
            settings.console_origin = Some(origin.to_string());
            settings
        };
        assert_eq!(
            console_base(&settings("https://console.example.com/")).as_deref(),
            Some("https://console.example.com")
        );
        assert_eq!(console_base(&settings("http://console.example.com")), None);
        assert_eq!(console_base(&MailSettings::default()), None);
    }

    #[test]
    fn dedup_ledger_evicts_oldest_timestamp_not_lexicographical_first() {
        let mut map = BTreeMap::new();
        map.insert(String::from("aaa|first"), (2000, AlertSeverity::High));
        map.insert(String::from("zzz|oldest"), (1000, AlertSeverity::Medium));
        map.insert(String::from("mmm|newest"), (3000, AlertSeverity::Critical));
        let evicted = evict_oldest_dedup_key(&mut map);
        assert_eq!(evicted.as_deref(), Some("zzz|oldest"));
        assert!(map.contains_key("aaa|first"));
        assert!(map.contains_key("mmm|newest"));
    }

    #[test]
    fn console_custom_email_extractor_validates_mode_and_blocks_injection() {
        assert_eq!(
            extract_console_custom_email_from_json(r#"{"email_mode":"custom","custom_email":"ops@example.com"}"#).as_deref(),
            Some("ops@example.com")
        );
        assert!(extract_console_custom_email_from_json(r#"{"email_mode":"login","custom_email":"ops@example.com"}"#).is_none());
        assert!(extract_console_custom_email_from_json(r#"{"email_mode":"custom","custom_email":"ops@example.com\nBcc:evil@x.com"}"#).is_none());
    }

    #[test]
    fn digest_gate_suppresses_steady_state_repeats_and_emits_on_change_or_escalation() {
        assert_eq!(
            evaluate_alert_delta_gate_with_digest(
                Some((1000, AlertSeverity::High)),
                Some("digest-a"),
                1600,
                AlertSeverity::High,
                "digest-a",
                300,
                3600,
            ),
            AlertDeltaDecision::SuppressCooldown
        );
        assert_eq!(
            evaluate_alert_delta_gate_with_digest(
                Some((1000, AlertSeverity::High)),
                Some("digest-a"),
                1600,
                AlertSeverity::High,
                "digest-b",
                300,
                3600,
            ),
            AlertDeltaDecision::EmitCooldownExpired
        );
        assert_eq!(
            evaluate_alert_delta_gate_with_digest(
                Some((1000, AlertSeverity::High)),
                Some("digest-a"),
                1050,
                AlertSeverity::Critical,
                "digest-a",
                300,
                3600,
            ),
            AlertDeltaDecision::EmitEscalated
        );
    }

    #[test]
    fn security_alerts_are_coalesced_per_actor_and_others_per_resource() {
        let ev = OperationalAlertEvent {
            source: String::from("mandatory_monitoring_observer"),
            alert_kind: String::from("fdai.mon.ex-01"),
            severity: AlertSeverity::Critical,
            subscription_id: String::new(),
            resource_id: String::from("entra:tenant"),
            title: String::from("t"),
            summary: String::from("s"),
            recommended_guard: None,
            evidence_digest: String::from("d"),
            observed_at: String::from("2026-01-01T00:00:00Z"),
        };
        let first = alert_dedup_key(&ev, Some("first@example.com"));
        assert_ne!(first, alert_dedup_key(&ev, Some("second@example.com")));
        assert_eq!(first, alert_dedup_key(&ev, Some(" First@Example.com ")));
        // `resolve_operational_alert` rebuilds the actor-less key, so it must stay unchanged.
        let plain = "mandatory_monitoring_observer|fdai.mon.ex-01|entra:tenant";
        assert_eq!(alert_dedup_key(&ev, None), plain);
        assert_eq!(alert_dedup_key(&ev, Some("")), plain);
    }

    #[test]
    fn burst_gate_and_permanent_4xx_circuit_breaker_suppress_storms() {
        let mut l = AlertDispatcherLedger::default();
        assert!(check_and_record_burst_gate(&mut l, "obs|unavail", AlertSeverity::High, 1000));
        assert!(check_and_record_burst_gate(&mut l, "obs|unavail", AlertSeverity::High, 1001));
        assert!(check_and_record_burst_gate(&mut l, "obs|unavail", AlertSeverity::High, 1002));
        assert!(!check_and_record_burst_gate(&mut l, "obs|unavail", AlertSeverity::High, 1003));
        // A critical alert does not wait for the others, and has a limit of its own.
        for _ in 0..BURST_MAX_PER_KIND {
            assert!(take_burst_slot(&mut l, "obs|unavail", AlertSeverity::Critical, 1003));
        }
        assert!(!take_burst_slot(&mut l, "obs|unavail", AlertSeverity::Critical, 1003));
        assert_eq!(l.total_burst_suppressed, 1);
        assert_eq!(l.total_suppressed, 1);

        let (code, detail, permanent) = parse_webhook_error_body(
            400,
            r#"{"error":{"code":"WorkflowTriggerIsNotEnabled","message":"trigger 'manual' with state 'Suspended'"}}"#,
        );
        assert_eq!(code, "WorkflowTriggerIsNotEnabled");
        assert!(detail.contains("Suspended"));
        assert!(permanent);

        let outcome = WebhookDispatchOutcome {
            ok: false,
            http_status: Some(400),
            error_code: Some(code),
            error_detail: Some(detail),
            latency_ms: 820,
            permanent_client_error: true,
            not_sent: false,
        };
        let (mode, reason) = record_channel_outcome(&mut l, "teams", &outcome, 2000, "2026-12-11T12:00:00Z");
        assert_eq!(mode, "open");
        assert!(reason.contains("WorkflowTriggerIsNotEnabled"));
        assert!(is_channel_circuit_open(&mut l, "teams", 2100));
        assert_eq!(l.total_webhook_circuit_skipped, 1);
    }

    #[test]
    fn teams_card_includes_content_url_null_and_omits_a_link_that_opens_nothing() {
        let ev = OperationalAlertEvent {
            source: String::from("obs"),
            alert_kind: String::from("service_health_outage"),
            severity: AlertSeverity::Critical,
            subscription_id: String::from("scope-1"),
            resource_id: String::from("scope-1/vm-1"),
            title: String::from("Outage"),
            summary: String::from("Service degraded"),
            recommended_guard: None,
            evidence_digest: String::from("d1"),
            observed_at: String::from("2026-12-11T12:00:00Z"),
        };
        let card = teams_card(&chat_alert("alt99", &ev, "/operations/live?alert=alt99", &MailSettings::speaking(MailLang::Ko)));
        assert_eq!(card["attachments"][0]["contentUrl"], Value::Null);
        assert!(!card.to_string().contains("Action.OpenUrl"));
    }
}
