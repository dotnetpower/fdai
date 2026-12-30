// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Opt-in Azure Service Health report signals.
//!
//! Maps the reads that the observation campaign already made into `report_signal` rows. It calls
//! no Azure API and grants no execution authority.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use crate::observation_campaign_service_health::{
    latest_by_tracking_id, pg_failure_code, scope_for, EventStatus, ObservedServiceHealthEvent,
    ServiceHealthRead,
};
use fdai_contracts::digest::sha256_hex_raw;
use fdai_domain_core::migrated::ontology_platform::service_health_queries::ServiceHealthEventType;
use fdai_domain_core::migrated::report_feed::models::{ReportCategory, ReportSignal, SignalKind};
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgWireClient};
use fdai_http_runtime::serde_json::json;
use std::collections::BTreeMap;

pub const ENABLE_ENV: &str = "FDAI_SERVICE_HEALTH_SIGNALS_ENABLED";

#[must_use]
pub fn signals_enabled(raw: Option<&str>) -> bool {
    raw.is_some_and(|value| value.trim() == "1")
}

/// One signal per active reviewed event. Each id carries the UTC day of `observed_at`, so the
/// idempotent insert re-affirms a still-active event once a day instead of on every cycle.
///
/// An active event of a type that is not reviewed (for example `Billing`) gets no event signal.
/// It makes the collection incomplete, so that it never reads as a clear scope.
#[must_use]
pub fn service_health_report_signals(
    read: &ServiceHealthRead,
    observed_at: &str,
) -> Vec<ReportSignal> {
    let scope = scope_for(&read.subscription_id);
    let day = observed_at.get(..10).unwrap_or(observed_at);
    let mut unreviewed = 0_usize;
    let mut active = Vec::new();
    for event in latest_by_tracking_id(&read.events).into_values() {
        if event.status != EventStatus::Active || starts_later(event, observed_at) {
            continue;
        }
        match ServiceHealthEventType::from_provider(&event.event_type) {
            Some(event_type) => active.push((event_type, event)),
            None => unreviewed += 1,
        }
    }
    let limitation = read
        .gap
        .or((read.unparsed_events > 0).then_some("unparseable_events"))
        .or((unreviewed > 0).then_some("unreviewed_event_type"));
    let mut common = BTreeMap::from([
        entry("source", "azure-service-health"),
        entry(
            "collection_complete",
            if limitation.is_none() { "true" } else { "false" },
        ),
        entry("execution_authority", "false"),
    ]);
    if let Some(reason) = limitation {
        common.extend([entry("collection_limitation", reason)]);
    }
    if unreviewed > 0 {
        common.extend([entry("unreviewed_event_count", &unreviewed.to_string())]);
    }
    if active.is_empty() {
        return limitation
            .map(|reason| source_gap(&scope, reason, observed_at, day, common))
            .into_iter()
            .collect();
    }
    active
        .into_iter()
        .map(|(event_type, event)| {
            let kind = event_type.as_str();
            let tracking_id = without_subscription(&event.tracking_id, &read.subscription_id, &scope);
            let title = without_subscription(&event.title, &read.subscription_id, &scope);
            let start = event.impact_start_time.as_deref().unwrap_or_default();
            let identity = format!("{scope}|{tracking_id}|{kind}|active|{start}");
            let level = known_level(event.event_level.as_deref());
            let mut metadata = common.clone();
            metadata.extend([
                entry("rule_id", &format!("service-health.{kind}")),
                entry("event_id", &tracking_id),
                entry("event_type", kind),
                entry("status", "active"),
            ]);
            if let Some((name, _)) = level {
                metadata.extend([entry("level", name)]);
            }
            if !start.is_empty() {
                metadata.extend([entry(
                    "impact_start_at",
                    &without_subscription(start, &read.subscription_id, &scope),
                )]);
            }
            ReportSignal {
                signal_id: format!(
                    "service-health:{kind}:{}",
                    short_digest(&format!("{identity}|{day}"))
                ),
                kind: SignalKind::ServiceHealth,
                category: if event_type == ServiceHealthEventType::SecurityAdvisory {
                    ReportCategory::Security
                } else {
                    ReportCategory::Workload
                },
                severity: severity(event_type, level.map(|(_, severity)| severity)).to_string(),
                resource_ref: scope.clone(),
                title: format!(
                    "[Azure Service Health] {kind}: {}",
                    title.split_whitespace().collect::<Vec<_>>().join(" ")
                ),
                detail: format!("event_type={kind}; status=active; impacted_resources=unknown"),
                occurred_at: observed_at.to_string(),
                evidence_refs: vec![format!(
                    "azure-service-health:{}",
                    sha256_hex_raw(identity.as_bytes())
                )],
                metadata,
            }
        })
        .collect()
}

