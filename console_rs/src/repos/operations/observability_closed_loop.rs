// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Unified Operations End-to-End Observability Closed-Loop Repository
//! (`GET /api/v1/operations/observability-closed-loop`).
//!
//! Combines bounded read-only PostgreSQL snapshots of all 4 closed-loop pillars:
//! 1. **Collection**: live dynamic source freshness (`observation-campaign:source:*`)
//! 2. **Distillation**: open `preventive_guard_gaps` & `unauthorized_change_finding`
//! 3. **Analysis**: latest `temporal-causal:latest-rca` + `hot_domain_calibration_state`
//! 4. **Alerting**: live `runtime:operational-alert:*` feed

use crate::db::{cell_i64, cell_str, DbHandle};
use crate::repos::overview::{current_incident_sql, incident_state_sql};
use fdai_adapter_postgres::pg_quote_literal;
use serde_json::{json, Value};

use super::part1_parse_json_cell::parse_json_cell;
use super::source_freshness::build_source_health_entry;

pub async fn fetch_observability_closed_loop(db: &DbHandle) -> Value {
    if !db.is_configured() {
        return db.not_measured(
            "operations",
            "/api/v1/operations/observability-closed-loop",
            "postgres_unconfigured",
        );
    }

    let sources_sql = "SELECT key, value::text, \
                              to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                              GREATEST(0, EXTRACT(EPOCH FROM (NOW() - updated_at))::bigint) \
                       FROM state_kv \
                       WHERE key LIKE 'observation-campaign:source:%' \
                       ORDER BY key ASC LIMIT 24";

    let alerts_sql = "SELECT key, value::text, \
                             to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                      FROM state_kv \
                      WHERE key LIKE 'runtime:operational-alert:%' \
                      ORDER BY updated_at DESC LIMIT 32";

    let rca_sql = "SELECT value::text, \
                          to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                   FROM state_kv \
                   WHERE key = 'temporal-causal:latest-rca' LIMIT 1";

    let gaps_sql = "SELECT resource_id, resource_type, failure_class, missing_guard, reason, \
                           to_char(detected_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                    FROM preventive_guard_gaps \
                    WHERE resolved_at IS NULL \
                    ORDER BY detected_at DESC LIMIT 16";

    let unchg_sql = "SELECT finding_id, resource_id, actor_principal, source_feed, severity, \
                            to_char(detected_at_utc AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                     FROM unauthorized_change_finding \
                     WHERE matched_change_id IS NULL \
                     ORDER BY detected_at_utc DESC LIMIT 16";

    let hot_sql = "SELECT domain_slug, rolling_brier_ema, last_calibration_drift, \
                          total_settlements, total_hot_vetoes, zero_gain_streak \
                   FROM hot_domain_calibration_state \
                   ORDER BY updated_at DESC LIMIT 16";

    let (src_res, alert_res, rca_res, gap_res, unchg_res, hot_res) = tokio::join!(
        db.query_single_readonly(sources_sql),
        db.query_single_readonly(alerts_sql),
        db.query_single_readonly(rca_sql),
        db.query_single_readonly(gaps_sql),
        db.query_single_readonly(unchg_sql),
        db.query_single_readonly(hot_sql),
    );

    let counts = fetch_closed_loop_live_counts(db).await;
    let (Ok(src_res), Ok(alert_res), Ok(rca_res), Ok(gap_res), Ok(unchg_res), Ok(hot_res), Some(counts)) =
        (src_res, alert_res, rca_res, gap_res, unchg_res, hot_res, counts)
    else {
        return db.not_measured(
            "operations",
            "/api/v1/operations/observability-closed-loop",
            "postgres_unreachable",
        );
    };

    let sources: Vec<Value> = src_res
        .rows
        .iter()
        .map(|r| build_source_health_entry(r))
        .collect();

    let alerts: Vec<Value> = alert_res
        .rows
        .iter()
        .map(|r| {
            let mut v = parse_json_cell(r, 1);
            if let Some(obj) = v.as_object_mut() {
                obj.insert(String::from("kv_key"), json!(cell_str(r, 0)));
                obj.insert(String::from("updated_at"), json!(cell_str(r, 2)));
            }
            v
        })
        .collect();

    let latest_rca: Value = rca_res
        .rows
        .first()
        .map(|r| parse_json_cell(r, 0))
        .unwrap_or(Value::Null);

    let open_gaps: Vec<Value> = gap_res
        .rows
        .iter()
        .map(|r| {
            json!({
                "resource_id": cell_str(r, 0),
                "resource_type": cell_str(r, 1),
                "failure_class": cell_str(r, 2),
                "missing_guard": cell_str(r, 3),
                "reason": cell_str(r, 4),
                "detected_at": cell_str(r, 5),
            })
        })
        .collect();

    let unauthorized_changes: Vec<Value> = unchg_res
        .rows
        .iter()
        .map(|r| {
            json!({
                "finding_id": cell_str(r, 0),
                "resource_id": cell_str(r, 1),
                "actor_principal": cell_str(r, 2),
                "source_feed": cell_str(r, 3),
                "severity": cell_str(r, 4),
                "detected_at": cell_str(r, 5),
            })
        })
        .collect();

    let hot_calibration: Vec<Value> = hot_res
        .rows
        .iter()
        .map(|r| {
            json!({
                "domain_slug": cell_str(r, 0),
                "rolling_brier_ema": cell_str(r, 1).parse::<f64>().ok(),
                "last_calibration_drift": cell_str(r, 2).parse::<f64>().ok(),
                "total_settlements": cell_i64(r, 3).unwrap_or(0),
                "total_hot_vetoes": cell_i64(r, 4).unwrap_or(0),
                "zero_gain_streak": cell_i64(r, 5).unwrap_or(0),
            })
        })
        .collect();

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "execution_authority": false,
        "self_reward": 0.0,
        "summary": {
            "sources_tracked": sources.len(),
            "active_alerts": counts.0,
            "open_preventive_guard_gaps": counts.1,
            "unauthorized_changes": counts.2,
            "hot_domains_calibrated": hot_calibration.len(),
            "latest_rca_present": !latest_rca.is_null(),
        },
        "sources": sources,
        "alerts": alerts,
        "latest_rca": latest_rca,
        "open_preventive_guard_gaps": open_gaps,
        "unauthorized_changes": unauthorized_changes,
        "hot_calibration": hot_calibration,
    })
}

