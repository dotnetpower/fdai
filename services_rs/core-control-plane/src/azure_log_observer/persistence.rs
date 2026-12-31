// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! PostgreSQL persistence for observer outcomes: `state_kv` source status and idempotent
//! `inventory_observation_journal` receipts. Never writes to the hash-chained `audit_log`.

use super::activity_record;
use super::metrics::MetricsOutcome;
use super::activity_alerts::Threat;
use super::{format_utc_rfc3339_offset_secs, current_unix_secs, five_minute_slot_iso, sha256_hex, ActivityLogEventItem, ActivityLogOutcome, LogAnalyticsOutcome, LOG_OBSERVER_SOURCE_IDENTITY};
use crate::agent_runtime::{ObservedAnomaly, METRIC_STRESS};
use crate::operational_alert_dispatcher::{
    alert_id, record_security_alert, send_security_alert, AlertSeverity, OperationalAlertEvent,
};
use crate::subscription_shield_collector::parse_iso8601_utc_ms;
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgWireClient};
use fdai_http_runtime::serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::{Duration, Instant};

pub(super) async fn persist_metrics_outcome(
    client: &mut PgWireClient,
    outcome: &MetricsOutcome,
    now_iso: &str,
) -> Result<Vec<ObservedAnomaly>, String> {
    let reason_codes: Vec<&str> = if outcome.error.is_some() {
        vec!["metrics_query_error"]
    } else {
        Vec::new()
    };
    let samples_json: Vec<Value> = outcome
        .samples
        .iter()
        .map(|s| {
            json!({
                "resource_id": s.resource_id,
                "resource_name": s.resource_name,
                "resource_type": s.resource_type,
                "metric": s.metric_name,
                "unit": s.unit,
                "latest_value": s.latest_value,
                "latest_timestamp": s.latest_timestamp,
                "points": s.points,
            })
        })
        .collect();
    let val = json!({
        "source_id": "metrics",
        "domain": "metrics",
        "status": outcome.status,
        "coverage": outcome.coverage,
        "freshness": outcome.freshness,
        "owner_agent": "Heimdall",
        "duration_ms": outcome.duration_ms,
        "targets_probed": outcome.targets_probed,
        "targets_succeeded": outcome.targets_succeeded,
        "points_collected": outcome.points_collected,
        "samples": samples_json,
        "reason_codes": reason_codes,
        "error": outcome.error,
        "observed_at": now_iso,
    });
    upsert_state_kv(client, "observation-campaign:source:metrics", &val).await?;

    if outcome.error.is_none() && outcome.targets_succeeded > 0 {
        let sub_hash = &sha256_hex(outcome.subscription_id.as_bytes())[..16];
        let fallback_scope = format!("scope-{sub_hash}");
        let mut critical = Vec::new();
        for s in &outcome.samples {
            let sample_scope = s
                .resource_id
                .split('/')
                .next()
                .filter(|seg| seg.starts_with("scope-") && seg.len() > 6)
                .unwrap_or(&fallback_scope);
            if crate::azure_log_observer_telemetry::persist_metric_series_points(
                client, sample_scope, &s.resource_id, &s.resource_type, &s.metric_name,
                &s.series_points, s.latest_value, &s.latest_timestamp, now_iso,
            ).await && critical.len() < 16 {
                critical.push(ObservedAnomaly {
                    resource_id: s.resource_id.clone(),
                    resource_type: s.resource_type.clone(),
                    symptom: METRIC_STRESS,
                    detail: match s.latest_value {
                        Some(value) => format!("{} is at a critical level: {value:.2}", s.metric_name),
                        None => format!("{} is at a critical level", s.metric_name),
                    },
                });
            }
        }
        // The values are in the series and the latest state in `state_kv`. The journal only shows that
        // the source was read, once an hour.
        let hour = current_unix_secs() / 3_600;
        let idem_key = format!("azure-metrics-observer:{sub_hash}:hour:{hour}");
        let props_str = json!({
            "kind": "azure_monitor_metrics",
            "targets_probed": outcome.targets_probed,
            "targets_succeeded": outcome.targets_succeeded,
            "points_collected": outcome.points_collected,
            "duration_ms": outcome.duration_ms,
        })
        .to_string();
        let _ = insert_observation_journal(
            client,
            &idem_key,
            &format!("scope-{sub_hash}/azure-monitor-metrics"),
            "observability.metrics",
            "upsert",
            &props_str,
            &format!("scope-{sub_hash}"),
            "azure.monitor.metrics.read",
            "Succeeded",
            now_iso,
        )
        .await;
        return Ok(critical);
    }
    Ok(Vec::new())
}

