// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Real-Time Event & OTLP Metric Push Ingress (`realtime_event_ingress`).
//!
//! Eliminates polling-only MTTD lag by accepting bounded, RBAC-authenticated real-time pushes from:
//! - Azure Event Grid (Resource Write/Delete, Defender Alert, Service Health)
//! - Azure Monitor Action Group webhooks
//! - CI/CD deployment release hooks (GitHub Actions / ArgoCD / Flux)
//! - OTLP / Prometheus metric push batches
//!
//! Each accepted event is deduplicated (`event_id` 1024-ring), persisted into `azure_telemetry_series`,
//! relayed directly into `pantheon_control_loop` (`Huginn` ingress), and routed to
//! `operational_alert_dispatcher` when severity is `high`/`critical` or metric stress >= 0.90.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use crate::pantheon_control_loop::incident_promotion::{defender_alert_kind, DEFENDER_SIGNAL_KIND};
use crate::operational_alert_dispatcher::alert_desks::remember_azure_alert;
use crate::operational_alert_dispatcher::{
    conditional_alert_id,
    dispatch_conditional_alert, resolve_conditional_alert, retire_unconditional_alert,
    AlertSeverity, OperationalAlertEvent,
};
use crate::agent_runtime::{IncomingSignal, SignalSink};
use fdai_http_runtime::axum::{
    extract::{DefaultBodyLimit, State},
    http::{header, HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use fdai_http_runtime::pg_adapter::{PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde::{Deserialize, Serialize};
use fdai_http_runtime::serde_json::{json, Value};
use fdai_http_runtime::{
    format_utc_rfc3339_now, AuthError, OperatorAuthenticator, OperatorRole,
    VerifiedOperatorIdentity,
};
use std::collections::{BTreeSet, VecDeque};
use std::sync::{Arc, Mutex};

/// Our own senders get a refusal above these limits, so they can split the batch. Event Grid cannot
/// split one, so only the body size limits it.
const MAX_INGRESS_EVENTS_PER_BATCH: usize = 256;
const MAX_INGRESS_METRICS_PER_BATCH: usize = 512;
/// Event Grid delivers events of up to 1 MB.
const MAX_INGRESS_BODY_BYTES: usize = 1024 * 1024;
const MONITOR_ALERT_FIRED: &str = "monitor_alert_fired";
const MONITOR_ALERT_RESOLVED: &str = "monitor_alert_resolved";
const MAX_DEDUP_RING: usize = 32_768;
const MICROSOFT_EVENTGRID_FIRST_PARTY_APP_ID: &str = "4962773b-9cdb-44cf-a8bf-237846a00ab7";

#[must_use]
fn is_authorized_eventgrid_aad_identity(
    identity: &VerifiedOperatorIdentity,
    configured_app_id: Option<&str>,
    configured_object_id: Option<&str>,
) -> bool {
    if identity.principal.roles.iter().any(|r| {
        matches!(
            r,
            OperatorRole::Contributor | OperatorRole::Approver | OperatorRole::Owner
        )
    }) {
        return true;
    }
    let app_cfg = configured_app_id.map(str::trim).filter(|s| !s.is_empty());
    let obj_cfg = configured_object_id.map(str::trim).filter(|s| !s.is_empty());
    if app_cfg.is_none() && obj_cfg.is_none() {
        return false;
    }
    let azp_match = identity.authorized_party.as_deref().is_some_and(|azp| {
        let a = azp.trim();
        a.eq_ignore_ascii_case(MICROSOFT_EVENTGRID_FIRST_PARTY_APP_ID)
            || app_cfg.is_some_and(|cfg| a.eq_ignore_ascii_case(cfg))
    });
    let obj_match = obj_cfg.is_some_and(|cfg| {
        identity.principal.subject_id.trim().eq_ignore_ascii_case(cfg)
    });
    azp_match || obj_match
}

#[must_use]
pub(crate) fn build_ingress_change_node_sql(
    ev: &IngressPushEvent,
    neutral_rid: &str,
    ts: &str,
    sev_str: &str,
) -> (String, String) {
    let clean_eid: String = ev
        .event_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .take(96)
        .collect();
    let change_id = format!("chg-ingress:{clean_eid}");
    let change = crate::change_nodes::ObservedChange {
        id: &change_id,
        kind: &ev.event_kind,
        target_ref: neutral_rid,
        actor_ref: &ev.initiator,
        occurred_at: ts,
        evidence_ref: &ev.event_id,
        details: json!({
            "kind": "Change",
            "name": format!("{} {}", ev.source_kind, ev.event_kind),
            "change_type": ev.event_kind,
            "source_kind": ev.source_kind,
            "severity": sev_str,
            "subscription_id": ev.subscription_id,
            "summary": ev.summary,
            "execution_authority": false,
        }),
    };
    (change.node_sql(false), change.link_sql())
}

fn classify_eventgrid_severity(event_type: &str, subject: &str, operation_name: &str) -> &'static str {
    let et_low = event_type.to_ascii_lowercase();
    let subj_low = subject.to_ascii_lowercase();
    let op_low = operation_name.to_ascii_lowercase();
    if et_low.contains("securityalert") || et_low.contains("servicehealth") {
        return "critical";
    }
    let is_ephemeral_leaf = subj_low.contains("/microsoft.compute/disks/")
        || subj_low.contains("/microsoft.network/networkinterfaces/")
        || subj_low.contains("/microsoft.compute/restorepointcollections/")
        || subj_low.contains("/microsoft.resources/deployments/");
    let changed_nothing = et_low.contains("failure") || et_low.contains("cancel");
    let is_security_critical = subj_low.contains("roleassignments")
        || subj_low.contains("roledefinitions")
        || subj_low.contains("policyassignments")
        || subj_low.contains("policyexemptions")
        || subj_low.contains("diagnosticsettings")
        || subj_low.contains("networksecuritygroups")
        || subj_low.contains("azurefirewalls")
        || subj_low.contains("firewallpolicies")
        || subj_low.contains("webapplicationfirewallpolicies")
        || subj_low.contains("keyvault")
        || subj_low.contains("storageaccounts")
        || subj_low.contains("sql/servers")
        || subj_low.contains("dbforpostgresql")
        || subj_low.contains("dbformysql")
        || subj_low.contains("cognitiveservices")
        || subj_low.contains("machinelearningservices")
        || subj_low.contains("compute/virtualmachines")
        || subj_low.contains("compute/virtualmachinescalesets")
        || subj_low.contains("containerservice/managedclusters")
        || subj_low.contains("awsconnector/s3")
        || subj_low.contains("codesigning")
        || subj_low.contains("purview")
        || op_low.contains("listkeys")
        || op_low.contains("regeneratekey")
        || op_low.contains("raipolicies")
        || op_low.contains("defenderforaisettings")
        || op_low.contains("servicelimits")
        || op_low.contains("runcommand")
        || op_low.contains("roleassignments");
    if changed_nothing {
        // The resource is as it was. The agents still count refused attempts.
        if is_security_critical { "medium" } else { "low" }
    } else if et_low.contains("delete") {
        if is_ephemeral_leaf && !is_security_critical {
            "medium"
        } else {
            "critical"
        }
    } else if et_low.contains("policy") || is_security_critical {
        "high"
    } else if et_low.contains("write") || et_low.contains("action") {
        if is_ephemeral_leaf {
            "low"
        } else {
            "medium"
        }
    } else {
        "low"
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct IngressPushEvent {
    pub event_id: String,
    pub source_kind: String,
    pub subscription_id: String,
    pub resource_id: String,
    #[serde(default)]
    pub resource_type: String,
    pub event_kind: String,
    #[serde(default = "default_severity")]
    pub severity: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub occurred_at: String,
    /// Who caused the event, when the sender knows it.
    #[serde(default)]
    pub initiator: String,
    /// The Azure operation behind a change, when the sender knows it.
    #[serde(default)]
    pub operation: String,
    /// The rule that raised a monitoring alert.
    #[serde(default)]
    pub alert_rule: String,
    /// Tells apart alerts that one resource can have at the same time.
    #[serde(default)]
    pub condition: String,
}

impl IngressPushEvent {
    /// Without an ID of the sender, equal content counts as the same event.
    fn ensure_event_id(&mut self, now_iso: &str) {
        if !self.event_id.trim().is_empty() {
            return;
        }
        let at = if self.occurred_at.trim().is_empty() { now_iso } else { self.occurred_at.trim() };
        let content = [&self.source_kind, &self.event_kind, &self.resource_id, &self.severity, &self.summary]
            .map(|part| part.trim())
            .join("|");
        self.event_id =
            crate::observation_campaign_collectors::sha256_hex(format!("{content}|{at}").as_bytes());
    }

    /// `true` when a mandatory control reads this Azure change with its request and judges it, so an
    /// alert about the operation alone would be a second one for the same act.
    fn judged_by_control(&self) -> bool {
        use fdai_domain_core::subscription_security_shield::mandatory_monitoring::is_judged_activity_operation;
        is_judged_activity_operation(&self.operation)
            && crate::mandatory_monitoring_observer::controls_judge_subscription(&self.subscription_id)
    }
}

fn default_severity() -> String {
    String::from("medium")
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct IngressOtlpMetricPoint {
    pub subscription_id: String,
    pub resource_id: String,
    #[serde(default = "default_metric_rtype")]
    pub resource_type: String,
    pub metric_name: String,
    pub value: f64,
    #[serde(default)]
    pub observed_at: String,
}

fn default_metric_rtype() -> String {
    String::from("observability.otlp")
}

#[derive(Default)]
struct IngressDedupState {
    ring: VecDeque<String>,
    seen: BTreeSet<String>,
    events_accepted: u64,
    events_deduped: u64,
    metrics_accepted: u64,
    alerts_triggered: u64,
}

#[derive(Clone)]
pub struct RealtimeIngressState {
    database_url: Option<String>,
    relay_tx: Option<SignalSink>,
    shield_state: Option<crate::subscription_shield_gateway::SubscriptionShieldGatewayState>,
    dedup: Arc<Mutex<IngressDedupState>>,
}

impl RealtimeIngressState {
    #[must_use]
    pub fn from_env(relay_tx: Option<SignalSink>) -> Self {
        Self::from_env_with_shield(relay_tx, None)
    }

    #[must_use]
    pub fn from_env_with_shield(
        relay_tx: Option<SignalSink>,
        shield_state: Option<crate::subscription_shield_gateway::SubscriptionShieldGatewayState>,
    ) -> Self {
        let database_url = std::env::var("FDAI_DATABASE_URL")
            .ok()
            .or_else(|| std::env::var("FDAI_STATE_STORE_DSN").ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        Self {
            database_url,
            relay_tx,
            shield_state,
            dedup: Arc::new(Mutex::new(IngressDedupState::default())),
        }
    }

    /// Stores the signals for the agents, or tells the sender to try again.
    async fn store_signals(
        &self,
        signals: &[IncomingSignal],
    ) -> Result<(), (StatusCode, Json<Value>)> {
        let Some(sink) = &self.relay_tx else {
            return Ok(());
        };
        sink.send(signals).await.map_err(|_| {
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({
                    "status": "signals_not_stored",
                    "execution_authority": false,
                    "error": "The events were not stored. Send them again.",
                })),
            )
        })
    }

    fn claim_event_id(&self, event_id: &str) -> bool {
        let trimmed = event_id.trim();
        if trimmed.is_empty() {
            return false;
        }
        // An Azure alert ID can be long. A short digest keeps the ring small without losing the alert.
        let digest;
        let clean = if trimmed.len() > 160 {
            digest = crate::observation_campaign_collectors::sha256_hex(trimmed.as_bytes());
            digest.as_str()
        } else {
            trimmed
        };
        let Ok(mut g) = self.dedup.lock() else {
            return true;
        };
        if g.seen.contains(clean) {
            g.events_deduped = g.events_deduped.saturating_add(1);
            return false;
        }
        if g.ring.len() >= MAX_DEDUP_RING {
            if let Some(old) = g.ring.pop_front() {
                g.seen.remove(&old);
            }
        }
        g.ring.push_back(clean.to_string());
        g.seen.insert(clean.to_string());
        g.events_accepted = g.events_accepted.saturating_add(1);
        true
    }
}

/// The ID that inventory and findings use for an Azure resource.
pub(crate) fn neutral_resource_id(id: &str) -> String {
    if id.starts_with("/subscriptions/") {
        let neutral = crate::azure_inventory_observer::to_neutral_id(id);
        if !neutral.is_empty() {
            return neutral;
        }
    }
    id.to_string()
}

async fn require_ingress_operator(headers: &HeaderMap) -> Result<(), (StatusCode, Json<Value>)> {
    let auth = OperatorAuthenticator::from_env_for_request().await.map_err(|err| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"status": "auth_unavailable", "execution_authority": false, "error": err})),
        )
    })?;
    let hdr = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok());
    auth.require_any(
        hdr,
        &[OperatorRole::Contributor, OperatorRole::Approver, OperatorRole::Owner],
    )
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

