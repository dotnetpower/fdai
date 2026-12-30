// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Work that the Core repeats by itself, from the result that each job writes after a run.

use super::*;

/// Key of the result, id for the page, and the usual seconds between two runs.
/// Zero means that the job runs only when the Core starts.
const JOBS: [(&str, &str, i64); 20] = [
    ("observation-campaign:source:inventory", "inventory", 60),
    ("observation-campaign:source:activity-log", "activity-log", 60),
    ("observation-campaign:source:metrics", "metrics", 60),
    ("observation-campaign:source:logs", "logs", 60),
    ("observation-campaign:source:rules", "rules", 120),
    ("observation-campaign:source:resource-health", "resource-health", 300),
    ("observation-campaign:source:service-health", "service-health", 300),
    ("observation-campaign:source:network-config", "network-config", 300),
    ("observation-campaign:source:guest-logs", "guest-logs", 300),
    ("observation-campaign:source:recovery", "recovery", 300),
    ("observation-campaign:source:cost", "cost", 14_400),
    ("observation-campaign:source:ai-agent-telemetry-delta", "ai-agents", 60),
    ("observation-campaign:source:pg-direct-access", "pg-direct-access", 60),
    ("runtime:cloud-defender-cves:v1", "defender-cves", 60),
    ("runtime:vulnerability-list:latest:v1", "package-vulnerabilities", 86_400),
    ("runtime:threat-feeds:latest:v1", "threat-feeds", 0),
    ("runtime:entra-log-analysis:latest", "entra-logs", 900),
    ("azure_inventory:recovery_points", "recovery-points", 3_600),
    ("runtime:startup-readiness:latest", "readiness", 60),
    ("catalog-sync:repository", "catalog", 0),
];

const INVENTORY_STATUS_KEY: &str = "inventory-observer:latest-status";

/// Fields of a result that the page can explain. Everything else stays in the database.
const FIELDS: &[&str] = &[
    "status", "error", "reason_codes", "duration_ms", "owner_agent", "items_observed",
    "degraded_items", "event_count", "row_count", "error_count", "open_findings",
    "compliant_checks", "abstained_checks", "resources_scanned", "targets_probed",
    "targets_succeeded", "observed_resources_count", "inserted_count", "updated_count",
    "deleted_count", "alerts_retained", "count", "decision", "poll_interval_secs", "exploited_cves",
];

fn jobs_sql() -> String {
    let keys = JOBS.iter().map(|job| format!("'{}'", job.0)).collect::<Vec<_>>().join(", ");
    let fields = FIELDS.iter().map(|field| format!("'{field}', value->'{field}'")).collect::<Vec<_>>().join(", ");
    format!(
        "SELECT key, jsonb_strip_nulls(jsonb_build_object({fields}, \
                  'measurement_state', value->'measurement_state', \
                  'signals', value->'summary'->'total_signals', \
                  'signins', value->'summary'->'signins_evaluated', \
                  'rules_count', value->'receipt'->'rules_count'))::text, \
                to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
         FROM state_kv WHERE key IN ({keys})"
    )
}

/// The jobs in the order of `JOBS`. A job without a result is left out: it may be switched off.
fn read_jobs(rows: &[Vec<Option<String>>]) -> Vec<Value> {
    JOBS.iter()
        .filter_map(|(key, id, interval)| {
            let row = rows.iter().find(|row| cell_str(row, 0) == *key)?;
            let mut item = parse_json_cell(row, 1);
            let fields = item.as_object_mut()?;
            // A job whose interval is a setting writes it itself.
            let interval = fields.remove("poll_interval_secs").and_then(|v| v.as_i64()).unwrap_or(*interval);
            fields.insert(String::from("id"), json!(id));
            fields.insert(String::from("interval_seconds"), json!(interval));
            fields.insert(String::from("last_run"), json!(cell_str(row, 2)));
            Some(item)
        })
        .collect()
}

/// Regular jobs and the last cycles of the inventory. `Null` when they could not be read.
pub(crate) async fn fetch_regular_jobs(db: &DbHandle) -> (Value, Value) {
    let jobs_sql = jobs_sql();
    let cycles_sql = format!(
        "SELECT COALESCE(value->'recent_cycles', '[]'::jsonb)::text \
         FROM state_kv WHERE key = '{INVENTORY_STATUS_KEY}' LIMIT 1"
    );
    let (jobs, cycles) = tokio::join!(
        db.query_single_readonly(&jobs_sql),
        db.query_single_readonly(&cycles_sql),
    );
    (
        jobs.map_or(Value::Null, |found| json!(read_jobs(&found.rows))),
        cycles.map_or(Value::Null, |found| {
            found.rows.first().map_or_else(|| json!([]), |row| parse_json_cell(row, 0))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_job_without_a_result_is_left_out_and_a_written_interval_wins() {
        let at = "2026-12-28T21:00:00Z";
        let row = |key: &str, value: Value| {
            vec![Some(key.to_string()), Some(value.to_string()), Some(at.to_string())]
        };
        let jobs = read_jobs(&[
            row("runtime:entra-log-analysis:latest", json!({"poll_interval_secs": 1800, "signals": 3})),
            row("observation-campaign:source:inventory", json!({"status": "healthy", "duration_ms": 847})),
        ]);
        assert_eq!(
            jobs,
            vec![
                json!({"id": "inventory", "interval_seconds": 60, "last_run": at, "status": "healthy", "duration_ms": 847}),
                json!({"id": "entra-logs", "interval_seconds": 1800, "last_run": at, "signals": 3}),
            ]
        );
    }
}
