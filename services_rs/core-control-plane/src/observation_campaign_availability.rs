// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The record of when Azure Resource Health began to report another availability of a resource.
//!
//! Azure tells the state of now, so a change is what differs from the last state that was read. A state
//! that Azure does not know is no change. The first reading of a resource only sets where it starts.

use crate::observation_campaign_resource_health::ResourceHealth;
use fdai_contracts::digest::sha256_prefixed_hex;
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgWireClient};
use fdai_http_runtime::serde_json::{self, json, Value};
use std::collections::{BTreeMap, BTreeSet};

const LAST_STATES_KEY: &str = "resource-health:last-states";
/// Between readings that are further apart, the time of a change is not known well.
const CLOSE_READINGS_S: i64 = 30 * 60;
/// One statement holds at most this many changes.
const ROWS_IN_ONE_STATEMENT: usize = 200;

#[derive(Debug, PartialEq, Eq)]
struct Change {
    resource: String,
    from: String,
    to: String,
}

fn state_of(health: &ResourceHealth) -> Option<&'static str> {
    if health.is_available() {
        Some("available")
    } else if health.is_unavailable() {
        Some("unavailable")
    } else if health.is_degraded() {
        Some("degraded")
    } else {
        None
    }
}

/// Updates `last` with what Azure reports now and returns what changed.
fn changes(last: &mut BTreeMap<String, String>, observed: &[ResourceHealth]) -> Vec<Change> {
    let mut found = Vec::new();
    for health in observed {
        let Some(now) = state_of(health) else { continue };
        let resource = health.resource_ref();
        let before = last.insert(resource.clone(), now.to_string());
        if let Some(from) = before.filter(|from| from != now) {
            found.push(Change { resource, from, to: now.to_string() });
        }
    }
    found
}