pub(super) async fn persist_logs_outcome(
    client: &mut PgWireClient,
    outcome: &LogAnalyticsOutcome,
    now_iso: &str,
) -> Result<(), String> {
    let tables_json: Vec<Value> = outcome
        .tables
        .iter()
        .map(|(name, total, errors)| json!({ "table": name, "rows": total, "errors": errors }))
        .collect();
    let reason_codes: Vec<&str> = if outcome.error.is_some() {
        vec!["log_query_error"]
    } else {
        Vec::new()
    };
    let val = json!({
        "source_id": "logs",
        "domain": "logs",
        "status": outcome.status,
        "coverage": outcome.coverage,
        "freshness": outcome.freshness,
        "owner_agent": "Heimdall",
        "duration_ms": outcome.duration_ms,
        "row_count": outcome.total_rows,
        "error_count": outcome.error_rows,
        "tables": tables_json,
        "reason_codes": reason_codes,
        "error": outcome.error,
        "observed_at": now_iso,
    });
    upsert_state_kv(client, "observation-campaign:source:logs", &val).await?;

    if outcome.error.is_none() {
        let ws_hash = &sha256_hex(outcome.workspace_id.as_bytes())[..12];
        let configured_subs = crate::azure_log_observer_telemetry::parse_all_configured_subscriptions();
        let aligned_scope = if configured_subs.len() == 1 {
            format!("scope-{}", &sha256_hex(configured_subs[0].as_bytes())[..16])
        } else {
            format!("scope-log-{ws_hash}")
        };
        let slot = five_minute_slot_iso();
        for (tbl, tot, errs) in &outcome.tables {
            let rate = if *tot > 0 { (*errs as f64) / (*tot as f64) } else { 0.0 };
            crate::azure_log_observer_telemetry::persist_telemetry_series_point(
                client, &aligned_scope, &format!("log-analytics/{ws_hash}/{tbl}"), "observability.log-analytics",
                &format!("log_error_rate_{tbl}"), &slot, rate, if *errs > 0 { "warning" } else { "ok" }, None,
            ).await;
        }
        let hour = current_unix_secs() / 3_600;
        let subject_ref = format!("log-analytics/{ws_hash}");
        let idem_key = format!("azure-log-observer:logs:{ws_hash}:hour:{hour}:{}", outcome.error_rows > 0);
        let props_str = json!({
            "kind": "log_analytics_summary",
            "rows_30m": outcome.total_rows,
            "errors_30m": outcome.error_rows,
            "tables": tables_json,
            "duration_ms": outcome.duration_ms,
        })
        .to_string();
        insert_observation_journal(
            client,
            &idem_key,
            &subject_ref,
            "observability.log-analytics",
            "upsert",
            &props_str,
            &format!("scope-log-{ws_hash}"),
            "azure.log_analytics.query",
            if outcome.error_rows > 0 { "Warning" } else { "Succeeded" },
            now_iso,
        )
        .await?;
    }
    Ok(())
}

/// What a cycle did not store. The next read has to start before it.
#[derive(Debug, Default)]
pub(super) struct Left {
    /// The times of such events of a subscription, by its scope.
    pub(super) waiting: BTreeMap<String, Vec<i64>>,
    /// Threats that the Console does not have, so they raise their alert again.
    pub(super) unrecorded: BTreeSet<String>,
}