/// Single-roundtrip read-only counter snapshot for `/api/v1/operations/live/stream` SSE ticks.
/// Returns `(open_operational_alerts, open_preventive_guard_gaps, unauthorized_changes_open, latest_rca_present)`,
/// or nothing when they could not be read.
pub async fn fetch_closed_loop_live_counts(db: &DbHandle) -> Option<(i64, i64, i64, bool)> {
    if !db.is_configured() {
        return None;
    }
    let sql = "SELECT \
        (SELECT count(*) FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' AND COALESCE(value->>'state', 'open') = 'open'), \
        (SELECT count(*) FROM preventive_guard_gaps WHERE resolved_at IS NULL), \
        (SELECT count(*) FROM unauthorized_change_finding WHERE matched_change_id IS NULL), \
        (SELECT count(*) FROM state_kv WHERE key = 'temporal-causal:latest-rca')";
    let qr = db.query_single_readonly(sql).await.ok()?;
    let r = qr.rows.first()?;
    Some((cell_i64(r, 0)?, cell_i64(r, 1)?, cell_i64(r, 2)?, cell_i64(r, 3)? > 0))
}

/// The time tells an act that a person already judged from one that came later.
fn mark_acknowledged(alert: &mut Value, actor: &str) {
    if let Some(fields) = alert.as_object_mut() {
        fields.insert(String::from("state"), json!("acknowledged"));
        fields.insert(String::from("acknowledged_by"), json!(actor));
        fields.insert(
            String::from("acknowledged_at"),
            json!(fdai_http_runtime::format_utc_rfc3339_now()),
        );
    }
}

pub(super) fn is_alert_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
}

/// Whether an alert kind reports an act or an attack, and not a state of the service.
pub(super) fn is_security_alert(kind: &str) -> bool {
    let kind = kind.to_ascii_lowercase();
    kind.starts_with("fdai.mon.")
        || ["security", "threat", "honeytoken", "attack", "unauthorized", "access_denied"]
            .iter()
            .any(|word| kind.contains(word))
}

/// Reads an open alert that a person is about to judge.
pub(crate) async fn read_open_alert(
    db: &DbHandle,
    alert_id: &str,
) -> Result<Value, (u16, &'static str)> {
    let alert = read_alert_to_change(db, alert_id).await?;
    if alert.get("state").and_then(Value::as_str).unwrap_or("open") != "open" {
        return Err((409, "alert_already_handled"));
    }
    Ok(alert)
}

