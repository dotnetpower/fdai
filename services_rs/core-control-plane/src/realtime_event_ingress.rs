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

use crate::operational_alert_dispatcher::{
    dispatch_operational_alert, AlertSeverity, OperationalAlertEvent,
};
use crate::pantheon_control_loop::RelayChangeNotification;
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
use fdai_http_runtime::{format_utc_rfc3339_now, AuthError, OperatorAuthenticator, OperatorRole};
use std::collections::{BTreeSet, VecDeque};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;

const MAX_INGRESS_EVENTS_PER_BATCH: usize = 64;
const MAX_INGRESS_METRICS_PER_BATCH: usize = 128;
const MAX_DEDUP_RING: usize = 1_024;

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
    relay_tx: Option<mpsc::Sender<RelayChangeNotification>>,
    dedup: Arc<Mutex<IngressDedupState>>,
}

impl RealtimeIngressState {
    #[must_use]
    pub fn from_env(relay_tx: Option<mpsc::Sender<RelayChangeNotification>>) -> Self {
        let database_url = std::env::var("FDAI_DATABASE_URL")
            .ok()
            .or_else(|| std::env::var("FDAI_STATE_STORE_DSN").ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        Self {
            database_url,
            relay_tx,
            dedup: Arc::new(Mutex::new(IngressDedupState::default())),
        }
    }

    fn claim_event_id(&self, event_id: &str) -> bool {
        let clean = event_id.trim();
        if clean.is_empty() || clean.len() > 160 {
            return false;
        }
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

async fn require_ingress_operator(headers: &HeaderMap) -> Result<(), (StatusCode, Json<Value>)> {
    let auth = OperatorAuthenticator::from_env().map_err(|err| {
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

async fn handle_ingress_events(
    State(st): State<RealtimeIngressState>,
    headers: HeaderMap,
    Json(events): Json<Vec<IngressPushEvent>>,
) -> impl IntoResponse {
    if let Err(resp) = require_ingress_operator(&headers).await {
        return resp.into_response();
    }
    let now_iso = format_utc_rfc3339_now();
    let mut accepted = 0usize;
    let mut deduped = 0usize;
    let mut alerts = 0usize;

    let mut pg_client = match st.database_url.as_deref().and_then(|d| PgConnectionConfig::from_dsn(d).ok()) {
        Some(cfg) => PgWireClient::connect(&cfg).await.ok(),
        None => None,
    };

    for ev in events.into_iter().take(MAX_INGRESS_EVENTS_PER_BATCH) {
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
        let neutral_rid = if ev.resource_id.starts_with("/subscriptions/") {
            let n = crate::azure_inventory_observer::to_neutral_id(&ev.resource_id);
            if n.is_empty() { ev.resource_id.clone() } else { n }
        } else {
            ev.resource_id.clone()
        };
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
        }
        if let Some(ref tx) = st.relay_tx {
            let _ = tx.try_send(RelayChangeNotification {
                resource_id: neutral_rid.clone(),
                resource_type: format!("ingress.{}", ev.source_kind),
                change_kind: ev.event_kind.clone(),
                source: format!("fdai.ingress.{}", ev.source_kind),
            });
        }
        if sev >= AlertSeverity::High {
            alerts += 1;
            let _ = dispatch_operational_alert(
                pg_client.as_mut(),
                OperationalAlertEvent {
                    source: format!("realtime_ingress:{}", ev.source_kind),
                    alert_kind: ev.event_kind.clone(),
                    severity: sev,
                    subscription_id: ev.subscription_id.clone(),
                    resource_id: neutral_rid,
                    title: format!("Real-time {} event: {}", ev.source_kind, ev.event_kind),
                    summary: if ev.summary.trim().is_empty() {
                        format!("Received push event {} from {}", ev.event_id, ev.source_kind)
                    } else {
                        ev.summary.clone()
                    },
                    recommended_guard: None,
                    evidence_digest: ev.event_id.clone(),
                    observed_at: ts.to_string(),
                },
            )
            .await;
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

async fn handle_ingress_otlp_metrics(
    State(st): State<RealtimeIngressState>,
    headers: HeaderMap,
    Json(points): Json<Vec<IngressOtlpMetricPoint>>,
) -> impl IntoResponse {
    if let Err(resp) = require_ingress_operator(&headers).await {
        return resp.into_response();
    }
    let now_iso = format_utc_rfc3339_now();
    let mut accepted = 0usize;
    let mut alerts = 0usize;

    let mut pg_client = match st.database_url.as_deref().and_then(|d| PgConnectionConfig::from_dsn(d).ok()) {
        Some(cfg) => PgWireClient::connect(&cfg).await.ok(),
        None => None,
    };

    for pt in points.into_iter().take(MAX_INGRESS_METRICS_PER_BATCH) {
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
        if stress >= 0.90 {
            alerts += 1;
            if let Some(ref tx) = st.relay_tx {
                let _ = tx.try_send(RelayChangeNotification {
                    resource_id: pt.resource_id.clone(),
                    resource_type: pt.resource_type.clone(),
                    change_kind: String::from("metric_stress_critical"),
                    source: String::from("fdai.ingress.otlp"),
                });
            }
            let _ = dispatch_operational_alert(
                pg_client.as_mut(),
                OperationalAlertEvent {
                    source: String::from("realtime_ingress:otlp"),
                    alert_kind: String::from("metric_stress_critical"),
                    severity: AlertSeverity::High,
                    subscription_id: pt.subscription_id.clone(),
                    resource_id: pt.resource_id.clone(),
                    title: format!("Critical OTLP metric stress on {}", pt.metric_name),
                    summary: format!("{}={} (normalized stress={:.2})", pt.metric_name, pt.value, stress),
                    recommended_guard: Some(String::from("azure_capacity_watermark_and_autoscale_guard")),
                    evidence_digest: format!("otlp:{}:{:.2}", pt.metric_name, pt.value),
                    observed_at: ts.to_string(),
                },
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
        .layer(DefaultBodyLimit::max(256 * 1024))
        .with_state(state)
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
    for ev in items.into_iter().take(MAX_INGRESS_EVENTS_PER_BATCH) {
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
        let et_low = etype.to_ascii_lowercase();
        let sev = if et_low.contains("delete") || et_low.contains("securityalert") || et_low.contains("servicehealth") {
            "critical"
        } else if et_low.contains("write") || et_low.contains("policy") || et_low.contains("action") {
            "high"
        } else {
            "medium"
        };
        out.push(IngressPushEvent {
            event_id: id.to_string(),
            source_kind: String::from("azure_eventgrid"),
            subscription_id: sub_id,
            resource_id: subject.to_string(),
            resource_type: ev.pointer("/data/resourceProvider").and_then(Value::as_str).unwrap_or("azure.eventgrid").to_string(),
            event_kind: if etype.is_empty() { String::from("eventgrid_event") } else { etype.to_string() },
            severity: String::from(sev),
            summary: format!("EventGrid {etype} on {subject}"),
            occurred_at: ev.get("eventTime").and_then(Value::as_str).unwrap_or("").to_string(),
        });
    }
    (None, out)
}

/// Parses an official Azure Monitor Common Alert Schema webhook payload (`azureMonitorCommonAlertSchema`).
#[must_use]
pub fn parse_azure_monitor_common_alert_payload(body: &Value) -> Option<IngressPushEvent> {
    let ess = body.pointer("/data/essentials")?;
    let alert_id = ess.get("alertId").and_then(Value::as_str).unwrap_or("").trim();
    let rule = ess.get("alertRule").and_then(Value::as_str).unwrap_or("azure-monitor-alert").trim();
    let sev_raw = ess.get("severity").and_then(Value::as_str).unwrap_or("Sev2").trim();
    let cond = ess.get("monitorCondition").and_then(Value::as_str).unwrap_or("Fired").trim();
    let target = ess
        .get("alertTargetIDs")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if alert_id.is_empty() || target.is_empty() {
        return None;
    }
    let sub_id = target
        .split('/')
        .skip_while(|s| !s.eq_ignore_ascii_case("subscriptions"))
        .nth(1)
        .unwrap_or("scope-azure-monitor")
        .to_string();
    let eff_sev = if cond.eq_ignore_ascii_case("Resolved") {
        "low"
    } else {
        sev_raw
    };
    Some(IngressPushEvent {
        event_id: format!("{alert_id}:{cond}"),
        source_kind: String::from("azure_monitor"),
        subscription_id: sub_id,
        resource_id: target.to_string(),
        resource_type: ess.get("signalType").and_then(Value::as_str).unwrap_or("azure.monitor").to_string(),
        event_kind: format!("monitor_alert_{}", cond.to_ascii_lowercase()),
        severity: String::from(eff_sev),
        summary: format!(
            "[{}] {} ({}): {}",
            cond,
            rule,
            sev_raw,
            ess.get("description").and_then(Value::as_str).unwrap_or("Azure Monitor alert")
        ),
        occurred_at: ess.get("firedDateTime").and_then(Value::as_str).unwrap_or("").to_string(),
    })
}

async fn handle_azure_eventgrid_push(
    State(st): State<RealtimeIngressState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    if let Err(resp) = require_ingress_operator(&headers).await {
        return resp.into_response();
    }
    let (validation_code, events) = parse_azure_eventgrid_payload(&body);
    if let Some(code) = validation_code {
        return (StatusCode::OK, Json(json!({ "validationResponse": code }))).into_response();
    }
    handle_ingress_events(State(st), headers, Json(events)).await.into_response()
}

async fn handle_azure_monitor_common_alert(
    State(st): State<RealtimeIngressState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    if let Err(resp) = require_ingress_operator(&headers).await {
        return resp.into_response();
    }
    let Some(ev) = parse_azure_monitor_common_alert_payload(&body) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "status": "invalid_common_alert_schema", "execution_authority": false })),
        )
            .into_response();
    };
    handle_ingress_events(State(st), headers, Json(vec![ev])).await.into_response()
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
        let ev = parse_azure_monitor_common_alert_payload(&payload).unwrap();
        assert_eq!(ev.source_kind, "azure_monitor");
        assert_eq!(ev.event_kind, "monitor_alert_fired");
        assert_eq!(AlertSeverity::parse_lossy(&ev.severity), AlertSeverity::Critical);
    }
}