async fn require_eventgrid_webhook_auth(
    headers: &HeaderMap,
) -> Result<(), (StatusCode, Json<Value>)> {
    let auth = OperatorAuthenticator::from_env_for_request().await.map_err(|err| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"status": "auth_unavailable", "execution_authority": false, "error": err})),
        )
    })?;
    let hdr = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok());
    let identity = auth.authenticate(hdr).await.map_err(|err| {
        let code = match err {
            AuthError::Unauthenticated(_) => StatusCode::UNAUTHORIZED,
            AuthError::Forbidden(_) => StatusCode::FORBIDDEN,
        };
        (
            code,
            Json(json!({"status": "denied", "execution_authority": false, "error": err.message()})),
        )
    })?;
    let app_id = std::env::var("FDAI_EVENTGRID_AAD_APP_ID").ok();
    let obj_id = std::env::var("FDAI_EVENTGRID_AAD_OBJECT_ID").ok();
    if is_authorized_eventgrid_aad_identity(&identity, app_id.as_deref(), obj_id.as_deref()) {
        Ok(())
    } else {
        Err((
            StatusCode::FORBIDDEN,
            Json(json!({
                "status": "denied",
                "execution_authority": false,
                "error": "eventgrid webhook principal is not authorized (configure FDAI_EVENTGRID_AAD_APP_ID or operator role)"
            })),
        ))
    }
}