async fn read_alert_to_change(db: &DbHandle, alert_id: &str) -> Result<Value, (u16, &'static str)> {
    if !is_alert_id(alert_id) {
        return Err((400, "invalid_alert_id"));
    }
    if !db.is_configured() {
        return Err((503, "postgres_unconfigured"));
    }
    if !db.mutations_allowed() {
        return Err((403, "db_writes_disabled"));
    }
    let sql = format!(
        "SELECT value::text FROM state_kv WHERE key = {} LIMIT 1",
        pg_quote_literal(&format!("runtime:operational-alert:{alert_id}"))
    );
    let rows = db.query_single_readonly(&sql).await.map_err(|_| (503, "postgres_unreachable"))?;
    rows.rows.first().map(|row| parse_json_cell(row, 0)).ok_or((404, "alert_not_found"))
}

/// The newest incident of each alert that opened one: its ID and whether it is still open.
pub(crate) async fn incidents_by_alert(
    db: &DbHandle,
) -> std::collections::HashMap<String, (String, bool)> {
    let sql = concat!(
        "SELECT correlation_id, ",
        incident_state_sql!(),
        " NOT IN ('resolved', 'closed'), \
         COALESCE(history->0->'entry'->'source_alert_ids', '[]')::text \
         FROM operator_incident_projection WHERE ",
        current_incident_sql!(),
        " AND correlation_id LIKE 'inc-evi-%' ORDER BY last_seq DESC LIMIT 500"
    );
    let mut incidents = std::collections::HashMap::new();
    let Ok(result) = db.query_single_readonly(sql).await else { return incidents };
    for row in &result.rows {
        let incident = (cell_str(row, 0), cell_str(row, 1) == "t");
        for alert_id in parse_json_cell(row, 2).as_array().into_iter().flatten().filter_map(Value::as_str) {
            incidents.entry(alert_id.to_string()).or_insert_with(|| incident.clone());
        }
    }
    let promoted = db.query_single_readonly(
        "SELECT value->>'alert_id', concat_ws('|', value->>'category', value->>'vector', lower(value->>'resource_ref')), value->>'acknowledged_at' \
         FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' AND value->>'disposition' = 'promoted' \
           AND COALESCE(value->>'resource_ref', '') <> '' ORDER BY 3, 1 LIMIT 2000",
    );
    if let Ok(promoted) = promoted.await {
        join_repeats(&mut incidents, promoted.rows.iter().map(|row| (cell_str(row, 0), cell_str(row, 1), cell_str(row, 2))));
    }
    incidents
}

/// Core adds a promoted alert to the incident of the same problem for a week, without a new record. So it is
/// found by its kind, title and resource. `promoted` is sorted by time.
fn join_repeats(incidents: &mut std::collections::HashMap<String, (String, bool)>, promoted: impl Iterator<Item = (String, String, String)>) {
    const WEEK_S: i64 = 7 * 86_400;
    let mut firsts = std::collections::HashMap::<String, (i64, String)>::new();
    for (alert, problem, at) in promoted {
        let Some(at) = fdai_domain_core::anti_hallucination::parse_rfc3339_epoch_secs(&at) else { continue };
        match firsts.get(&problem) {
            Some((first, id)) if at - first <= WEEK_S => {
                if let (false, Some(incident)) = (incidents.contains_key(&alert), incidents.get(id).cloned()) {
                    incidents.insert(alert, incident);
                }
            }
            _ => { firsts.insert(problem, (at, alert)); }
        }
    }
}

/// Stores what a person decided about an alert. Returns whether it was stored. Core reads the
/// decision and opens the incident of a promoted alert.
pub(crate) async fn record_alert_disposition(
    db: &DbHandle,
    alert_id: &str,
    mut alert: Value,
    actor: &str,
    disposition: &str,
    reason: &str,
) -> bool {
    let kind = ["category", "alert_kind"]
        .iter()
        .filter_map(|key| alert.get(*key).and_then(Value::as_str))
        .find(|kind| !kind.trim().is_empty())
        .unwrap_or("");
    let class = if is_security_alert(kind) { "security" } else { "service" };
    mark_acknowledged(&mut alert, actor);
    if let Some(fields) = alert.as_object_mut() {
        fields.insert(String::from("disposition"), json!(disposition));
        fields.insert(String::from("disposition_reason"), json!(reason));
        fields.insert(String::from("disposition_class"), json!(class));
    }
    db.execute_audited_kv_mutation(
        &format!("runtime:operational-alert:{alert_id}"),
        &alert.to_string(),
        actor,
        &format!("operations.alert.{disposition}"),
        &format!("ops-alert-{disposition}:{alert_id}:{}", fdai_http_runtime::format_utc_rfc3339_now()),
    )
    .await
    .is_ok()
}

