//! Service Health event lifecycle tracking for the `service-health` observation source.
//!
//! Only an explicit provider `Resolved` status resolves an event; absence never does. A failed,
//! partial, or truncated read changes nothing except the recorded source gap. The free-text event
//! body is never parsed or stored.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use crate::observation_campaign_collectors::upsert_kv;
use crate::operational_alert_dispatcher::{
    dispatch_operational_alert, resolve_persisted_operational_alert, AlertSeverity,
    OperationalAlertEvent,
};
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgWireClient};
use fdai_http_runtime::serde::{Deserialize, Serialize};
use fdai_http_runtime::serde_json::{self, json, Value};
use std::collections::{BTreeMap, BTreeSet};

const ALERT_SOURCE: &str = "observation_campaign_collectors";
const OUTAGE_ALERT_KIND: &str = "service_health_outage";
/// Per subscription scope. The oldest resolved entries are dropped first.
pub const MAX_TRACKED_EVENTS: usize = 256;
const MAX_TRACKING_ID_CHARS: usize = 128;
const MAX_TITLE_CHARS: usize = 256;
const MAX_LABEL_CHARS: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EventStatus {
    Active,
    Resolved,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObservedServiceHealthEvent {
    pub tracking_id: String,
    pub event_type: String,
    pub status: EventStatus,
    pub title: String,
    pub event_level: Option<String>,
    pub impact_start_time: Option<String>,
    pub last_update_time: Option<String>,
}

/// One subscription read. `gap` is set when the read failed or was incomplete.
#[derive(Clone, Debug)]
pub struct ServiceHealthRead {
    pub subscription_id: String,
    pub events: Vec<ObservedServiceHealthEvent>,
    pub gap: Option<&'static str>,
    /// Provider items without a usable tracking id or lifecycle status.
    pub unparsed_events: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackedServiceHealthEvent {
    pub tracking_id: String,
    pub scope: String,
    pub event_type: String,
    pub status: EventStatus,
    pub first_seen_at: String,
    pub last_seen_at: String,
    pub resolved_at: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceGap {
    pub reason: String,
    pub first_seen_at: String,
    pub last_seen_at: String,
    pub count: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceHealthState {
    pub events: BTreeMap<String, TrackedServiceHealthEvent>,
    pub last_complete_read_at: Option<String>,
    pub source_gap: Option<SourceGap>,
}

#[derive(Clone, Debug, Default)]
pub struct ServiceHealthTransition {
    pub state: ServiceHealthState,
    pub opened: Vec<String>,
    pub updated: Vec<String>,
    /// Subset of `updated` observed for the first time on a new UTC day.
    pub reaffirmed: Vec<String>,
    pub resolved: Vec<String>,
    pub reopened: Vec<String>,
    pub untracked_over_capacity: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServiceHealthAlertOp {
    Raise {
        tracking_id: String,
        alert_kind: &'static str,
        severity: AlertSeverity,
    },
    Resolve {
        tracking_id: String,
        alert_kind: &'static str,
    },
}

fn bounded(raw: &str, max_chars: usize) -> String {
    raw.trim()
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(max_chars)
        .collect()
}

/// Returns `None` when the item has no usable tracking id or lifecycle status. An oversized
/// tracking id is rejected rather than truncated so that two events can never merge.
#[must_use]
pub fn parse_service_health_event(item: &Value) -> Option<ObservedServiceHealthEvent> {
    let text = |pointer: &str| {
        item.pointer(pointer)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    };
    let label = |pointer: &str| text(pointer).map(|s| bounded(s, MAX_LABEL_CHARS));
    let tracking_id = text("/name")
        .or_else(|| text("/properties/trackingId"))
        .or_else(|| text("/id").and_then(|id| id.rsplit('/').find(|s| !s.is_empty())))?;
    if tracking_id.chars().count() > MAX_TRACKING_ID_CHARS
        || tracking_id.chars().any(char::is_control)
    {
        return None;
    }
    let raw_status = text("/properties/status")?;
    let status = if raw_status.eq_ignore_ascii_case("Active") {
        EventStatus::Active
    } else if raw_status.eq_ignore_ascii_case("Resolved") {
        EventStatus::Resolved
    } else {
        return None;
    };
    Some(ObservedServiceHealthEvent {
        tracking_id: tracking_id.to_string(),
        event_type: label("/properties/eventType").unwrap_or_else(|| String::from("Unknown")),
        status,
        title: bounded(
            text("/properties/title").unwrap_or("Azure Service Health Event"),
            MAX_TITLE_CHARS,
        ),
        event_level: label("/properties/eventLevel"),
        impact_start_time: label("/properties/impactStartTime"),
        last_update_time: label("/properties/lastUpdateTime"),
    })
}

/// One entry per tracking id: the latest update wins, and a tie never resolves.
#[must_use]
pub fn latest_by_tracking_id(
    observed: &[ObservedServiceHealthEvent],
) -> BTreeMap<&str, &ObservedServiceHealthEvent> {
    let mut latest: BTreeMap<&str, &ObservedServiceHealthEvent> = BTreeMap::new();
    for event in observed {
        let slot = latest.entry(event.tracking_id.as_str()).or_insert(event);
        if event.last_update_time > slot.last_update_time
            || (event.last_update_time == slot.last_update_time
                && event.status == EventStatus::Active)
        {
            *slot = event;
        }
    }
    latest
}

#[must_use]
pub fn advance_service_health_state(
    previous: &ServiceHealthState,
    scope: &str,
    observed: &[ObservedServiceHealthEvent],
    read_gap: Option<&str>,
    now_iso: &str,
) -> ServiceHealthTransition {
    let mut out = ServiceHealthTransition {
        state: previous.clone(),
        ..ServiceHealthTransition::default()
    };
    if let Some(reason) = read_gap {
        let gap = out.state.source_gap.get_or_insert_with(|| SourceGap {
            first_seen_at: now_iso.to_string(),
            ..SourceGap::default()
        });
        gap.reason = bounded(reason, MAX_LABEL_CHARS);
        gap.last_seen_at = now_iso.to_string();
        gap.count = gap.count.saturating_add(1);
        return out;
    }
    out.state.source_gap = None;
    out.state.last_complete_read_at = Some(now_iso.to_string());
    let latest = latest_by_tracking_id(observed);
    for (&id, event) in &latest {
        let key = id.to_string();
        let Some(record) = out.state.events.get_mut(id) else {
            if event.status == EventStatus::Active {
                out.state.events.insert(
                    key.clone(),
                    TrackedServiceHealthEvent {
                        tracking_id: key.clone(),
                        scope: scope.to_string(),
                        event_type: event.event_type.clone(),
                        status: EventStatus::Active,
                        first_seen_at: now_iso.to_string(),
                        last_seen_at: now_iso.to_string(),
                        resolved_at: None,
                    },
                );
                out.opened.push(key);
            }
            continue;
        };
        match (record.status, event.status) {
            (EventStatus::Active, EventStatus::Active) => {
                if record.last_seen_at.get(..10) < now_iso.get(..10) {
                    out.reaffirmed.push(key.clone());
                }
                out.updated.push(key);
            }
            (EventStatus::Active, EventStatus::Resolved) => {
                record.resolved_at = Some(now_iso.to_string());
                out.resolved.push(key);
            }
            (EventStatus::Resolved, EventStatus::Active) => {
                record.resolved_at = None;
                out.reopened.push(key);
            }
            (EventStatus::Resolved, EventStatus::Resolved) => {}
        }
        record.status = event.status;
        record.event_type.clone_from(&event.event_type);
        record.last_seen_at = now_iso.to_string();
    }
    enforce_capacity(&mut out, &latest);
    out
}

/// Drops the oldest resolved entries, then active entries absent from this read, and only then
/// declines newly opened ones so that tracked active events do not churn and re-alert.
fn enforce_capacity(
    out: &mut ServiceHealthTransition,
    latest: &BTreeMap<&str, &ObservedServiceHealthEvent>,
) {
    let excess = out.state.events.len().saturating_sub(MAX_TRACKED_EVENTS);
    if excess == 0 {
        return;
    }
    let opened: BTreeSet<&String> = out.opened.iter().collect();
    let mut candidates: Vec<(u8, String, String)> = out
        .state
        .events
        .iter()
        .filter_map(|(id, record)| {
            let (rank, age) = if record.status == EventStatus::Resolved {
                (0, record.resolved_at.clone().unwrap_or_default())
            } else if !latest.contains_key(id.as_str()) {
                (1, record.last_seen_at.clone())
            } else if opened.contains(id) {
                (2, String::new())
            } else {
                return None;
            };
            Some((rank, age, id.clone()))
        })
        .collect();
    candidates.sort();
    for (_, _, id) in candidates.into_iter().take(excess) {
        out.state.events.remove(&id);
        if let Some(index) = out.opened.iter().position(|o| *o == id) {
            out.opened.remove(index);
            out.untracked_over_capacity += 1;
        }
    }
}

/// `ServiceIssue` is the only outage. Severity below High records a Console alert without
/// webhook or email dispatch.
#[must_use]
pub fn service_health_alert_profile(event_type: &str) -> (&'static str, AlertSeverity) {
    match event_type.trim().to_ascii_lowercase().as_str() {
        "serviceissue" => (OUTAGE_ALERT_KIND, AlertSeverity::Critical),
        "securityadvisory" => ("service_health_security_advisory", AlertSeverity::High),
        "plannedmaintenance" => ("service_health_planned_maintenance", AlertSeverity::Low),
        "healthadvisory" => ("service_health_advisory", AlertSeverity::Low),
        "billing" => ("service_health_billing_notice", AlertSeverity::Low),
        _ => ("service_health_unclassified", AlertSeverity::Low),
    }
}

#[must_use]
pub fn plan_service_health_alerts(
    previous: &ServiceHealthState,
    transition: &ServiceHealthTransition,
    observed: &[ObservedServiceHealthEvent],
) -> Vec<ServiceHealthAlertOp> {
    let latest = latest_by_tracking_id(observed);
    let previous_kind = |id: &str| {
        previous
            .events
            .get(id)
            .map(|r| service_health_alert_profile(&r.event_type).0)
    };
    let raise = |id: &str| {
        latest.get(id).map(|event| {
            let (alert_kind, severity) = service_health_alert_profile(&event.event_type);
            ServiceHealthAlertOp::Raise {
                tracking_id: id.to_string(),
                alert_kind,
                severity,
            }
        })
    };
    let resolve = |id: &str, alert_kind| ServiceHealthAlertOp::Resolve {
        tracking_id: id.to_string(),
        alert_kind,
    };
    let mut ops: Vec<ServiceHealthAlertOp> = transition
        .opened
        .iter()
        .chain(&transition.reopened)
        .chain(&transition.reaffirmed)
        .filter_map(|id| raise(id))
        .collect();
    for id in &transition.updated {
        let current = latest
            .get(id.as_str())
            .map(|e| service_health_alert_profile(&e.event_type).0);
        let Some(old) = previous_kind(id).filter(|old| Some(*old) != current) else {
            continue;
        };
        ops.push(resolve(id, old));
        if !transition.reaffirmed.contains(id) {
            ops.extend(raise(id));
        }
    }
    for id in &transition.resolved {
        if let Some(kind) = previous_kind(id) {
            ops.push(resolve(id, kind));
        }
    }
    // Before lifecycle tracking every active event was raised as an outage. The first complete
    // read closes those alerts for events that are resolved or are not outages.
    if previous.last_complete_read_at.is_none() && transition.state.last_complete_read_at.is_some()
    {
        for (&id, event) in &latest {
            if !previous.events.contains_key(id)
                && (event.status == EventStatus::Resolved
                    || service_health_alert_profile(&event.event_type).0 != OUTAGE_ALERT_KIND)
            {
                ops.push(resolve(id, OUTAGE_ALERT_KIND));
            }
        }
    }
    ops
}

pub(crate) fn scope_for(subscription_id: &str) -> String {
    let digest = fdai_contracts::digest::sha256_hex_raw(subscription_id.as_bytes());
    format!("scope-{}", &digest[..16])
}

fn node_id(scope: &str, tracking_id: &str) -> String {
    let digest = fdai_contracts::digest::sha256_hex_raw(tracking_id.as_bytes());
    format!("service-health:{scope}:{}", &digest[..12])
}

/// Keeps only the SQLSTATE: server messages can echo identifiers and values.
pub(crate) fn pg_failure_code(error: &str) -> String {
    error
        .split(['\0', ' '])
        .find_map(|field| {
            field
                .strip_prefix('C')
                .filter(|code| code.len() == 5 && code.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()))
        })
        .map_or_else(
            || String::from("connection_or_protocol"),
            |code| format!("sqlstate_{code}"),
        )
}

async fn load_state(client: &mut PgWireClient, key: &str) -> Result<ServiceHealthState, String> {
    let key_q = pg_quote_literal(key);
    let result = client
        .simple_query(&format!(
            "SELECT value::text FROM state_kv WHERE key = {key_q} LIMIT 1"
        ))
        .await
        .map_err(|e| format!("state_read_failed:{}", pg_failure_code(&e)))?;
    match result.rows.first().and_then(|r| r.first()).and_then(Option::as_deref) {
        None => Ok(ServiceHealthState::default()),
        // Never overwrite a state that cannot be read back.
        Some(raw) => serde_json::from_str(raw).map_err(|_| String::from("state_unreadable")),
    }
}

async fn write_ontology_node(
    client: &mut PgWireClient,
    scope: &str,
    event: &ObservedServiceHealthEvent,
    now_iso: &str,
) -> Result<(), String> {
    let status = match event.status {
        EventStatus::Active => "Active",
        EventStatus::Resolved => "Resolved",
    };
    let id = node_id(scope, &event.tracking_id);
    let props = json!({
        "id": id,
        "name": event.title,
        "event_id": event.tracking_id,
        "event_type": event.event_type,
        "event_level": event.event_level,
        "status": status,
        "impact_start_time": event.impact_start_time,
        "last_update_time": event.last_update_time,
        "observed_at": now_iso,
        "source": "fdai.delivery.observation_campaign_collectors",
    });
    let nid_q = pg_quote_literal(&id);
    let props_q = pg_quote_literal(&props.to_string());
    let scope_like = pg_quote_literal(&format!("{scope}%"));
    let sql = format!(
        "WITH sc AS (SELECT id FROM ontology_resource WHERE id LIKE {scope_like} LIMIT 1), \
         up AS ( \
             INSERT INTO ontology_resource (id, object_type, properties, created_at, updated_at) \
             SELECT {nid_q}, 'ServiceHealthEvent', {props_q}::jsonb, NOW(), NOW() FROM sc \
             ON CONFLICT (id) DO UPDATE SET properties = EXCLUDED.properties, updated_at = NOW() \
             RETURNING id \
         ) \
         INSERT INTO ontology_link (link_type, from_id, to_id, properties) \
         SELECT 'affects_scope', up.id, sc.id, '{{}}'::jsonb FROM up, sc \
         ON CONFLICT (from_id, link_type, to_id) DO NOTHING;"
    );
    client
        .simple_query(&sql)
        .await
        .map(|_| ())
        .map_err(|e| format!("ontology_write_failed:{}", pg_failure_code(&e)))
}

fn alert_event(
    scope: &str,
    event: &ObservedServiceHealthEvent,
    alert_kind: &str,
    severity: AlertSeverity,
    now_iso: &str,
) -> OperationalAlertEvent {
    let day = now_iso.get(..10).unwrap_or(now_iso);
    let (id, kind, title) = (&event.tracking_id, &event.event_type, &event.title);
    OperationalAlertEvent {
        source: String::from(ALERT_SOURCE),
        alert_kind: alert_kind.to_string(),
        severity,
        subscription_id: scope.to_string(),
        resource_id: node_id(scope, id),
        title: format!("Azure Service Health {kind}: {title}"),
        summary: format!("Active Azure Service Health {kind} event {id}: {title}"),
        recommended_guard: (alert_kind == OUTAGE_ALERT_KIND)
            .then(|| String::from("azure_health_probe_and_availability_alert")),
        evidence_digest: format!("{id}:{day}"),
        observed_at: now_iso.to_string(),
    }
}

/// Applies one subscription read to the durable state in `state_kv` and emits its alerts.
///
/// Returns a bounded, secret-free reason when any part could not be persisted. A failed alert
/// resolution keeps the previous record so that the next cycle retries it.
pub async fn apply_service_health_read(
    client: &mut PgWireClient,
    read: &ServiceHealthRead,
    now_iso: &str,
) -> Result<(), String> {
    let scope = scope_for(&read.subscription_id);
    let key = format!("observation-campaign:service-health:{scope}");
    let previous = load_state(client, &key).await?;
    let mut next = advance_service_health_state(&previous, &scope, &read.events, read.gap, now_iso);
    let ops = plan_service_health_alerts(&previous, &next, &read.events);
    let latest = latest_by_tracking_id(&read.events);
    let mut failures = BTreeSet::new();
    if read.gap.is_none() {
        for (&id, event) in &latest {
            if next.state.events.contains_key(id) {
                if let Err(reason) = write_ontology_node(client, &scope, event, now_iso).await {
                    failures.insert(reason);
                }
            }
        }
    }
    for op in ops {
        match op {
            ServiceHealthAlertOp::Raise {
                tracking_id,
                alert_kind,
                severity,
            } => {
                if let Some(event) = latest.get(tracking_id.as_str()) {
                    let alert = alert_event(&scope, event, alert_kind, severity, now_iso);
                    let _ = dispatch_operational_alert(Some(&mut *client), alert).await;
                }
            }
            ServiceHealthAlertOp::Resolve {
                tracking_id,
                alert_kind,
            } => {
                let resource_id = node_id(&scope, &tracking_id);
                if let Err(error) = resolve_persisted_operational_alert(
                    client,
                    ALERT_SOURCE,
                    alert_kind,
                    &resource_id,
                )
                .await
                {
                    failures.insert(format!("alert_resolve_failed:{}", pg_failure_code(&error)));
                    match previous.events.get(&tracking_id) {
                        Some(record) => {
                            next.state.events.insert(tracking_id, record.clone());
                        }
                        None => {
                            next.state.events.remove(&tracking_id);
                        }
                    }
                    if previous.last_complete_read_at.is_none() {
                        next.state.last_complete_read_at = None;
                    }
                }
            }
        }
    }
    match serde_json::to_value(&next.state) {
        Ok(value) => {
            if let Err(error) = upsert_kv(client, &key, &value).await {
                failures.insert(format!("state_write_failed:{}", pg_failure_code(&error)));
            }
        }
        Err(_) => {
            failures.insert(String::from("state_serialization_failed"));
        }
    }
    if next.untracked_over_capacity > 0 {
        failures.insert(String::from("tracking_capacity_exceeded"));
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.into_iter().collect::<Vec<_>>().join(","))
    }
}

#[cfg(test)]
#[path = "observation_campaign_service_health_tests.rs"]
mod tests;