async fn handle_ingress_events(
    State(st): State<RealtimeIngressState>,
    headers: HeaderMap,
    Json(events): Json<Vec<IngressPushEvent>>,
) -> impl IntoResponse {
    if let Err(resp) = require_ingress_operator(&headers).await {
        return resp.into_response();
    }
    if let Some(refusal) = refuse_large_batch(events.len(), MAX_INGRESS_EVENTS_PER_BATCH) {
        return refusal.into_response();
    }
    ingest_verified_events(&st, events).await.into_response()
}

/// Tells the sender to split a batch. Reading only its first part would lose the rest unnoticed.
fn refuse_large_batch(len: usize, max: usize) -> Option<(StatusCode, Json<Value>)> {
    (len > max).then(|| {
        (
            StatusCode::PAYLOAD_TOO_LARGE,
            Json(json!({
                "status": "batch_too_large",
                "execution_authority": false,
                "max_items": max,
                "error": "Nothing was stored. Send the batch again in smaller parts.",
            })),
        )
    })
}

async fn ingest_verified_events(
    st: &RealtimeIngressState,
    mut events: Vec<IngressPushEvent>,
) -> impl IntoResponse {
    let now_iso = format_utc_rfc3339_now();
    for ev in &mut events {
        ev.ensure_event_id(&now_iso);
    }
    // The signal log comes first. A sender that gets no confirmation sends the events again.
    let signals: Vec<IncomingSignal> = events
        .iter()
        .filter(|ev| !ev.resource_id.trim().is_empty() && !ev.subscription_id.trim().is_empty())
        .map(|ev| IncomingSignal {
            resource_id: neutral_resource_id(&ev.resource_id),
            resource_type: format!("ingress.{}", ev.source_kind),
            change_kind: ev.event_kind.clone(),
            source: format!("fdai.ingress.{}", ev.source_kind),
            source_event_id: Some(ev.event_id.clone()),
            initiator: Some(ev.initiator.trim().to_string()).filter(|who| !who.is_empty()),
            detail: None,
        })
        .collect();
    if let Err(resp) = st.store_signals(&signals).await {
        return resp.into_response();
    }
    let mut accepted = 0usize;
    let mut deduped = 0usize;
    let mut alerts = 0usize;

    let mut pg_client = match st.database_url.as_deref().and_then(|d| PgConnectionConfig::from_dsn(d).ok()) {
        Some(cfg) => PgWireClient::connect(&cfg).await.ok(),
        None => None,
    };

    for ev in events {
        if ev.resource_id.trim().is_empty() || ev.subscription_id.trim().is_empty() {
            continue;
        }
        if !st.claim_event_id(&ev.event_id) {
            deduped += 1;
            continue;
        }
        accepted += 1;
        let ts = if ev.occurred_at.trim().is_empty() {
            now_iso.as_str()
        } else {
            ev.occurred_at.trim()
        };
        let sev = AlertSeverity::parse_lossy(&ev.severity);
        let neutral_rid = neutral_resource_id(&ev.resource_id);
        let concept = format!("ingress_{}_{}", ev.source_kind, ev.event_kind);
        let val = match sev {
            AlertSeverity::Critical => 1.0,
            AlertSeverity::High => 0.85,
            AlertSeverity::Medium => 0.50,
            AlertSeverity::Low => 0.20,
        };
        if let Some(ref mut c) = pg_client {
            crate::azure_log_observer_telemetry::persist_telemetry_series_point(
                c,
                ev.subscription_id.trim(),
                &neutral_rid,
                if ev.resource_type.trim().is_empty() { "observability.push-ingress" } else { ev.resource_type.trim() },
                &concept,
                ts,
                val,
                sev.as_str(),
                Some(&ev.event_id),
            )
            .await;
            let (chg_sql, lnk_sql) = build_ingress_change_node_sql(&ev, &neutral_rid, ts, sev.as_str());
            for sql in [&chg_sql, &lnk_sql] {
                if let Err(err) = c.simple_query(sql).await {
                    eprintln!("[realtime-event-ingress] change not stored: {err}");
                    break;
                }
            }
        }
        let source = format!("realtime_ingress:{}", ev.source_kind);
        if ev.event_kind == MONITOR_ALERT_RESOLVED {
            // Azure says that the condition of its own alert is over.
            if let Some(ref mut c) = pg_client {
                resolve_conditional_alert(c, &source, MONITOR_ALERT_FIRED, &neutral_rid, &ev.condition).await;
            }
            continue;
        }
        if ev.judged_by_control() {
            continue;
        }
        // A weaker Defender alert matters when its resource is known to be vulnerable.
        if sev >= AlertSeverity::High
            || (ev.event_kind == DEFENDER_SIGNAL_KIND && sev >= AlertSeverity::Medium)
        {
            alerts += 1;
            let stored_id = conditional_alert_id(&source, &ev.event_kind, &neutral_rid, &ev.condition);
            let _ = dispatch_conditional_alert(
                pg_client.as_mut(),
                OperationalAlertEvent {
                    source,
                    alert_kind: ev.event_kind.clone(),
                    severity: sev,
                    subscription_id: ev.subscription_id.clone(),
                    resource_id: neutral_rid,
                    title: if ev.alert_rule.trim().is_empty() {
                        format!("Real-time {} event: {}", ev.source_kind, ev.event_kind)
                    } else {
                        format!("Azure Monitor alert: {}", ev.alert_rule.trim())
                    },
                    summary: if ev.summary.trim().is_empty() {
                        format!("Received push event {} from {}", ev.event_id, ev.source_kind)
                    } else {
                        ev.summary.clone()
                    },
                    recommended_guard: None,
                    evidence_digest: ev.event_id.clone(),
                    observed_at: ts.to_string(),
                },
                &ev.condition,
            )
            .await;
            if let (Some(c), MONITOR_ALERT_FIRED) = (pg_client.as_mut(), ev.event_kind.as_str()) {
                let azure_alert = ev.event_id.split(':').next().unwrap_or_default();
                remember_azure_alert(c, &stored_id, azure_alert).await;
            }
            if let Ok(mut g) = st.dedup.lock() {
                g.alerts_triggered = g.alerts_triggered.saturating_add(1);
            }
        }
    }
    if let Some(c) = pg_client {
        let _ = c.terminate().await;
    }

    (
        StatusCode::OK,
        Json(json!({
            "accepted": accepted,
            "deduped": deduped,
            "alerts_triggered": alerts,
            "execution_authority": false,
        })),
    )
        .into_response()
}