/// Marks one open alert as checked and keeps who did it.
async fn acknowledge_open_alert(
    db: &DbHandle,
    alert_id: &str,
    actor: &str,
) -> Result<(), (u16, &'static str)> {
    let mut alert = read_open_alert(db, alert_id).await?;
    mark_acknowledged(&mut alert, actor);
    db.execute_audited_kv_mutation(
        &format!("runtime:operational-alert:{alert_id}"),
        &alert.to_string(),
        actor,
        "operations.alert.acknowledge",
        &format!("ops-alert-ack:{alert_id}:{}", fdai_http_runtime::format_utc_rfc3339_now()),
    )
    .await
    .map(|_| ())
    .map_err(|_| (403, "mutation_denied"))
}

fn acknowledging_actor(actor: &str) -> &str {
    match actor.trim() {
        "" => "operator",
        actor => actor,
    }
}

/// Persists an audited operator acknowledgment on `runtime:operational-alert:<alert_id>` in `state_kv`.
pub async fn acknowledge_operational_alert(
    db: &DbHandle,
    alert_id: &str,
    actor: &str,
) -> (u16, Value) {
    let clean = alert_id.trim();
    let actor = acknowledging_actor(actor);
    match acknowledge_open_alert(db, clean, actor).await {
        Ok(()) => (
            200,
            json!({
                "status": "acknowledged",
                "alert_id": clean,
                "acknowledged": true,
                "acknowledged_by": actor,
                "execution_authority": false,
            }),
        ),
        Err((code, status)) => (
            code,
            json!({ "status": status, "acknowledged": false, "execution_authority": false }),
        ),
    }
}

/// The most alerts that one request may acknowledge.
const ACKNOWLEDGE_LIMIT: usize = 200;

/// Acknowledges alerts of one kind together. Each alert keeps its own audit entry, and an alert
/// that somebody handled in the meantime stays as it is.
pub async fn acknowledge_operational_alerts(
    db: &DbHandle,
    alert_ids: &[&str],
    actor: &str,
) -> (u16, Value) {
    let ids: std::collections::BTreeSet<&str> = alert_ids.iter().map(|id| id.trim()).collect();
    if ids.is_empty() || ids.len() > ACKNOWLEDGE_LIMIT || !ids.iter().all(|id| is_alert_id(id)) {
        return (
            400,
            json!({ "status": "invalid_alert_ids", "acknowledged": false, "execution_authority": false }),
        );
    }
    let actor = acknowledging_actor(actor);
    let (mut done, mut already_handled) = (Vec::new(), 0);
    let mut stopped = None;
    for id in &ids {
        match acknowledge_open_alert(db, id, actor).await {
            Ok(()) => done.push(*id),
            Err((404 | 409, _)) => already_handled += 1,
            Err(failure) => {
                stopped = Some(failure);
                break;
            }
        }
    }
    let acknowledged = done.len();
    let (code, status) = match stopped {
        Some((code, status)) if acknowledged == 0 => (code, status),
        Some((_, status)) => (200, status),
        None => (200, "acknowledged"),
    };
    (
        code,
        json!({
            "status": status,
            "acknowledged": stopped.is_none(),
            "acknowledged_count": acknowledged,
            // Only these can be taken back as one step.
            "acknowledged_ids": done,
            "already_handled_count": already_handled,
            "remaining_count": ids.len() - acknowledged - already_handled,
            "acknowledged_by": actor,
            "execution_authority": false,
        }),
    )
}