impl Left {
    pub(super) fn add(&mut self, ev: &ActivityLogEventItem) {
        if let Some(at) = parse_iso8601_utc_ms(&ev.timestamp) {
            self.waiting.entry(ev.scope_ref.clone()).or_default().push(at);
        }
    }
}

/// What the journal keeps of one event.
pub(super) fn event_properties(ev: &ActivityLogEventItem) -> Value {
    let safe = |text: &str| fdai_domain_core::telemetry_governance::redact_untrusted_log_payload(text).sanitized;
    json!({
        "operation": ev.operation,
        "status": ev.operation_status,
        "level": ev.level,
        "caller": safe(&ev.caller),
        "caller_ip": ev.caller_ip,
        "user_agent": safe(&ev.user_agent),
        "event_timestamp": ev.timestamp,
        "event_id": ev.event_id,
    })
}

/// How long a cycle stores events beyond its usual number, such as after a stop.
pub(super) const STORE_LIMIT: Duration = Duration::from_secs(60);

/// `threats` are the events that raise an alert now. Any other threat raised its alert before.
pub(super) async fn persist_activity_outcome(
    client: &mut PgWireClient,
    outcome: &ActivityLogOutcome,
    threats: &HashMap<String, Threat>,
    limit: Duration,
    now_iso: &str,
) -> Result<Left, String> {
    let (started, mut left) = (Instant::now(), Left::default());
    let reason_codes: Vec<&str> = if outcome.error.is_some() {
        vec!["activity_log_error"]
    } else {
        Vec::new()
    };
    let val = json!({
        "source_id": "activity-log",
        "domain": "activity-log",
        "status": outcome.status,
        "coverage": outcome.coverage,
        "freshness": outcome.freshness,
        "owner_agent": "Huginn",
        "duration_ms": outcome.duration_ms,
        "event_count": outcome.events.len(),
        "reason_codes": reason_codes,
        "error": outcome.error,
        "observed_at": now_iso,
    });
    upsert_state_kv(client, "observation-campaign:source:activity-log", &val).await?;

    // Append verified continuous Activity Log coverage receipt into the append-only
    // `operational_state_transition_coverage` ledger (one content-addressed entry per 5m UTC bucket
    // per subscription, strictly `complete=true, limitation=NULL, synthetic=false` only when the
    // live ARM Activity Log query succeeded without errors).
    if outcome.status == "healthy" && outcome.error.is_none() && !outcome.subscription_id.is_empty() {
        let bucket_5m = current_unix_secs() / 300;
        let scope_ref = format!("scope-{}", &sha256_hex(outcome.subscription_id.as_bytes())[..16]);
        let batch_id = format!(
            "sha256:{}",
            sha256_hex(format!("activity-log-batch:{scope_ref}:{bucket_5m}").as_bytes())
        );
        let coverage_id = format!(
            "sha256:{}",
            sha256_hex(format!("activity-log-coverage:{scope_ref}:{bucket_5m}").as_bytes())
        );
        let revision = format!("activity-log-5m-{bucket_5m}");
        let evidence_ref = format!("azure-activity-log:{scope_ref}:bucket-{bucket_5m}");
        let batch_q = pg_quote_literal(&batch_id);
        let cov_q = pg_quote_literal(&coverage_id);
        let subj_q = pg_quote_literal(&scope_ref);
        let rev_q = pg_quote_literal(&revision);
        let ev_q = pg_quote_literal(&evidence_ref);
        let batch_sql = format!(
            "INSERT INTO operational_state_transition_batch (batch_id, recorded_at) \
             VALUES ({batch_q}, NOW()) \
             ON CONFLICT (batch_id) DO NOTHING"
        );
        let cov_sql = format!(
            "INSERT INTO operational_state_transition_coverage ( \
                 coverage_id, batch_id, subject_ref, state_type, \
                 coverage_start_at, coverage_end_at, recorded_at, \
                 source_identity, source_revision, watermark, evidence_ref, \
                 complete, limitation, synthetic \
             ) VALUES ( \
                 {cov_q}, {batch_q}, {subj_q}, 'resource.management_event', \
                 NOW() - INTERVAL '15 minutes', NOW(), NOW(), \
                 'azure-activity-log', {rev_q}, {rev_q}, {ev_q}, \
                 TRUE, NULL, FALSE \
             ) ON CONFLICT (coverage_id) DO NOTHING"
        );
        if let Err(err) = client.simple_query(&batch_sql).await {
            eprintln!("[azure-log-observer] state-transition batch append skipped: {err}");
        } else if let Err(err) = client.simple_query(&cov_sql).await {
            eprintln!("[azure-log-observer] state-transition coverage append skipped: {err}");
        }
    }

    if !outcome.events.is_empty() {
        let finished = activity_record::finished_operations(&outcome.events);
        let running_since = format_utc_rfc3339_offset_secs(-activity_record::RUNNING_IS_RECORDED_AFTER_S);
        let mut others = 0;
        let mut waiting = 0;
        // Refused since the last event that was stored. An event that the database refuses while it
        // takes others must not hold the start of the next read back for ever.
        let mut refused = Vec::new();
        for ev in &outcome.events {
            let new_threat = threats.get(&ev.event_id);
            let threat_hits = if new_threat.is_some() { ev.threat_hits() } else { Vec::new() };
            // The limit protects the cycle time. It never applies to a threat, and what is left over
            // follows in the next cycle, because it is not remembered as stored.
            if threat_hits.is_empty() {
                if activity_record::was_stored(&ev.event_id) {
                    continue;
                }
                if others >= crate::azure_log_observer_telemetry::MAX_ACTIVITY_EVENTS_PERSISTED_PER_CYCLE && started.elapsed() >= limit {
                    waiting += 1;
                    left.add(ev);
                    continue;
                }
                others += 1;
            }
            let row_key = activity_record::record_key(ev, &finished, &running_since);
            let props_str = event_properties(ev).to_string();
            let obs_ts = if ev.timestamp.is_empty() {
                now_iso
            } else {
                ev.timestamp.as_str()
            };
            let mut is_stored = true;
            if let Some(idem_key) = &row_key {
                if let Err(err) = insert_observation_journal(
                    client, idem_key, &ev.resource_id, &ev.resource_type, "upsert",
                    &props_str, &ev.scope_ref, &ev.operation, &ev.operation_status, obs_ts,
                ).await {
                    is_stored = false;
                    refused.push(ev);
                    eprintln!("[azure-log-observer] activity journal insert error: {err}");
                } else {
                    refused.clear();
                }
            }
            // The series explains symptoms by changes, so reads, health events, and requests that did not
            // take effect are not part of it.
            if crate::telemetry_concept_map::is_config_change_activity(&ev.operation, &ev.operation_status, &ev.category) {
                crate::azure_log_observer_telemetry::persist_telemetry_series_point(
                    client, &ev.scope_ref, &ev.resource_id, &ev.resource_type,
                    &crate::telemetry_concept_map::activity_concept(&ev.operation), obs_ts, 1.0,
                    &ev.operation_status.to_ascii_lowercase(), Some(&ev.event_id),
                ).await;
            }
            // An unfinished operation without a row is looked at again: it may turn out to take long.
            if is_stored && (row_key.is_some() || !activity_record::may_be_recorded_later(ev)) {
                activity_record::remember_stored(&ev.event_id);
            }
            if let (Some(top_hit), Some(threat)) = (threat_hits.first(), new_threat) {
                let clean_eid: String = ev
                    .event_id
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                    .take(64)
                    .collect();
                if !clean_eid.is_empty() {
                    let kv_key = format!("runtime:threat-event:observer:{clean_eid}");
                    let kv_val = json!({
                        "id": format!("OBS-{clean_eid}"),
                        "detected_at": obs_ts,
                        "source_table": "azure_log_observer",
                        "surface": top_hit.rule.surface.as_str(),
                        "telemetry_kind": "exposure_surface",
                        "category": top_hit.rule.category.as_str(),
                        "severity": top_hit.rule.severity.as_str(),
                        "state": "open",
                        "rule_id": top_hit.rule.id,
                        "vector": top_hit.rule.title,
                        "observation": format!("Heimdall Activity Log observer matched {} ({}): {}", top_hit.rule.id, top_hit.rule.standard_ref, ev.operation),
                        "mitre": top_hit.rule.mitre,
                        "tier": top_hit.rule.tier.as_str(),
                        "agent": top_hit.rule.owner_agent,
                        "region": "global",
                        "subscription": ev.scope_ref,
                        "resource": ev.resource_id,
                        "resource_ref": ev.resource_id,
                        "synthetic": false
                    });
                    let _ = upsert_state_kv(client, &kv_key, &kv_val).await;
                    let event = OperationalAlertEvent {
                        source: String::from(crate::azure_log_observer_telemetry::ALERT_SOURCE),
                        alert_kind: String::from("activity_threat_hit"),
                        severity: AlertSeverity::parse_lossy(top_hit.rule.severity.as_str()),
                        subscription_id: ev.scope_ref.clone(),
                        resource_id: ev.resource_id.clone(),
                        title: format!("Activity Threat {}: {}", top_hit.rule.id, top_hit.rule.title),
                        summary: threat_summary(ev, top_hit.rule.mitre),
                        recommended_guard: Some(String::from("azure_diagnostic_settings_and_telemetry_watchdog")),
                        evidence_digest: clean_eid,
                        observed_at: obs_ts.to_string(),
                    };
                    // A second person who does the same is an alert of its own.
                    let part = format!("{}|{}", top_hit.rule.id, ev.caller);
                    let recorded = record_security_alert(client, &event, &part).await;
                    if recorded.stored.is_err() {
                        refused.push(ev);
                        left.unrecorded.insert(threat.key.clone());
                    }
                    if recorded.is_untold && threat.sends_message {
                        send_security_alert(client, &alert_id(&event, &part), &event).await;
                    }
                }
            }
        }
        refused.into_iter().for_each(|ev| left.add(ev));
        if waiting > 0 {
            eprintln!("[azure-log-observer] {waiting} activity events wait for the next cycle");
        }
    } else if outcome.error.is_none() {
        {
            let hour = current_unix_secs() / 3_600;
            let sub_hash = &sha256_hex(outcome.subscription_id.as_bytes())[..16];
            let idem_key = format!("azure-activity-log:heartbeat:{sub_hash}:hour:{hour}");
            let props_str = json!({
                "kind": "activity_log_poll",
                "events_30m": 0,
                "duration_ms": outcome.duration_ms,
            })
            .to_string();
            let _ = insert_observation_journal(
                client,
                &idem_key,
                &format!("scope-{sub_hash}/activity-log"),
                "observability.activity-log",
                "upsert",
                &props_str,
                &format!("scope-{sub_hash}"),
                "azure.activity_log.poll",
                "Succeeded",
                now_iso,
            )
            .await;
        }
    }
    Ok(left)
}