const OTLP_ALERT_SOURCE: &str = "realtime_ingress:otlp";

async fn handle_ingress_otlp_metrics(
    State(st): State<RealtimeIngressState>,
    headers: HeaderMap,
    Json(points): Json<Vec<IngressOtlpMetricPoint>>,
) -> impl IntoResponse {
    if let Err(resp) = require_ingress_operator(&headers).await {
        return resp.into_response();
    }
    if let Some(refusal) = refuse_large_batch(points.len(), MAX_INGRESS_METRICS_PER_BATCH) {
        return refusal.into_response();
    }
    let signals: Vec<IncomingSignal> = points
        .iter()
        .filter(|pt| !pt.resource_id.trim().is_empty() && pt.value.is_finite())
        .filter(|pt| {
            crate::telemetry_concept_map::normalize_metric_stress(&pt.metric_name, pt.value) >= 0.90
        })
        .map(|pt| IncomingSignal {
            resource_id: pt.resource_id.clone(),
            resource_type: pt.resource_type.clone(),
            change_kind: String::from("metric_stress_critical"),
            source: String::from("fdai.ingress.otlp"),
            ..IncomingSignal::default()
        })
        .collect();
    if let Err(resp) = st.store_signals(&signals).await {
        return resp.into_response();
    }
    let now_iso = format_utc_rfc3339_now();
    let mut accepted = 0usize;
    let mut alerts = 0usize;

    let mut pg_client = match st.database_url.as_deref().and_then(|d| PgConnectionConfig::from_dsn(d).ok()) {
        Some(cfg) => PgWireClient::connect(&cfg).await.ok(),
        None => None,
    };

    for pt in points {
        if !pt.value.is_finite() || pt.resource_id.trim().is_empty() || pt.metric_name.trim().is_empty() {
            continue;
        }
        accepted += 1;
        let ts = if pt.observed_at.trim().is_empty() {
            now_iso.as_str()
        } else {
            pt.observed_at.trim()
        };
        let stress = crate::telemetry_concept_map::normalize_metric_stress(&pt.metric_name, pt.value);
        if let Some(ref mut c) = pg_client {
            crate::azure_log_observer_telemetry::persist_telemetry_series_point(
                c,
                pt.subscription_id.trim(),
                pt.resource_id.trim(),
                pt.resource_type.trim(),
                pt.metric_name.trim(),
                ts,
                pt.value,
                if stress >= 0.90 { "critical" } else if stress >= 0.75 { "warning" } else { "ok" },
                None,
            )
            .await;
        }
        let title = format!("Critical OTLP metric stress on {}", pt.metric_name);
        if let Some(c) = pg_client.as_mut().filter(|_| !(0.65..0.90).contains(&stress)) {
            retire_unconditional_alert(c, OTLP_ALERT_SOURCE, "metric_stress_critical", &pt.resource_id, &title).await;
            if stress <= 0.65 {
                resolve_conditional_alert(
                    c, OTLP_ALERT_SOURCE, "metric_stress_critical", &pt.resource_id, &pt.metric_name,
                )
                .await;
            }
        }
        if stress >= 0.90 {
            alerts += 1;
            let _ = dispatch_conditional_alert(
                pg_client.as_mut(),
                OperationalAlertEvent {
                    source: String::from(OTLP_ALERT_SOURCE),
                    alert_kind: String::from("metric_stress_critical"),
                    severity: AlertSeverity::High,
                    subscription_id: pt.subscription_id.clone(),
                    resource_id: pt.resource_id.clone(),
                    title,
                    summary: format!("{}={} (normalized stress={:.2})", pt.metric_name, pt.value, stress),
                    recommended_guard: Some(String::from("azure_capacity_watermark_and_autoscale_guard")),
                    evidence_digest: format!("otlp:{}:{:.2}", pt.metric_name, pt.value),
                    observed_at: ts.to_string(),
                },
                &pt.metric_name,
            )
            .await;
        }
    }
    if let Ok(mut g) = st.dedup.lock() {
        g.metrics_accepted = g.metrics_accepted.saturating_add(accepted as u64);
        g.alerts_triggered = g.alerts_triggered.saturating_add(alerts as u64);
    }
    if let Some(c) = pg_client {
        let _ = c.terminate().await;
    }

    (
        StatusCode::OK,
        Json(json!({
            "accepted": accepted,
            "alerts_triggered": alerts,
            "execution_authority": false,
        })),
    )
        .into_response()
}