fn source_gap(
    scope: &str,
    reason: &str,
    observed_at: &str,
    day: &str,
    mut metadata: BTreeMap<String, String>,
) -> ReportSignal {
    metadata.extend([entry("rule_id", "service-health.source_gap")]);
    let cause = if reason == "unreviewed_event_type" {
        "active events have no reviewed type"
    } else {
        "active events could not be read"
    };
    ReportSignal {
        signal_id: format!(
            "service-health:source_gap:{}",
            short_digest(&format!("gap|{scope}|{reason}|{day}"))
        ),
        kind: SignalKind::ServiceHealth,
        category: ReportCategory::Workload,
        severity: String::from("medium"),
        resource_ref: scope.to_string(),
        title: format!("[Azure Service Health] source gap: {cause}"),
        detail: format!("limitation={reason}; recorded_events=0"),
        occurred_at: observed_at.to_string(),
        evidence_refs: vec![format!(
            "azure-service-health-read:{}",
            sha256_hex_raw(format!("{scope}|{reason}|{observed_at}").as_bytes())
        )],
        metadata,
    }
}

fn entry(key: &str, value: &str) -> (String, String) {
    (key.to_string(), value.to_string())
}

fn short_digest(material: &str) -> String {
    sha256_hex_raw(material.as_bytes())[..32].to_string()
}

/// Scheduled events are not active yet. Provider and campaign times are both UTC RFC 3339.
fn starts_later(event: &ObservedServiceHealthEvent, observed_at: &str) -> bool {
    match (
        event.impact_start_time.as_deref().and_then(|t| t.get(..19)),
        observed_at.get(..19),
    ) {
        (Some(start), Some(now)) => start > now,
        _ => false,
    }
}

/// Returns the provider level name and the report severity that it stands for.
fn known_level(level: Option<&str>) -> Option<(&'static str, &'static str)> {
    match level?.trim().to_ascii_lowercase().as_str() {
        "critical" => Some(("critical", "critical")),
        "error" => Some(("error", "high")),
        "warning" => Some(("warning", "medium")),
        "informational" => Some(("informational", "low")),
        _ => None,
    }
}

/// An unknown level fails toward the more severe default, and no level lowers an outage or a
/// security advisory below `medium`.
fn severity(event_type: ServiceHealthEventType, level: Option<&'static str>) -> &'static str {
    use ServiceHealthEventType::{HealthAdvisory, PlannedMaintenance, SecurityAdvisory, ServiceIssue};
    let severity = level.unwrap_or(match event_type {
        ServiceIssue | SecurityAdvisory => "high",
        HealthAdvisory => "medium",
        PlannedMaintenance => "low",
    });
    if severity == "low" && matches!(event_type, ServiceIssue | SecurityAdvisory) {
        "medium"
    } else {
        severity
    }
}

fn without_subscription(text: &str, subscription_id: &str, scope: &str) -> String {
    if subscription_id.is_empty() {
        return text.to_string();
    }
    // ASCII lowercasing keeps byte offsets, so matches index into the original text.
    let needle = subscription_id.to_ascii_lowercase();
    let haystack = text.to_ascii_lowercase();
    let mut out = String::new();
    let mut copied = 0;
    for (start, found) in haystack.match_indices(&needle) {
        out.push_str(&text[copied..start]);
        out.push_str(scope);
        copied = start + found.len();
    }
    out.push_str(&text[copied..]);
    out
}

/// A single statement, so the rows of one read commit together and a failure leaves no open
/// transaction on the shared campaign connection.
fn insert_statement(signals: &[ReportSignal]) -> String {
    let rows: Vec<String> = signals
        .iter()
        .map(|signal| {
            let columns = [
                signal.signal_id.clone(),
                signal.kind.as_str().to_string(),
                signal.category.as_str().to_string(),
                signal.severity.clone(),
                signal.resource_ref.clone(),
                signal.title.clone(),
                signal.detail.clone(),
                signal.occurred_at.clone(),
                json!(signal.evidence_refs).to_string(),
                json!(signal.metadata).to_string(),
            ];
            let quoted: Vec<String> = columns.iter().map(|c| pg_quote_literal(c)).collect();
            format!("({})", quoted.join(", "))
        })
        .collect();
    format!(
        "INSERT INTO report_signal (signal_id, kind, category, severity, resource_ref, title, \
         detail, occurred_at, evidence_refs, metadata) VALUES {} \
         ON CONFLICT (signal_id) DO NOTHING",
        rows.join(", ")
    )
}

/// Records the signals of one subscription read. The failure reason keeps only the SQLSTATE.
pub async fn record_service_health_signals(
    client: &mut PgWireClient,
    read: &ServiceHealthRead,
    observed_at: &str,
) -> Result<(), String> {
    let signals = service_health_report_signals(read, observed_at);
    if signals.is_empty() {
        return Ok(());
    }
    client
        .simple_query(&insert_statement(&signals))
        .await
        .map(|_| ())
        .map_err(|e| format!("report_signal_write_failed:{}", pg_failure_code(&e)))
}

#[cfg(test)]
#[path = "service_health_report_signals_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "service_health_report_signals_pg_tests.rs"]
mod pg_tests;