/// Records the changes since the last reading, and once an hour for each subscription that it was read.
/// The states and their changes are stored together, so a failure repeats the comparison.
pub(crate) async fn record_changes(client: &mut PgWireClient, observed: &[ResourceHealth]) -> Result<(), String> {
    if observed.is_empty() {
        return Ok(());
    }
    let stored = client
        .simple_query(&format!(
            "SELECT value::text, extract(epoch FROM clock_timestamp())::bigint::text \
             FROM (SELECT 1) one LEFT JOIN state_kv ON key = '{LAST_STATES_KEY}'"
        ))
        .await?;
    let cell = |index: usize| stored.rows.first().and_then(|row| row.get(index)).and_then(|cell| cell.as_deref());
    let known: Value = cell(0).and_then(|text| serde_json::from_str(text).ok()).unwrap_or_default();
    let now_s: i64 = cell(1).and_then(|text| text.parse().ok()).ok_or("clock_not_readable")?;
    let mut states: BTreeMap<String, String> =
        serde_json::from_value(known["states"].clone()).unwrap_or_default();
    let is_close = known["read_s"].as_i64().is_some_and(|read| read + CLOSE_READINGS_S >= now_s);
    let found = changes(&mut states, observed);

    let mut sql = String::from("BEGIN;");
    let batch = sha256_prefixed_hex(format!("resource-health-batch:{now_s}").as_bytes());
    let batch = pg_quote_literal(&batch);
    sql.push_str(&format!(
        "INSERT INTO operational_state_transition_batch (batch_id, recorded_at) VALUES ({batch}, now()) \
         ON CONFLICT (batch_id) DO NOTHING;"
    ));
    for part in found.chunks(ROWS_IN_ONE_STATEMENT) {
        let rows: Vec<String> = part
            .iter()
            .map(|change| {
                let key = format!("resource-health:{}:{}:{}:{now_s}", change.resource, change.from, change.to);
                let digest = sha256_prefixed_hex(key.as_bytes());
                let source = pg_quote_literal(&format!("azure-resource-health:{digest}"));
                format!(
                    "({}, {batch}, {}, {}, 'Resource', 'resource.availability_state', {}, {}, 'observed', \
                     'provider', now(), now(), now(), 'azure-resource-health', {source}, \
                     'heimdall.resource-health', '1.0.0', 21600, {}, ARRAY[{source}], FALSE)",
                    pg_quote_literal(&digest),
                    // The digest keeps the key short, however long the name of the resource is.
                    pg_quote_literal(&format!("resource-health:{digest}")),
                    pg_quote_literal(&change.resource),
                    pg_quote_literal(&change.from),
                    pg_quote_literal(&change.to),
                    if is_close { 10_000 } else { 5_000 },
                )
            })
            .collect();
        sql.push_str(&format!(
            "INSERT INTO operational_state_transition (transition_id, batch_id, idempotency_key, subject_ref, \
               subject_type, state_type, from_state, to_state, lane, authority, effective_at, evidence_cutoff, \
               recorded_at, source_identity, source_revision, producer_id, producer_version, \
               freshness_ceiling_seconds, completeness_basis_points, evidence_refs, synthetic) \
             VALUES {} ON CONFLICT DO NOTHING;",
            rows.join(", ")
        ));
    }
    // Nobody can delete these rows, so there is only one an hour. What happens between two readings
    // stays unseen, so the coverage is never complete.
    let hour = now_s / 3_600;
    for scope in observed.iter().map(ResourceHealth::scope).collect::<BTreeSet<_>>() {
        let digest = sha256_prefixed_hex(format!("resource-health-coverage:{scope}:{hour}").as_bytes());
        let source = pg_quote_literal(&format!("azure-resource-health:{scope}:hour-{hour}"));
        sql.push_str(&format!(
            "INSERT INTO operational_state_transition_coverage (coverage_id, batch_id, subject_ref, state_type, \
               coverage_start_at, coverage_end_at, recorded_at, source_identity, source_revision, watermark, \
               evidence_ref, complete, limitation, synthetic) \
             VALUES ({}, {batch}, {}, 'resource.availability_state', now(), now(), now(), \
               'azure-resource-health', {source}, {source}, {source}, FALSE, 'snapshot_interval_only', FALSE) \
             ON CONFLICT (coverage_id) DO NOTHING;",
            pg_quote_literal(&digest),
            pg_quote_literal(&scope),
        ));
    }
    let known = json!({"read_s": now_s, "states": states}).to_string();
    sql.push_str(&format!(
        "INSERT INTO state_kv (key, value, updated_at) VALUES ('{LAST_STATES_KEY}', {}::jsonb, now()) \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = EXCLUDED.updated_at; COMMIT;",
        pg_quote_literal(&known)
    ));
    if let Err(error) = client.simple_query(&sql).await {
        let _ = client.simple_query("ROLLBACK").await;
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn health(name: &str, state: &str) -> ResourceHealth {
        let id = format!(
            "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg/providers/\
             Microsoft.Compute/virtualMachines/{name}"
        );
        let item = json!({"id": id, "properties": {"availabilityState": state}});
        ResourceHealth::parse("00000000-0000-0000-0000-000000000001", &item).unwrap()
    }

    #[test]
    fn a_first_reading_and_an_unknown_state_are_no_change() {
        let mut last = BTreeMap::new();
        assert!(changes(&mut last, &[health("vm-a", "Unavailable")]).is_empty());
        assert!(changes(&mut last, &[health("vm-a", "Unknown")]).is_empty());
        assert!(changes(&mut last, &[]).is_empty(), "a resource that is not listed");
        let found = changes(&mut last, &[health("vm-a", "Available")]);
        assert_eq!((found[0].from.as_str(), found[0].to.as_str()), ("unavailable", "available"));
        assert!(changes(&mut last, &[health("vm-a", "Available")]).is_empty());
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn each_change_is_recorded_once_with_the_reading_of_the_hour() {
        crate::test_database::with_test_database(|db| async move {
            let read = async |state: &str| {
                let mut client = PgWireClient::connect(&db.cfg).await.expect("connect");
                record_changes(&mut client, &[health("vm-a", state), health("vm-b", "Available")]).await.expect("recorded");
            };
            for state in ["Available", "Unavailable", "Unavailable", "Unknown", "Available"] {
                read(state).await;
            }
            let rows = db
                .query(
                    "SELECT regexp_replace(subject_ref, '.*/', ''), from_state, to_state, completeness_basis_points::text \
                     FROM operational_state_transition ORDER BY recorded_at",
                )
                .await;
            assert_eq!(rows, [["vm-a", "available", "unavailable", "10000"], ["vm-a", "unavailable", "available", "10000"]]);
            let hours = db.query("SELECT 1 FROM operational_state_transition_coverage WHERE NOT complete").await.len();
            assert!((1..=2).contains(&hours), "one row an hour, not one a reading: {hours}");

            // After a long stop, nobody knows well when the state changed.
            db.query("UPDATE state_kv SET value = jsonb_set(value, '{read_s}', '0') WHERE key = 'resource-health:last-states'").await;
            read("Degraded").await;
            let rows = db.query("SELECT completeness_basis_points::text FROM operational_state_transition WHERE to_state = 'degraded'").await;
            assert_eq!(rows, [["5000"]]);
        })
        .await;
    }
}