pub fn build_realtime_ingress_routes(state: RealtimeIngressState) -> Router {
    Router::new()
        .route(
            "/api/v1/ingress/status",
            get(|State(st): State<RealtimeIngressState>| async move {
                let (ev_acc, ev_dedup, met_acc, al) = st
                    .dedup
                    .lock()
                    .map(|g| (g.events_accepted, g.events_deduped, g.metrics_accepted, g.alerts_triggered))
                    .unwrap_or((0, 0, 0, 0));
                (
                    StatusCode::OK,
                    Json(json!({
                        "status": "ready",
                        "execution_authority": false,
                        "relay_connected": st.relay_tx.is_some(),
                        "events_accepted": ev_acc,
                        "events_deduped": ev_dedup,
                        "metrics_accepted": met_acc,
                        "alerts_triggered": al,
                    })),
                )
            }),
        )
        .route("/api/v1/ingress/events", post(handle_ingress_events))
        .route("/api/v1/ingress/otlp-metrics", post(handle_ingress_otlp_metrics))
        .route("/api/v1/ingress/azure-eventgrid", post(handle_azure_eventgrid_push))
        .route("/api/v1/ingress/azure-monitor-alert", post(handle_azure_monitor_common_alert))
        .layer(DefaultBodyLimit::max(MAX_INGRESS_BODY_BYTES))
        .with_state(state)
}

/// Azure reports a change that the caller had no right to make as a failure with this status.
fn is_denied(event_type: &str, event: &Value) -> bool {
    event_type.ends_with("Failure")
        && ["/data/status", "/data/subStatus", "/data/statusCode"].iter().any(|field| {
            matches!(
                event.pointer(field).and_then(Value::as_str),
                Some("Forbidden" | "AuthorizationFailed")
            )
        })
}

/// The severity that Defender gave a security alert, when the event carries one.
fn defender_severity(event_type: &str, event: &Value) -> Option<String> {
    if !event_type.to_ascii_lowercase().contains("securityalert") {
        return None;
    }
    ["/data/severity", "/data/alertSeverity", "/data/properties/severity", "/data/properties/Severity"]
        .iter()
        .find_map(|field| event.pointer(field).and_then(Value::as_str))
        .map(|severity| severity.trim().to_ascii_lowercase())
        .filter(|severity| !severity.is_empty())
}

/// The object id of the caller, which does not contain a name or a mail address.
fn initiator_of(event: &Value) -> String {
    let claims = &event["data"]["claims"];
    ["http://schemas.microsoft.com/identity/claims/objectidentifier", "oid"]
        .iter()
        .find_map(|name| claims[*name].as_str())
        .unwrap_or("")
        .to_string()
}

/// Parses an official Azure Event Grid webhook payload (detecting `SubscriptionValidationEvent`
/// handshake or normalizing Event Grid envelopes into `IngressPushEvent` items).
#[must_use]
pub fn parse_azure_eventgrid_payload(body: &Value) -> (Option<String>, Vec<IngressPushEvent>) {
    let items: Vec<&Value> = match body {
        Value::Array(arr) => arr.iter().collect(),
        Value::Object(_) => vec![body],
        _ => Vec::new(),
    };
    let mut out = Vec::new();
    for ev in items {
        let etype = ev.get("eventType").and_then(Value::as_str).unwrap_or("").trim();
        if etype == "Microsoft.EventGrid.SubscriptionValidationEvent" {
            if let Some(code) = ev.pointer("/data/validationCode").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
                return (Some(code.trim().to_string()), Vec::new());
            }
        }
        let id = ev.get("id").and_then(Value::as_str).unwrap_or("").trim();
        let subject = ev.get("subject").and_then(Value::as_str).unwrap_or("").trim();
        if id.is_empty() || subject.is_empty() {
            continue;
        }
        let sub_id = subject
            .split('/')
            .skip_while(|s| !s.eq_ignore_ascii_case("subscriptions"))
            .nth(1)
            .unwrap_or("scope-eventgrid")
            .to_string();
        let op_name = ev
            .pointer("/data/operationName")
            .and_then(Value::as_str)
            .unwrap_or("");
        let defender = defender_severity(etype, ev);
        let sev = match defender.as_deref() {
            Some("informational") => "low",
            Some(severity) => severity,
            None => classify_eventgrid_severity(etype, subject, op_name),
        };
        out.push(IngressPushEvent {
            event_id: id.to_string(),
            source_kind: String::from("azure_eventgrid"),
            subscription_id: sub_id,
            resource_id: subject.to_string(),
            resource_type: ev.pointer("/data/resourceProvider").and_then(Value::as_str).unwrap_or("azure.eventgrid").to_string(),
            event_kind: if is_denied(etype, ev) {
                String::from("access_denied")
            } else if let Some(severity) = &defender {
                String::from(defender_alert_kind(severity))
            } else if etype.is_empty() {
                String::from("eventgrid_event")
            } else {
                etype.to_string()
            },
            severity: String::from(sev),
            summary: format!("EventGrid {etype} on {subject}"),
            occurred_at: ev.get("eventTime").and_then(Value::as_str).unwrap_or("").to_string(),
            initiator: initiator_of(ev),
            operation: op_name.to_string(),
            alert_rule: String::new(),
            condition: String::new(),
        });
    }
    (None, out)
}