async fn upsert_state_kv(client: &mut PgWireClient, key: &str, value: &Value) -> Result<(), String> {
    let key_lit = pg_quote_literal(key);
    let val_lit = pg_quote_literal(&value.to_string());
    client
        .simple_query(&format!(
            "INSERT INTO state_kv (key, value, updated_at) VALUES ({key_lit}, {val_lit}::jsonb, NOW()) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()"
        ))
        .await
        .map(|_| ())
        .map_err(|e| format!("state_kv upsert failed: {e}"))
}

#[allow(clippy::too_many_arguments)]
async fn insert_observation_journal(
    client: &mut PgWireClient,
    idem_key: &str,
    subject_ref: &str,
    subject_type: &str,
    mutation_kind: &str,
    props_str: &str,
    scope_ref: &str,
    operation: &str,
    operation_status: &str,
    observed_iso: &str,
) -> Result<(), String> {
    insert_journal_row(
        client, idem_key, subject_ref, subject_type, mutation_kind, props_str, scope_ref, operation, operation_status,
        observed_iso, idem_key, "live",
    )
    .await
    .map(|_| ())
}

/// `revision` tells how the row got here: `live`, or [`super::history_fill::FILLED`] for the past.
/// Returns whether the row is new.
#[allow(clippy::too_many_arguments)]
pub(super) async fn insert_journal_row(
    client: &mut PgWireClient,
    idem_key: &str,
    subject_ref: &str,
    subject_type: &str,
    mutation_kind: &str,
    props_str: &str,
    scope_ref: &str,
    operation: &str,
    operation_status: &str,
    observed_iso: &str,
    source_event: &str,
    revision: &str,
) -> Result<bool, String> {
    let content_digest = format!("sha256:{}", sha256_hex(props_str.as_bytes()));
    let obs_seed = format!("{idem_key}|{content_digest}");
    let observation_id = format!("sha256:{}", sha256_hex(obs_seed.as_bytes()));
    let idem_short: String = idem_key.chars().take(500).collect();
    let subj_short: String = subject_ref.chars().take(500).collect();
    let effective_type = if subject_type.trim().is_empty() {
        "microsoft.resources/subscriptions"
    } else {
        subject_type.trim()
    };
    let source_event: String = if source_event.is_empty() { idem_key } else { source_event }.chars().take(500).collect();
    let type_short: String = effective_type.chars().take(500).collect();
    let op_short: String = operation.chars().take(200).collect();
    let st_short: String = operation_status.chars().take(100).collect();

    let (obs_kind, tombstone_confirmed) = if mutation_kind == "delete" {
        ("tombstone", "true")
    } else {
        ("partial", "false")
    };
    let sql = format!(
        "INSERT INTO inventory_observation_journal (\
         observation_id, content_digest, schema_version, idempotency_key, \
         subject_kind, observation_kind, mutation_kind, subject_ref, subject_type, \
         properties, property_mask, properties_complete, links_complete, tombstone_confirmed, \
         provider_ref, scope_ref, operation, operation_status, \
         source_identity, source_event_id, source_revision, \
         effective_at, observed_at, evidence_cutoff, recorded_at, projection_mode, ingested_at\
         ) VALUES (\
         {}, {}, '1.0.0', {}, \
         'object', {}, {}, {}, {}, \
         {}::jsonb, ARRAY[]::text[], false, false, {tombstone_confirmed}, \
         NULL, {}, {}, {}, \
         {}, {}, {}, \
         {}::timestamptz, {}::timestamptz, {}::timestamptz, NOW(), 'shadow', NOW()\
         ) ON CONFLICT DO NOTHING RETURNING 1",
        pg_quote_literal(&observation_id),
        pg_quote_literal(&content_digest),
        pg_quote_literal(&idem_short),
        pg_quote_literal(obs_kind),
        pg_quote_literal(mutation_kind),
        pg_quote_literal(&subj_short),
        pg_quote_literal(&type_short),
        pg_quote_literal(props_str),
        pg_quote_literal(scope_ref),
        pg_quote_literal(&op_short),
        pg_quote_literal(&st_short),
        pg_quote_literal(LOG_OBSERVER_SOURCE_IDENTITY),
        pg_quote_literal(&source_event),
        pg_quote_literal(revision),
        pg_quote_literal(observed_iso),
        pg_quote_literal(observed_iso),
        pg_quote_literal(observed_iso),
    );
    client
        .simple_query(&sql)
        .await
        .map(|stored| !stored.rows.is_empty())
        .map_err(|e| format!("journal insert failed: {e}"))
}

/// The act, who did it, and the threat. The account at the start of the details puts the alert to the other
/// alerts of the same work.
pub(super) fn threat_summary(ev: &ActivityLogEventItem, mitre: &str) -> String {
    let caller: String = ev.caller.trim().chars().filter(|c| !matches!(c, '[' | ']' | ';')).collect();
    let actor = if caller.is_empty() { String::new() } else { format!("actor={caller}; ") };
    format!("{operation} on {} ({mitre}) [{actor}op={operation}]", ev.resource_id, operation = ev.operation)
}