/// Takes back an acknowledgement that the same person gave. An alert that became an incident, that was
/// judged as planned work, or that somebody else checked stays as it is.
async fn reopen_own_alert(db: &DbHandle, alert_id: &str, actor: &str) -> Result<(), (u16, &'static str)> {
    let mut alert = read_alert_to_change(db, alert_id).await?;
    let text = |key: &str| alert[key].as_str().unwrap_or("");
    if text("state") != "acknowledged" || text("acknowledged_by") != actor || !text("disposition").is_empty() {
        return Err((409, "not_your_acknowledgement"));
    }
    if let Some(fields) = alert.as_object_mut() {
        fields.insert(String::from("state"), json!("open"));
        fields.remove("acknowledged_by");
        fields.remove("acknowledged_at");
    }
    db.execute_audited_kv_mutation(
        &format!("runtime:operational-alert:{alert_id}"),
        &alert.to_string(),
        actor,
        "operations.alert.reopen",
        &format!("ops-alert-reopen:{alert_id}:{}", fdai_http_runtime::format_utc_rfc3339_now()),
    )
    .await
    .map(|_| ())
    .map_err(|_| (403, "mutation_denied"))
}

/// Undo of `acknowledge_operational_alerts`. Each alert keeps its own audit entry.
pub async fn reopen_acknowledged_alerts(db: &DbHandle, alert_ids: &[&str], actor: &str) -> (u16, Value) {
    let ids: std::collections::BTreeSet<&str> = alert_ids.iter().map(|id| id.trim()).collect();
    if ids.is_empty() || ids.len() > ACKNOWLEDGE_LIMIT || !ids.iter().all(|id| is_alert_id(id)) {
        return (400, json!({ "error": "invalid_alert_ids", "reopened": false }));
    }
    let actor = acknowledging_actor(actor);
    let (mut reopened, mut kept) = (0, 0);
    for id in &ids {
        match reopen_own_alert(db, id, actor).await {
            Ok(()) => reopened += 1,
            Err((404 | 409, _)) => kept += 1,
            Err((code, error)) => {
                let code = if reopened == 0 { code } else { 200 };
                return (code, json!({ "error": error, "reopened": false, "reopened_count": reopened, "kept_count": kept }));
            }
        }
    }
    (200, json!({ "reopened": true, "reopened_count": reopened, "kept_count": kept }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn closed_loop_repo_returns_honest_not_measured_when_db_unconfigured() {
        let db = DbHandle::from_dsn_opt(None, Default::default());
        let val = fetch_observability_closed_loop(&db).await;
        assert_eq!(val["measurement_status"], "not-measured");
        assert_eq!(val["reason"], "postgres_unconfigured");

        let (code_bad, body_bad) = acknowledge_operational_alert(&db, "bad;sql", "op").await;
        assert_eq!(code_bad, 400);
        assert_eq!(body_bad["acknowledged"], false);

        let (code_unconf, _) = acknowledge_operational_alert(&db, "abc1234567890def", "op").await;
        assert_eq!(code_unconf, 503);

        let (code, _) = acknowledge_operational_alerts(&db, &[], "op").await;
        assert_eq!(code, 400);
        let (code, _) = acknowledge_operational_alerts(&db, &["a1", "bad;sql"], "op").await;
        assert_eq!(code, 400);
        let many: Vec<String> = (0..=ACKNOWLEDGE_LIMIT).map(|n| format!("a{n}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        let (code, _) = acknowledge_operational_alerts(&db, &many, "op").await;
        assert_eq!(code, 400);
        let (code, body) = acknowledge_operational_alerts(&db, &["a1"], "op").await;
        assert_eq!((code, body["acknowledged"].as_bool()), (503, Some(false)));
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_failed_read_is_not_measured_and_totals_are_not_cut() {
        let graph = crate::repos::test_graph::TestGraph::create("closed_loop", &[], &[]).await;
        graph
            .run(
                "CREATE TABLE state_kv (key text, value jsonb, updated_at timestamptz DEFAULT now()); \
                 CREATE TABLE preventive_guard_gaps (resource_id text, resource_type text, failure_class text, \
                   missing_guard text, reason text, detected_at timestamptz DEFAULT now(), resolved_at timestamptz); \
                 CREATE TABLE unauthorized_change_finding (finding_id text, resource_id text, actor_principal text, \
                   source_feed text, severity text, detected_at_utc timestamptz, matched_change_id text); \
                 INSERT INTO preventive_guard_gaps SELECT 'r' || n, 't', 'f', 'g', 'why' FROM generate_series(1, 20) n; \
                 INSERT INTO state_kv SELECT 'runtime:operational-alert:' || n, \
                   jsonb_build_object('state', CASE WHEN n = 1 THEN 'open' ELSE 'resolved' END) FROM generate_series(1, 3) n",
            )
            .await;
        let failed = fetch_observability_closed_loop(&graph.db).await;
        graph
            .run(
                "CREATE TABLE hot_domain_calibration_state (domain_slug text, rolling_brier_ema float8, \
                 last_calibration_drift float8, total_settlements bigint, total_hot_vetoes bigint, \
                 zero_gain_streak bigint, updated_at timestamptz)",
            )
            .await;
        let read = fetch_observability_closed_loop(&graph.db).await;
        graph.remove().await;

        assert_eq!(failed["measurement_status"], "not-measured");
        assert_eq!(read["measurement_status"], "measured");
        assert_eq!(read["summary"]["active_alerts"], 1);
        assert_eq!(read["summary"]["open_preventive_guard_gaps"], 20);
        assert_eq!(read["open_preventive_guard_gaps"].as_array().map(Vec::len), Some(16));
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_judged_alert_keeps_the_decision_and_cannot_be_judged_again() {
        let graph = crate::repos::test_graph::TestGraph::create("alert_decision", &[], &[]).await;
        graph
            .run(
                "CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now()); \
                 INSERT INTO state_kv VALUES ('runtime:operational-alert:a1', '{\"state\": \"open\", \"vector\": \"T\", \"category\": \"fdai.mon.al-14\"}')",
            )
            .await;
        let db = graph.writable();
        let alert = read_open_alert(&db, "a1").await;
        let missing = read_open_alert(&db, "a2").await;
        let is_stored = match alert {
            Ok(alert) => {
                record_alert_disposition(&db, "a1", alert, "op", "expected_work", "planned").await
            }
            Err(_) => false,
        };
        let again = read_open_alert(&db, "a1").await;
        graph
            .run(
                "CREATE TABLE operator_incident_projection (correlation_id text, canonical_incident_id text, \
                   canonical_incident_number text, projected_state text, has_canonical_incident bool, \
                   valid_to_seq bigint, last_seq bigint, history jsonb); \
                 INSERT INTO operator_incident_projection VALUES \
                   ('inc-evi-x-1', 'i1', 'n1', 'closed', true, NULL, 1, '[{\"entry\": {\"source_alert_ids\": [\"a1\", \"a3\"]}}]'), \
                   ('inc-evi-x-2', 'i2', 'n2', 'open', true, NULL, 2, '[{\"entry\": {\"source_alert_ids\": [\"a1\"]}}]')",
            )
            .await;
        let incidents = incidents_by_alert(&db).await;
        let stored = db
            .query_single_readonly("SELECT value::text FROM state_kv WHERE key = 'runtime:operational-alert:a1'")
            .await
            .map(|result| parse_json_cell(&result.rows[0], 0));
        graph.remove().await;

        assert!(is_stored);
        assert_eq!(incidents["a1"], (String::from("inc-evi-x-2"), true));
        assert_eq!(incidents["a3"], (String::from("inc-evi-x-1"), false));
        assert_eq!(missing.unwrap_err(), (404, "alert_not_found"));
        assert_eq!(again.unwrap_err(), (409, "alert_already_handled"));
        let stored = stored.unwrap();
        assert_eq!((&stored["state"], &stored["vector"]), (&json!("acknowledged"), &json!("T")));
        assert_eq!(stored["disposition"], "expected_work");
        assert_eq!(stored["disposition_class"], "security");
        assert!(stored["acknowledged_at"].as_str().is_some_and(|at| at.contains('T')));
    }

    #[test]
    fn a_promoted_alert_that_came_back_shows_the_incident_of_the_first() {
        let mut incidents = std::collections::HashMap::from([(String::from("a"), (String::from("inc-evi-x-1"), true))]);
        let row = |id: &str, problem: &str, at: &str| (id.to_string(), problem.to_string(), at.to_string());
        join_repeats(&mut incidents, [
            row("a", "cpu|vm-1", "2026-12-20T11:00:00Z"), row("z", "cpu|vm-2", "2026-12-20T12:00:00Z"),
            row("b", "cpu|vm-1", "2026-12-26T11:00:00Z"), row("c", "cpu|vm-1", "2026-12-28T11:00:01Z"),
        ].into_iter());
        assert_eq!(incidents["b"], incidents["a"]);
        assert!(!incidents.contains_key("c") && !incidents.contains_key("z"), "after a week it is a new problem");
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn alerts_checked_together_leave_the_handled_ones_alone() {
        let graph = crate::repos::test_graph::TestGraph::create("alert_group", &[], &[]).await;
        graph
            .run(
                "CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now()); \
                 INSERT INTO state_kv VALUES \
                   ('runtime:operational-alert:a1', '{\"state\": \"open\", \"title\": \"T\"}'), \
                   ('runtime:operational-alert:a2', '{\"state\": \"open\"}'), \
                   ('runtime:operational-alert:a3', '{\"state\": \"resolved\"}'), \
                   ('runtime:operational-alert:a4', '{\"state\": \"open\"}')",
            )
            .await;
        let db = graph.writable();
        let (code, body) =
            acknowledge_operational_alerts(&db, &["a1", "a2", "a3", "a9", "a1"], "op").await;
        let (again, _) = acknowledge_operational_alert(&db, "a1", "other").await;
        graph
            .run("INSERT INTO state_kv VALUES ('runtime:operational-alert:b1', '{\"state\": \"acknowledged\", \"acknowledged_by\": \"op\", \"acknowledged_at\": \"t\", \"vector\": \"T\"}'), \
                  ('runtime:operational-alert:b2', '{\"state\": \"acknowledged\", \"acknowledged_by\": \"other\"}'), \
                  ('runtime:operational-alert:b3', '{\"state\": \"acknowledged\", \"acknowledged_by\": \"op\", \"disposition\": \"promoted\"}')")
            .await;
        let (undo, undone) = reopen_acknowledged_alerts(&db, &["b1", "b2", "b3", "a3", "b9"], "op").await;
        let back = db
            .query_single_readonly(
                "SELECT string_agg(value::text, ' ' ORDER BY key) FROM state_kv WHERE key = 'runtime:operational-alert:b1'",
            )
            .await
            .map(|result| cell_str(&result.rows[0], 0));
        graph.run("DELETE FROM state_kv WHERE key LIKE 'runtime:operational-alert:b%'").await;
        let stored = db
            .query_single_readonly(
                "SELECT string_agg(concat_ws(':', right(key, 2), value->>'state', value->>'acknowledged_by'), ' ' ORDER BY key) \
                 FROM state_kv WHERE key LIKE 'runtime:operational-alert:%'",
            )
            .await
            .map(|result| cell_str(&result.rows[0], 0));
        graph.remove().await;

        assert_eq!(code, 200);
        assert_eq!(body["acknowledged_count"], 2);
        assert_eq!(body["acknowledged_ids"], json!(["a1", "a2"]));
        assert_eq!((undo, &undone["reopened_count"], &undone["kept_count"]), (200, &json!(1), &json!(4)));
        assert_eq!(back.unwrap(), r#"{"state": "open", "vector": "T"}"#);
        assert_eq!(body["already_handled_count"], 2);
        assert_eq!(body["remaining_count"], 0);
        assert_eq!(again, 409);
        assert_eq!(stored.unwrap(), "a1:acknowledged:op a2:acknowledged:op a3:resolved a4:open");
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn alerts_that_ended_together_do_not_hide_the_open_ones() {
        let graph = crate::repos::test_graph::TestGraph::create("alert_list", &[], &[]).await;
        graph
            .run(
                "CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now()); \
                 INSERT INTO state_kv SELECT 'runtime:operational-alert:done' || n, \
                   jsonb_build_object('state', 'resolved'), now() - n * interval '1 second' FROM generate_series(1, 600) n; \
                 INSERT INTO state_kv SELECT 'runtime:operational-alert:open' || n, \
                   jsonb_build_object('state', 'open'), now() - interval '9 days' FROM generate_series(1, 3) n",
            )
            .await;
        let read = crate::repos::operations::fetch_alert_quality(&graph.db, Some("done600")).await;
        graph.remove().await;

        let listed: Vec<(&str, &str)> = read["operational_alerts"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|alert| (alert["alert_id"].as_str().unwrap_or(""), alert["state"].as_str().unwrap_or("")))
            .collect();
        assert_eq!(listed.iter().filter(|(_, state)| *state == "open").count(), 3);
        assert_eq!(listed.len(), 3 + 200 + 1);
        assert_eq!(listed[0], ("done600", "resolved"));
        assert_eq!(read["ack_summary"]["open"], 3);
    }
}