/// What a fired alert and its end have in common: the rule and the dimensions that it split on.
fn monitor_condition(body: &Value, rule: &str) -> String {
    let mut dimensions: Vec<String> = body
        .pointer("/data/alertContext/condition/allOf")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|criterion| criterion["dimensions"].as_array())
        .flatten()
        .filter_map(|dimension| Some(format!("{}={}", dimension["name"].as_str()?, dimension["value"].as_str()?)))
        .collect();
    dimensions.sort();
    dimensions.dedup();
    std::iter::once(rule.to_string()).chain(dimensions).collect::<Vec<_>>().join("|")
}

/// Parses an Azure Monitor Common Alert Schema payload (`azureMonitorCommonAlertSchema`) into one event for
/// each resource that the alert names. An alert without a resource is about its subscription.
#[must_use]
pub fn parse_azure_monitor_common_alert_payload(body: &Value) -> Vec<IngressPushEvent> {
    let Some(ess) = body.pointer("/data/essentials") else {
        return Vec::new();
    };
    let text = |field: &str, fallback: &'static str| {
        ess[field].as_str().map(str::trim).filter(|s| !s.is_empty()).unwrap_or(fallback).to_string()
    };
    let subscription_of = |id: &str| {
        id.split('/').skip_while(|s| !s.eq_ignore_ascii_case("subscriptions")).nth(1).map(String::from)
    };
    let alert_id = text("alertId", "");
    if alert_id.is_empty() {
        return Vec::new();
    }
    let rule = text("alertRule", "azure-monitor-alert");
    let severity = text("severity", "Sev2");
    let cond = text("monitorCondition", "Fired");
    let resolved = cond.eq_ignore_ascii_case("Resolved");
    let mut targets: Vec<String> = Vec::new();
    for target in ess["alertTargetIDs"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        let target = target.trim();
        if !target.is_empty() && !targets.iter().any(|known| known.eq_ignore_ascii_case(target)) {
            targets.push(target.to_string());
        }
    }
    if targets.is_empty() {
        targets.extend(subscription_of(&alert_id).map(|sub| format!("/subscriptions/{sub}")));
    }
    let condition = monitor_condition(body, &rule);
    let summary = format!("[{cond}] {rule} ({severity}): {}", text("description", "Azure Monitor alert"));
    let occurred_at = if resolved { text("resolvedDateTime", "") } else { text("firedDateTime", "") };
    targets
        .into_iter()
        .enumerate()
        .map(|(index, target)| IngressPushEvent {
            event_id: if index == 0 { format!("{alert_id}:{cond}") } else { format!("{alert_id}:{cond}:{index}") },
            source_kind: String::from("azure_monitor"),
            subscription_id: subscription_of(&target).unwrap_or_else(|| String::from("scope-azure-monitor")),
            resource_id: target,
            resource_type: text("signalType", "azure.monitor"),
            event_kind: String::from(if resolved { MONITOR_ALERT_RESOLVED } else { MONITOR_ALERT_FIRED }),
            severity: if resolved { String::from("low") } else { severity.clone() },
            summary: summary.clone(),
            occurred_at: occurred_at.clone(),
            initiator: String::new(),
            operation: String::new(),
            alert_rule: rule.clone(),
            condition: condition.clone(),
        })
        .collect()
}

async fn handle_azure_eventgrid_push(
    State(st): State<RealtimeIngressState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    if let Err(resp) = require_eventgrid_webhook_auth(&headers).await {
        return resp.into_response();
    }
    let (validation_code, events) = parse_azure_eventgrid_payload(&body);
    if let Some(code) = validation_code {
        return (StatusCode::OK, Json(json!({ "validationResponse": code }))).into_response();
    }
    // Bridge verified Event Grid resource mutations directly into Subscription Shield & Invariant engine
    if let Some(ref shield) = st.shield_state {
        let _ = shield.evaluate_eventgrid_webhook_payload(&body);
    }
    ingest_verified_events(&st, events).await.into_response()
}

