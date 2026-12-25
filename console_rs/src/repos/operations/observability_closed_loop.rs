//! Unified Operations End-to-End Observability Closed-Loop Repository
//! (`GET /api/v1/operations/observability-closed-loop`).
//!
//! Combines bounded read-only PostgreSQL snapshots of all 4 closed-loop pillars:
//! 1. **Collection**: live dynamic source freshness (`observation-campaign:source:*`)
//! 2. **Distillation**: open `preventive_guard_gaps` & `unauthorized_change_finding`
//! 3. **Analysis**: latest `temporal-causal:latest-rca` + `hot_domain_calibration_state`
//! 4. **Alerting**: live `runtime:operational-alert:*` feed

use crate::db::{cell_i64, cell_str, DbHandle};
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

    let sources: Vec<Value> = src_res
        .map(|qr| {
            qr.rows
                .iter()
                .map(|r| build_source_health_entry(r))
                .collect()
        })
        .unwrap_or_default();

    let alerts: Vec<Value> = alert_res
        .map(|qr| {
            qr.rows
                .iter()
                .map(|r| {
                    let mut v = parse_json_cell(r, 1);
                    if let Some(obj) = v.as_object_mut() {
                        obj.insert(String::from("kv_key"), json!(cell_str(r, 0)));
                        obj.insert(String::from("updated_at"), json!(cell_str(r, 2)));
                    }
                    v
                })
                .collect()
        })
        .unwrap_or_default();

    let latest_rca: Value = rca_res
        .ok()
        .and_then(|qr| qr.rows.first().map(|r| parse_json_cell(r, 0)))
        .unwrap_or(Value::Null);

    let open_gaps: Vec<Value> = gap_res
        .map(|qr| {
            qr.rows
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
                .collect()
        })
        .unwrap_or_default();

    let unauthorized_changes: Vec<Value> = unchg_res
        .map(|qr| {
            qr.rows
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
                .collect()
        })
        .unwrap_or_default();

    let hot_calibration: Vec<Value> = hot_res
        .map(|qr| {
            qr.rows
                .iter()
                .map(|r| {
                    json!({
                        "domain_slug": cell_str(r, 0),
                        "rolling_brier_ema": cell_str(r, 1).parse::<f64>().unwrap_or(0.12),
                        "last_calibration_drift": cell_str(r, 2).parse::<f64>().unwrap_or(0.0),
                        "total_settlements": cell_i64(r, 3).unwrap_or(0),
                        "total_hot_vetoes": cell_i64(r, 4).unwrap_or(0),
                        "zero_gain_streak": cell_i64(r, 5).unwrap_or(0),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "execution_authority": false,
        "self_reward": 0.0,
        "summary": {
            "sources_tracked": sources.len(),
            "active_alerts": alerts.len(),
            "open_preventive_guard_gaps": open_gaps.len(),
            "unauthorized_changes": unauthorized_changes.len(),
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
/// Returns `(open_operational_alerts, open_preventive_guard_gaps, unauthorized_changes_open, latest_rca_present)`.
pub async fn fetch_closed_loop_live_counts(db: &DbHandle) -> (i64, i64, i64, bool) {
    if !db.is_configured() {
        return (0, 0, 0, false);
    }
    let sql = "SELECT \
        (SELECT count(*) FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' AND COALESCE(value->>'state', 'open') = 'open'), \
        (SELECT count(*) FROM preventive_guard_gaps WHERE resolved_at IS NULL), \
        (SELECT count(*) FROM unauthorized_change_finding WHERE matched_change_id IS NULL), \
        (SELECT count(*) FROM state_kv WHERE key = 'temporal-causal:latest-rca')";
    if let Ok(qr) = db.query_single_readonly(sql).await {
        if let Some(r) = qr.rows.first() {
            return (
                cell_i64(r, 0).unwrap_or(0).max(0),
                cell_i64(r, 1).unwrap_or(0).max(0),
                cell_i64(r, 2).unwrap_or(0).max(0),
                cell_i64(r, 3).unwrap_or(0) > 0,
            );
        }
    }
    (0, 0, 0, false)
}

/// Persists an audited operator acknowledgment on `runtime:operational-alert:<alert_id>` in `state_kv`.
pub async fn acknowledge_operational_alert(
    db: &DbHandle,
    alert_id: &str,
    actor: &str,
) -> (u16, Value) {
    let clean = alert_id.trim();
    if clean.is_empty()
        || clean.len() > 64
        || !clean
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return (
            400,
            json!({ "status": "invalid_alert_id", "acknowledged": false, "execution_authority": false }),
        );
    }
    if !db.is_configured() {
        return (
            503,
            json!({ "status": "postgres_unconfigured", "acknowledged": false, "execution_authority": false }),
        );
    }
    if !db.mutations_allowed() {
        return (
            403,
            json!({ "status": "db_writes_disabled", "acknowledged": false, "execution_authority": false }),
        );
    }
    let kv_key = format!("runtime:operational-alert:{clean}");
    let read_sql = format!(
        "SELECT value::text FROM state_kv WHERE key = {} LIMIT 1",
        pg_quote_literal(&kv_key)
    );
    let mut payload = match db.query_single_readonly(&read_sql).await {
        Ok(qr) => match qr.rows.first() {
            Some(row) => parse_json_cell(row, 0),
            None => {
                return (
                    404,
                    json!({ "status": "alert_not_found", "alert_id": clean, "acknowledged": false, "execution_authority": false }),
                );
            }
        },
        Err(_) => {
            return (
                503,
                json!({ "status": "postgres_unreachable", "acknowledged": false, "execution_authority": false }),
            );
        }
    };
    let clean_actor = if actor.trim().is_empty() {
        "operator"
    } else {
        actor.trim()
    };
    if let Some(obj) = payload.as_object_mut() {
        obj.insert(String::from("state"), json!("acknowledged"));
        obj.insert(String::from("acknowledged_by"), json!(clean_actor));
    }
    let idem_key = format!("ops-alert-ack:{clean}:{clean_actor}");
    match db
        .execute_audited_kv_mutation(
            &kv_key,
            &payload.to_string(),
            clean_actor,
            "operations.alert.acknowledge",
            &idem_key,
        )
        .await
    {
        Ok(_) => (
            200,
            json!({
                "status": "acknowledged",
                "alert_id": clean,
                "acknowledged": true,
                "acknowledged_by": clean_actor,
                "execution_authority": false,
            }),
        ),
        Err(err) => (
            403,
            json!({
                "status": "mutation_denied",
                "alert_id": clean,
                "acknowledged": false,
                "error": err,
                "execution_authority": false,
            }),
        ),
    }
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
    }
}