async fn handle_azure_monitor_common_alert(
    State(st): State<RealtimeIngressState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    if let Err(resp) = require_eventgrid_webhook_auth(&headers).await {
        return resp.into_response();
    }
    let events = parse_azure_monitor_common_alert_payload(&body);
    if events.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "status": "invalid_common_alert_schema", "execution_authority": false })),
        )
            .into_response();
    }
    ingest_verified_events(&st, events).await.into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ingress_dedup_ring_accepts_first_and_drops_duplicates() {
        let st = RealtimeIngressState::from_env(None);
        assert!(st.claim_event_id("eg-evt-001"));
        assert!(!st.claim_event_id("eg-evt-001"));
        assert!(st.claim_event_id("eg-evt-002"));
        assert!(!st.claim_event_id(""));
    }

    #[test]
    fn azure_eventgrid_parser_handles_validation_handshake_and_resource_events() {
        let handshake = json!([{
            "eventType": "Microsoft.EventGrid.SubscriptionValidationEvent",
            "data": { "validationCode": "VAL-CODE-999" }
        }]);
        let (code, evs) = parse_azure_eventgrid_payload(&handshake);
        assert_eq!(code.as_deref(), Some("VAL-CODE-999"));
        assert!(evs.is_empty());

        let write_ev = json!([{
            "id": "eg-100",
            "eventType": "Microsoft.Resources.ResourceDeleteSuccess",
            "subject": "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-prod/providers/Microsoft.Compute/virtualMachines/vm-1",
            "eventTime": "2026-12-09T02:00:00Z",
            "data": { "resourceProvider": "Microsoft.Compute" }
        }]);
        let (code2, evs2) = parse_azure_eventgrid_payload(&write_ev);
        assert!(code2.is_none());
        assert_eq!(evs2.len(), 1);
        assert_eq!(evs2[0].severity, "critical");
        assert_eq!(evs2[0].subscription_id, "00000000-0000-0000-0000-000000000001");

        // Ephemeral disk writes stay low while Key Vault writes remain high (reduces churn noise).
        let mixed = json!([
            {
                "id": "eg-101",
                "eventType": "Microsoft.Resources.ResourceWriteSuccess",
                "subject": "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-prod/providers/Microsoft.Compute/disks/d-ephemeral",
                "eventTime": "2026-12-15T02:00:00Z",
                "data": { "resourceProvider": "Microsoft.Compute" }
            },
            {
                "id": "eg-102",
                "eventType": "Microsoft.Resources.ResourceWriteSuccess",
                "subject": "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-sec/providers/Microsoft.KeyVault/vaults/kv-prod",
                "eventTime": "2026-12-15T02:00:01Z",
                "data": { "resourceProvider": "Microsoft.KeyVault" }
            }
        ]);
        let (_, evs3) = parse_azure_eventgrid_payload(&mixed);
        assert_eq!(evs3.len(), 2);
        assert_eq!(evs3[0].severity, "low");
        assert_eq!(evs3[1].severity, "high");
    }

    #[test]
    fn a_defender_alert_keeps_the_severity_that_defender_gave_it() {
        let parse = |data: Value| {
            let body = json!([{
                "id": "eg-200",
                "eventType": "Microsoft.Security.SecurityAlert",
                "subject": "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg/providers/Microsoft.Compute/virtualMachines/vm-1",
                "data": data
            }]);
            let event = parse_azure_eventgrid_payload(&body).1.remove(0);
            (event.event_kind, event.severity)
        };
        let pair = |kind: &str, severity: &str| (kind.to_string(), severity.to_string());
        assert_eq!(parse(json!({"severity": "High"})), pair("defender_security_alert", "high"));
        assert_eq!(
            parse(json!({"properties": {"severity": "Medium"}})),
            pair(DEFENDER_SIGNAL_KIND, "medium")
        );
        assert_eq!(parse(json!({"severity": "Informational"})), pair(DEFENDER_SIGNAL_KIND, "low"));
        // Without a severity the alert stays loud, but it is no proof of a compromise.
        assert_eq!(parse(json!({})), pair("Microsoft.Security.SecurityAlert", "critical"));
    }

    #[test]
    fn azure_monitor_common_alert_schema_parses_fired_and_resolved() {
        let payload = json!({
            "schemaId": "azureMonitorCommonAlertSchema",
            "data": {
                "essentials": {
                    "alertId": "am-501",
                    "alertRule": "High CPU on Prod VM",
                    "severity": "Sev1",
                    "signalType": "Metric",
                    "monitorCondition": "Fired",
                    "alertTargetIDs": ["/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg/providers/Microsoft.Compute/virtualMachines/vm-1"],
                    "firedDateTime": "2026-12-09T02:05:00Z",
                    "description": "CPU > 95%"
                }
            }
        });
        let ev = parse_azure_monitor_common_alert_payload(&payload).remove(0);
        assert_eq!(ev.source_kind, "azure_monitor");
        assert_eq!(ev.event_kind, "monitor_alert_fired");
        assert_eq!(AlertSeverity::parse_lossy(&ev.severity), AlertSeverity::Critical);
    }

    const VM: &str = "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg/providers/Microsoft.Compute/virtualMachines/vm-push";

    fn monitor_alert(id: &str, rule: &str, condition: &str, targets: Value) -> Value {
        json!({ "schemaId": "azureMonitorCommonAlertSchema", "data": {
            "essentials": {
                "alertId": id, "alertRule": rule, "severity": "Sev1", "signalType": "Metric",
                "monitorCondition": condition, "alertTargetIDs": targets, "firedDateTime": "2026-12-09T02:05:00Z"
            },
            "alertContext": { "condition": { "allOf": [{ "dimensions": [{ "name": "lun", "value": "0" }] }] } }
        }})
    }

    #[test]
    fn an_azure_monitor_alert_counts_for_every_resource_and_for_its_subscription() {
        let two = parse_azure_monitor_common_alert_payload(&monitor_alert("a", "r", "Fired", json!([VM, "/subscriptions/s/x", VM])));
        assert_eq!(two.len(), 2);
        assert_ne!(two[0].event_id, two[1].event_id);
        assert_eq!(two[0].condition, "r|lun=0");
        let id = "/subscriptions/sub-9/providers/Microsoft.AlertsManagement/alerts/a";
        let none = parse_azure_monitor_common_alert_payload(&monitor_alert(id, "r", "Fired", json!([])));
        assert_eq!(none[0].resource_id, "/subscriptions/sub-9");
        assert!(parse_azure_monitor_common_alert_payload(&json!({})).is_empty());
    }

    #[test]
    fn no_event_is_taken_for_a_repeat_because_of_its_id() {
        let st = RealtimeIngressState::from_env(None);
        let long = "x".repeat(300);
        assert!(st.claim_event_id(&format!("{long}1")) && st.claim_event_id(&format!("{long}2")));
        assert!(!st.claim_event_id(&format!("{long}1")));
        let unnamed = |summary: &str| {
            let mut ev = parse_azure_monitor_common_alert_payload(&monitor_alert("a", "r", "Fired", json!([VM]))).remove(0);
            (ev.event_id, ev.summary) = (String::new(), summary.to_string());
            ev.ensure_event_id("now");
            ev.event_id
        };
        assert_eq!(unnamed("one"), unnamed("one"));
        assert_ne!(unnamed("one"), unnamed("two"));
        assert!(refuse_large_batch(257, 256).is_some() && refuse_large_batch(256, 256).is_none());
        let many: Vec<Value> = (0..600).map(|n| json!({ "id": format!("e{n}"), "subject": VM, "eventType": "x" })).collect();
        assert_eq!(parse_azure_eventgrid_payload(&json!(many)).1.len(), 600);
    }

    #[test]
    fn an_attempt_that_changed_nothing_is_no_alarm() {
        let severity = |event: &str| AlertSeverity::parse_lossy(classify_eventgrid_severity(event, VM, ""));
        assert_eq!(severity("Microsoft.Resources.ResourceDeleteSuccess"), AlertSeverity::Critical);
        for event in ["ResourceDeleteFailure", "ResourceWriteFailure", "ResourceDeleteCancel"] {
            assert_eq!(severity(&format!("Microsoft.Resources.{event}")), AlertSeverity::Medium, "{event}");
        }
    }

    #[tokio::test]
    #[ignore = "needs FDAI_VALIDATION_DATABASE_URL"]
    async fn each_azure_rule_has_its_own_alert_and_azure_ends_it() {
        crate::test_database::with_test_database(|db| async move {
            let mut st = RealtimeIngressState::from_env(None);
            st.database_url = Some(db.dsn.clone());
            let states = || async {
                db.query("SELECT value->>'vector', value->>'state' FROM state_kv \
                          WHERE key LIKE 'runtime:operational-alert:%' ORDER BY 1").await
            };
            for (id, rule, condition) in [("p1", "CPU", "Fired"), ("p2", "Disk", "Fired")] {
                let events = parse_azure_monitor_common_alert_payload(&monitor_alert(id, rule, condition, json!([VM])));
                let _ = ingest_verified_events(&st, events).await;
            }
            assert_eq!(states().await, [["Azure Monitor alert: CPU", "open"], ["Azure Monitor alert: Disk", "open"]]);
            let over = parse_azure_monitor_common_alert_payload(&monitor_alert("p1", "CPU", "Resolved", json!([VM])));
            let _ = ingest_verified_events(&st, over).await;
            assert_eq!(states().await, [["Azure Monitor alert: CPU", "resolved"], ["Azure Monitor alert: Disk", "open"]]);
        })
        .await;
    }

    #[test]
    fn eventgrid_aad_auth_is_fail_closed_and_change_node_sql_prevents_dangling_links() {
        let eg_identity = VerifiedOperatorIdentity {
            principal: fdai_http_runtime::OperatorPrincipal {
                subject_id: String::from("00000000-0000-0000-0000-000000000099"),
                roles: std::collections::BTreeSet::new(),
                principal_kind: fdai_http_runtime::OperatorPrincipalKind::Workload,
                groups: std::collections::BTreeSet::new(),
            },
            username: None,
            authorized_party: Some(String::from(MICROSOFT_EVENTGRID_FIRST_PARTY_APP_ID)),
            authenticated_via_credential: true,
        };
        assert!(!is_authorized_eventgrid_aad_identity(&eg_identity, None, None));
        assert!(is_authorized_eventgrid_aad_identity(
            &eg_identity,
            Some("11111111-1111-1111-1111-111111111111"),
            None,
        ));
        let rogue_identity = VerifiedOperatorIdentity {
            authorized_party: Some(String::from("22222222-2222-2222-2222-222222222222")),
            ..eg_identity
        };
        assert!(!is_authorized_eventgrid_aad_identity(
            &rogue_identity,
            Some("11111111-1111-1111-1111-111111111111"),
            None,
        ));

        let ev = IngressPushEvent {
            event_id: String::from("eg-900"),
            source_kind: String::from("azure_eventgrid"),
            subscription_id: String::from("sub-1"),
            resource_id: String::from("scope-abc/rg/kv-1"),
            resource_type: String::from("secret-store"),
            event_kind: String::from("Microsoft.Resources.ResourceWriteSuccess"),
            severity: String::from("high"),
            summary: String::from("Key Vault modified"),
            occurred_at: String::from("2026-12-15T10:00:00Z"),
            initiator: String::new(),
            operation: String::new(),
            alert_rule: String::new(),
            condition: String::new(),
        };
        let (node_sql, link_sql) = build_ingress_change_node_sql(&ev, "scope-abc/rg/kv-1", "2026-12-15T10:00:00Z", "high");
        assert!(node_sql.contains("'Change'"));
        assert!(link_sql.contains("'change_targets_resource'"));
    }

    #[test]
    fn eventgrid_classifies_aoai_and_gpu_writes_as_high_and_bridges_into_shield() {
        let aoai_ev = json!([{
            "id": "eg-aoai-001",
            "eventType": "Microsoft.Resources.ResourceWriteSuccess",
            "subject": "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-ai/providers/Microsoft.CognitiveServices/accounts/aoai-1/deployments/gpt5",
            "eventTime": "2026-12-22T01:10:00Z",
            "data": {
                "operationName": "Microsoft.CognitiveServices/accounts/deployments/write",
                "authorization": { "evidence": { "principalId": "attacker-oid" } }
            }
        }, {
            "id": "eg-gpu-002",
            "eventType": "Microsoft.Resources.ResourceWriteSuccess",
            "subject": "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-gpu/providers/Microsoft.Compute/virtualMachines/vm-h100",
            "eventTime": "2026-12-22T01:10:05Z",
            "data": {
                "operationName": "Microsoft.Compute/virtualMachines/write"
            }
        }]);
        let (_val, parsed) = parse_azure_eventgrid_payload(&aoai_ev);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].severity, "high");
        assert_eq!(parsed[1].severity, "high");

        let shield = crate::subscription_shield_gateway::SubscriptionShieldGatewayState::new(None);
        let evaluated = shield.evaluate_eventgrid_webhook_payload(&aoai_ev);
        assert_eq!(evaluated, 1, "Event Grid AOAI mutation must evaluate in Subscription Shield");
    }
}
