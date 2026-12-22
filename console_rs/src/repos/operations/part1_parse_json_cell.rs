//! SRP submodule `part1_parse_json_cell` split from `operations`.

#[allow(unused_imports)]
use super::*;

pub(super) fn parse_json_cell(row: &[Option<String>], idx: usize) -> Value {
    let raw = cell_str(row, idx);
    if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_str::<Value>(&raw).unwrap_or(Value::Null)
    }
}

pub(super) fn str_field(val: &Value, path: &[&str]) -> String {
    let mut cur = val;
    for key in path {
        let Some(next) = cur.get(*key) else {
            return String::new();
        };
        cur = next;
    }
    match cur {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}

pub(super) fn num_field(val: &Value, path: &[&str]) -> Option<f64> {
    let mut cur = val;
    for key in path {
        cur = cur.get(*key)?;
    }
    cur.as_f64()
        .or_else(|| cur.as_i64().map(|v| v as f64))
        .or_else(|| cur.as_str().and_then(|s| s.parse::<f64>().ok()))
}

pub async fn fetch_summary(db: &DbHandle) -> Value {
    let inc_sql = "SELECT count(*), \
                   SUM(CASE WHEN projected_state NOT IN ('resolved', 'closed') THEN 1 ELSE 0 END) \
                   FROM operator_incident_projection \
                   WHERE valid_to_seq IS NULL AND has_canonical_incident";
    let hil_sql = "SELECT count(*) FROM state_kv kv \
                   WHERE kv.key LIKE 'hil_park:%' \
                     AND COALESCE(lower(kv.value->>'status'), 'pending') NOT IN ('approved', 'approve', 'approved_ready_to_execute', 'rejected', 'reject', 'expired', 'resolved', 'completed', 'cancelled', 'closed') \
                     AND NOT EXISTS ( \
                       SELECT 1 FROM state_kv dec \
                       WHERE dec.key IN ( \
                         'console_v1:operations:hil_decision:' || COALESCE(NULLIF(kv.value->>'approval_id', ''), substring(kv.key from 10)), \
                         'console_v4:operations:hil_decision:' || COALESCE(NULLIF(kv.value->>'approval_id', ''), substring(kv.key from 10)) \
                       ) \
                     )";
    let find_sql =
        "SELECT count(*) FROM state_kv WHERE key LIKE 'runtime:analyzer-finding-current:%'";
    let cov_sql = "SELECT count(*), SUM(CASE WHEN complete THEN 1 ELSE 0 END) \
                   FROM operational_state_transition_coverage";
    let snap_sql = "SELECT id, status, COALESCE(resource_count, 0), COALESCE(link_count, 0), \
                    COALESCE(to_char(completed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
                    FROM inventory_snapshot WHERE status = 'active' ORDER BY started_at DESC LIMIT 1";
    let live_onto_sql = "SELECT \
                         (SELECT count(*) FROM ontology_resource WHERE object_type = 'Resource'), \
                         (SELECT count(*) FROM ontology_link), \
                         COALESCE((SELECT to_char(max(updated_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') FROM ontology_resource WHERE object_type = 'Resource'), '')";
    let cs_sql = "SELECT value::text FROM state_kv \
                  WHERE key LIKE 'runtime:code-security-issues:%' AND key NOT LIKE '%:artifacts%' \
                  ORDER BY updated_at DESC LIMIT 10";
    let cs_runs_sql = "SELECT DISTINCT ON (repo_id) COALESCE(issues_json::text, '[]') \
                       FROM code_security_scan_run \
                       WHERE status IN ('completed', 'succeeded', 'measured') \
                       ORDER BY repo_id, completed_at DESC NULLS LAST, started_at DESC LIMIT 10";
    let scope_sql = "SELECT value::text FROM state_kv WHERE key = 'operator-projection:operations:scope.effective' LIMIT 1";
    let (
        Ok(inc),
        Ok(hil),
        Ok(find),
        Ok(cov),
        Ok(snap),
        live_onto_res,
        cs_res,
        cs_runs_res,
        scope_res,
    ) = tokio::join!(
        db.query_single_readonly(inc_sql),
        db.query_single_readonly(hil_sql),
        db.query_single_readonly(find_sql),
        db.query_single_readonly(cov_sql),
        db.query_single_readonly(snap_sql),
        db.query_single_readonly(live_onto_sql),
        db.query_single_readonly(cs_sql),
        db.query_single_readonly(cs_runs_sql),
        db.query_single_readonly(scope_sql),
    )
    else {
        return db.not_measured(
            "operations",
            "/api/v1/operations/summary",
            "postgres_unreachable",
        );
    };

    let inc_total = inc.rows.first().and_then(|r| cell_i64(r, 0)).unwrap_or(0);
    let inc_open = inc.rows.first().and_then(|r| cell_i64(r, 1)).unwrap_or(0);
    let hil_total = hil.rows.first().and_then(|r| cell_i64(r, 0)).unwrap_or(0);
    let active_findings = find.rows.first().and_then(|r| cell_i64(r, 0)).unwrap_or(0);
    let cov_total = cov.rows.first().and_then(|r| cell_i64(r, 0)).unwrap_or(0);
    let cov_complete = cov.rows.first().and_then(|r| cell_i64(r, 1)).unwrap_or(0);
    let mut cs_total: i64 = 0;
    let mut cs_crit_high: i64 = 0;
    let mut seen_cs_ids: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut count_cs_item = |item: &Value| {
        let iid = str_field(item, &["issue_id"]);
        if !iid.is_empty() && !seen_cs_ids.insert(iid) {
            return;
        }
        cs_total += 1;
        let sev = str_field(item, &["severity"]).to_ascii_lowercase();
        if sev == "critical" || sev == "high" {
            cs_crit_high += 1;
        }
    };
    if let Ok(cs) = cs_res {
        for row in &cs.rows {
            let parsed = parse_json_cell(row, 0);
            if let Some(arr) = parsed.get("issues").and_then(Value::as_array) {
                for item in arr {
                    count_cs_item(item);
                }
            }
        }
    }
    if let Ok(runs) = cs_runs_res {
        for row in &runs.rows {
            let parsed = parse_json_cell(row, 0);
            if let Some(arr) = parsed.as_array() {
                for item in arr {
                    count_cs_item(item);
                }
            }
        }
    }
    let effective_scope = merge_saved_azure_scope_into_effective(
        db,
        scope_res
            .ok()
            .and_then(|r| r.rows.first().map(|row| parse_json_cell(row, 0)))
            .unwrap_or(Value::Null),
    )
    .await;
    let (live_res_cnt, live_link_cnt, live_updated_at) = live_onto_res
        .ok()
        .and_then(|r| {
            r.rows.first().map(|row| {
                (
                    cell_i64(row, 0).unwrap_or(0),
                    cell_i64(row, 1).unwrap_or(0),
                    cell_str(row, 2),
                )
            })
        })
        .unwrap_or((0, 0, String::new()));
    let active_snap = if live_res_cnt > 0 {
        Some(json!({
            "snapshot_id": snap.rows.first().map(|r| cell_str(r, 0)).filter(|s| !s.is_empty()).unwrap_or_else(|| String::from("ontology-live")),
            "status": "active",
            "resource_count": live_res_cnt,
            "link_count": live_link_cnt,
            "completed_at": live_updated_at
        }))
    } else {
        snap.rows.first().map(|r| {
            json!({
                "snapshot_id": cell_str(r, 0),
                "status": cell_str(r, 1),
                "resource_count": cell_i64(r, 2).unwrap_or(0),
                "link_count": cell_i64(r, 3).unwrap_or(0),
                "completed_at": cell_str(r, 4)
            })
        })
    };

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "incidents": {
            "total": inc_total,
            "open": inc_open
        },
        "hil_queue": {
            "pending_total": hil_total
        },
        "code_security": {
            "total": cs_total,
            "critical_high": cs_crit_high
        },
        "findings": {
            "active_count": active_findings
        },
        "detection_readiness": {
            "coverage_records": cov_total,
            "complete_records": cov_complete
        },
        "effective_scope": effective_scope,
        "active_snapshot": active_snap
    })
}

pub async fn fetch_live_inventory(db: &DbHandle) -> Value {
    let rt_sql = "SELECT resource_id, change_kind, resource_type, provider_ref, \
                  to_char(observed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                  FROM ( \
                    SELECT DISTINCT ON (resource_id) resource_id, change_kind, resource_type, provider_ref, observed_at \
                    FROM ( \
                      (SELECT subject_ref AS resource_id, mutation_kind AS change_kind, \
                              subject_type AS resource_type, COALESCE(provider_ref, '') AS provider_ref, \
                              recorded_at AS observed_at \
                       FROM inventory_observation_journal \
                       WHERE subject_ref <> 'rule-evaluator/t1-cycle' \
                       ORDER BY recorded_at DESC LIMIT 60) \
                      UNION ALL \
                      (SELECT resource_id, change_kind, resource_type, COALESCE(provider_ref, ''), observed_at \
                       FROM inventory_realtime_resource \
                       ORDER BY observed_at DESC LIMIT 20) \
                    ) raw_combined \
                    ORDER BY resource_id, observed_at DESC \
                  ) deduped \
                  ORDER BY observed_at DESC LIMIT 40";
    let dlv_sql = "SELECT delivery_id, channel_kind, state, attempt_count, \
                   to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                   FROM conversation_outbound_delivery ORDER BY created_at DESC LIMIT 30";
    let inc_sql =
        "SELECT correlation_id, projected_state, projected_vertical, projected_severity, \
                   COALESCE(canonical_incident_number, canonical_incident_id, correlation_id), \
                   COALESCE(canonical_opened_at, '') \
                   FROM operator_incident_projection \
                   WHERE valid_to_seq IS NULL AND has_canonical_incident \
                   ORDER BY last_seq DESC LIMIT 12";
    let hil_cnt_sql = "SELECT count(*) FROM state_kv kv \
                       WHERE kv.key LIKE 'hil_park:%' \
                         AND COALESCE(lower(kv.value->>'status'), 'pending') NOT IN ('approved', 'approve', 'approved_ready_to_execute', 'rejected', 'reject', 'expired', 'resolved', 'completed', 'cancelled', 'closed') \
                         AND NOT EXISTS ( \
                           SELECT 1 FROM state_kv dec \
                           WHERE dec.key = 'console_v1:operations:hil_decision:' || COALESCE(NULLIF(kv.value->>'approval_id', ''), substring(kv.key from 10)) \
                         )";
    let hil_top_sql = "SELECT kv.key, kv.value::text, \
                       to_char(kv.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                       FROM state_kv kv \
                       WHERE kv.key LIKE 'hil_park:%' \
                         AND COALESCE(lower(kv.value->>'status'), 'pending') NOT IN ('approved', 'approve', 'approved_ready_to_execute', 'rejected', 'reject', 'expired', 'resolved', 'completed', 'cancelled', 'closed') \
                         AND NOT EXISTS ( \
                           SELECT 1 FROM state_kv dec \
                           WHERE dec.key = 'console_v1:operations:hil_decision:' || COALESCE(NULLIF(kv.value->>'approval_id', ''), substring(kv.key from 10)) \
                         ) \
                       ORDER BY kv.updated_at DESC LIMIT 8";
    let src_sql = "SELECT key, value::text, \
                   to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                   GREATEST(0, EXTRACT(EPOCH FROM (NOW() - COALESCE( \
                     CASE WHEN value->>'observed_at' ~ '^[0-9]{4}-[0-9]{2}-[0-9]{2}T' \
                          THEN (value->>'observed_at')::timestamptz ELSE NULL END, \
                     updated_at \
                   )))::bigint) \
                   FROM state_kv WHERE key LIKE 'observation-campaign:source:%' ORDER BY key LIMIT 32";
    let snap_sql = "SELECT id, status, source, COALESCE(resource_count, 0), COALESCE(link_count, 0), \
                    COALESCE(to_char(completed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
                    FROM inventory_snapshot ORDER BY started_at DESC LIMIT 3";
    let trans_sql = "SELECT transition_id, subject_ref, subject_type, state_type, \
                     COALESCE(from_state, ''), to_state, lane, source_identity, \
                     to_char(recorded_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                     FROM operational_state_transition ORDER BY recorded_at DESC LIMIT 16";
    let hm_sql = "WITH unified_ops AS ( \
                    SELECT created_at AS ts, mode, action_kind FROM audit_log WHERE created_at >= NOW() - INTERVAL '8 days' \
                    UNION ALL \
                    SELECT observed_at AS ts, 'observed' AS mode, 'inventory.' || change_kind AS action_kind FROM inventory_realtime_resource WHERE observed_at >= NOW() - INTERVAL '8 days' \
                    UNION ALL \
                    SELECT recorded_at AS ts, 'observed' AS mode, 'journal.observation' AS action_kind FROM inventory_observation_journal WHERE recorded_at >= NOW() - INTERVAL '8 days' \
                    UNION ALL \
                    SELECT occurred_at AS ts, 't2' AS mode, 'llm.invocation' AS action_kind FROM llm_invocation WHERE occurred_at >= NOW() - INTERVAL '8 days' \
                    UNION ALL \
                    SELECT recorded_at AS ts, lane AS mode, 'transition.' || state_type AS action_kind FROM operational_state_transition WHERE recorded_at >= NOW() - INTERVAL '8 days' \
                    UNION ALL \
                    SELECT created_at AS ts, state AS mode, 'delivery.' || channel_kind AS action_kind FROM conversation_outbound_delivery WHERE created_at >= NOW() - INTERVAL '8 days' \
                    UNION ALL \
                    SELECT updated_at AS ts, 'hil' AS mode, 'hil.parked' AS action_kind FROM state_kv WHERE key LIKE 'hil_park:%' AND updated_at >= NOW() - INTERVAL '8 days' \
                  ) \
                  SELECT EXTRACT(ISODOW FROM ts AT TIME ZONE 'UTC')::int AS dow, \
                         EXTRACT(HOUR FROM ts AT TIME ZONE 'UTC')::int AS utc_hour, \
                         to_char(date_trunc('hour', ts AT TIME ZONE 'UTC'), 'YYYY-MM-DD\"T\"HH24:') || \
                         CASE WHEN EXTRACT(MINUTE FROM ts AT TIME ZONE 'UTC') >= 30 THEN '30:00Z' ELSE '00:00Z' END AS slot_utc, \
                         count(*)::bigint AS total, \
                         SUM(CASE WHEN mode = 'shadow' THEN 1 ELSE 0 END)::bigint AS shadow_cnt, \
                         SUM(CASE WHEN action_kind LIKE '%hil%' OR action_kind LIKE '%approval%' THEN 1 ELSE 0 END)::bigint AS hil_cnt, \
                         SUM(CASE WHEN action_kind LIKE '%deny%' OR action_kind LIKE '%block%' THEN 1 ELSE 0 END)::bigint AS deny_cnt \
                  FROM unified_ops \
                  WHERE ts IS NOT NULL \
                  GROUP BY 1, 2, 3 ORDER BY 3 DESC, 1, 2";
    let hm_day_sql = "WITH unified_ops AS ( \
                        SELECT created_at AS ts, mode, action_kind FROM audit_log WHERE created_at >= NOW() - INTERVAL '24 hours' \
                        UNION ALL \
                        SELECT observed_at AS ts, 'observed' AS mode, 'inventory.' || change_kind AS action_kind FROM inventory_realtime_resource WHERE observed_at >= NOW() - INTERVAL '24 hours' \
                        UNION ALL \
                        SELECT recorded_at AS ts, 'observed' AS mode, 'journal.observation' AS action_kind FROM inventory_observation_journal WHERE recorded_at >= NOW() - INTERVAL '24 hours' \
                        UNION ALL \
                        SELECT occurred_at AS ts, 't2' AS mode, 'llm.invocation' AS action_kind FROM llm_invocation WHERE occurred_at >= NOW() - INTERVAL '24 hours' \
                        UNION ALL \
                        SELECT recorded_at AS ts, lane AS mode, 'transition.' || state_type AS action_kind FROM operational_state_transition WHERE recorded_at >= NOW() - INTERVAL '24 hours' \
                        UNION ALL \
                        SELECT created_at AS ts, state AS mode, 'delivery.' || channel_kind AS action_kind FROM conversation_outbound_delivery WHERE created_at >= NOW() - INTERVAL '24 hours' \
                        UNION ALL \
                        SELECT updated_at AS ts, 'hil' AS mode, 'hil.parked' AS action_kind FROM state_kv WHERE key LIKE 'hil_park:%' AND updated_at >= NOW() - INTERVAL '24 hours' \
                      ) \
                      SELECT to_char(date_trunc('hour', ts AT TIME ZONE 'UTC'), 'YYYY-MM-DD\"T\"HH24:') || \
                             LPAD((FLOOR(EXTRACT(MINUTE FROM ts AT TIME ZONE 'UTC') / 5)::int * 5)::text, 2, '0') || ':00Z' AS slot_utc, \
                             count(*)::bigint AS total, \
                             SUM(CASE WHEN mode = 'shadow' THEN 1 ELSE 0 END)::bigint AS shadow_cnt, \
                             SUM(CASE WHEN action_kind LIKE '%hil%' OR action_kind LIKE '%approval%' THEN 1 ELSE 0 END)::bigint AS hil_cnt, \
                             SUM(CASE WHEN action_kind LIKE '%deny%' OR action_kind LIKE '%block%' THEN 1 ELSE 0 END)::bigint AS deny_cnt \
                      FROM unified_ops \
                      WHERE ts IS NOT NULL \
                      GROUP BY 1 ORDER BY 1";
    let freshness_sql = "WITH latest_each AS ( \
                           SELECT MAX(created_at) AS ts FROM (SELECT created_at FROM audit_log ORDER BY seq DESC LIMIT 1) a \
                           UNION ALL SELECT MAX(observed_at) FROM (SELECT observed_at FROM inventory_realtime_resource ORDER BY observed_at DESC LIMIT 1) r \
                           UNION ALL SELECT MAX(recorded_at) FROM (SELECT recorded_at FROM inventory_observation_journal ORDER BY recorded_at DESC LIMIT 1) j \
                           UNION ALL SELECT MAX(occurred_at) FROM (SELECT occurred_at FROM llm_invocation ORDER BY occurred_at DESC LIMIT 1) l \
                           UNION ALL SELECT MAX(recorded_at) FROM (SELECT recorded_at FROM operational_state_transition ORDER BY recorded_at DESC LIMIT 1) t \
                           UNION ALL SELECT MAX(created_at) FROM (SELECT created_at FROM conversation_outbound_delivery ORDER BY created_at DESC LIMIT 1) d \
                           UNION ALL SELECT MAX(updated_at) FROM (SELECT updated_at FROM state_kv WHERE key LIKE 'hil_park:%' ORDER BY updated_at DESC LIMIT 1) h \
                         ), recent_7d AS ( \
                           SELECT created_at AS ts FROM audit_log WHERE created_at >= NOW() - INTERVAL '7 days' \
                           UNION ALL SELECT observed_at FROM inventory_realtime_resource WHERE observed_at >= NOW() - INTERVAL '7 days' \
                           UNION ALL SELECT recorded_at FROM inventory_observation_journal WHERE recorded_at >= NOW() - INTERVAL '7 days' \
                           UNION ALL SELECT occurred_at FROM llm_invocation WHERE occurred_at >= NOW() - INTERVAL '7 days' \
                           UNION ALL SELECT recorded_at FROM operational_state_transition WHERE recorded_at >= NOW() - INTERVAL '7 days' \
                           UNION ALL SELECT created_at FROM conversation_outbound_delivery WHERE created_at >= NOW() - INTERVAL '7 days' \
                           UNION ALL SELECT updated_at FROM state_kv WHERE key LIKE 'hil_park:%' AND updated_at >= NOW() - INTERVAL '7 days' \
                         ) \
                         SELECT to_char(NOW() AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                                COALESCE(to_char((SELECT MAX(ts) FROM latest_each) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), ''), \
                                COUNT(*) FILTER (WHERE ts >= NOW() - INTERVAL '1 hour')::bigint, \
                                COUNT(*) FILTER (WHERE ts >= NOW() - INTERVAL '24 hours')::bigint, \
                                COUNT(*)::bigint \
                         FROM recent_7d";
    let audit_sql = "SELECT seq, COALESCE(correlation_id, ''), action_kind, COALESCE(actor, ''), \
                     COALESCE(mode, ''), \
                     to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                     COALESCE(entry->'payload'->>'resource_id', entry->>'resource_id', entry->>'target_resource_ref', entry->>'resource_ref', ''), \
                     COALESCE(entry->>'resource_type', ''), \
                     COALESCE(entry->>'rule_id', ''), \
                     COALESCE(entry->>'action_type', ''), \
                     COALESCE(entry->>'severity', ''), \
                     COALESCE(entry->>'approval_id', ''), \
                     COALESCE(entry->>'reason', entry->>'t1_reason', entry->>'rca_cause', entry->>'event_type', '') \
                     FROM audit_log ORDER BY seq DESC LIMIT 10";
    let scope_sql = "SELECT value::text FROM state_kv WHERE key = 'operator-projection:operations:scope.effective' LIMIT 1";
    let onto_sql = "SELECT \
                    (SELECT count(*) FROM ontology_resource), \
                    (SELECT count(*) FROM ontology_resource WHERE object_type = 'Resource'), \
                    (SELECT count(*) FROM ontology_link), \
                    COALESCE((SELECT to_char(max(updated_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') FROM ontology_resource WHERE object_type = 'Resource'), '')";

    let (
        Ok(rt),
        Ok(dlv),
        Ok(inc),
        Ok(hil_cnt),
        Ok(hil_top),
        Ok(src),
        Ok(snap),
        Ok(trans),
        Ok(hm),
        hm_day_res,
        fresh_res,
        audit_res,
        scope_res,
        onto_res,
    ) = tokio::join!(
        db.query_single_readonly(rt_sql),
        db.query_single_readonly(dlv_sql),
        db.query_single_readonly(inc_sql),
        db.query_single_readonly(hil_cnt_sql),
        db.query_single_readonly(hil_top_sql),
        db.query_single_readonly(src_sql),
        db.query_single_readonly(snap_sql),
        db.query_single_readonly(trans_sql),
        db.query_single_readonly(hm_sql),
        db.query_single_readonly(hm_day_sql),
        db.query_single_readonly(freshness_sql),
        db.query_single_readonly(audit_sql),
        db.query_single_readonly(scope_sql),
        db.query_single_readonly(onto_sql),
    )
    else {
        return db.not_measured(
            "operations",
            "/api/v1/operations/live",
            "postgres_unreachable",
        );
    };

    let effective_scope = merge_saved_azure_scope_into_effective(
        db,
        scope_res
            .ok()
            .and_then(|r| r.rows.first().map(|row| parse_json_cell(row, 0)))
            .unwrap_or(Value::Null),
    )
    .await;
    let (ontology_resource_count, live_azure_resource_count, live_link_count, live_onto_updated_at) =
        onto_res
            .ok()
            .and_then(|r| {
                r.rows.first().map(|row| {
                    (
                        cell_i64(row, 0).unwrap_or(0),
                        cell_i64(row, 1).unwrap_or(0),
                        cell_i64(row, 2).unwrap_or(0),
                        cell_str(row, 3),
                    )
                })
            })
            .unwrap_or((0, 0, 0, String::new()));

    let hil_total = hil_cnt
        .rows
        .first()
        .and_then(|r| cell_i64(r, 0))
        .unwrap_or(0);

    let active_snapshot = if live_azure_resource_count > 0 {
        Some(json!({
            "snapshot_id": snap.rows.first().map(|r| cell_str(r, 0)).filter(|s| !s.is_empty()).unwrap_or_else(|| String::from("ontology-live")),
            "status": "active",
            "source": "ontology_resource",
            "resource_count": live_azure_resource_count,
            "link_count": live_link_count,
            "completed_at": live_onto_updated_at
        }))
    } else {
        snap.rows.first().map(|r| {
            json!({
                "snapshot_id": cell_str(r, 0),
                "status": cell_str(r, 1),
                "source": cell_str(r, 2),
                "resource_count": cell_i64(r, 3).unwrap_or(0),
                "link_count": cell_i64(r, 4).unwrap_or(0),
                "completed_at": cell_str(r, 5)
            })
        })
    };

    let source_health: Vec<Value> = src
        .rows
        .iter()
        .map(|r| super::source_freshness::build_source_health_entry(r))
        .collect();

    let hil_preview: Vec<Value> = hil_top
        .rows
        .iter()
        .map(|r| {
            let v = parse_json_cell(r, 1);
            json!({
                "approval_id": str_field(&v, &["approval_id"]),
                "correlation_id": str_field(&v, &["correlation_id"]),
                "rule_id": str_field(&v, &["rule_id"]),
                "action_type": str_field(&v, &["action_type"]),
                "severity": str_field(&v, &["severity"]),
                "status": str_field(&v, &["status"]),
                "target": str_field(&v, &["action", "target_resource_ref"]),
                "updated_at": cell_str(r, 2)
            })
        })
        .collect();

    let heatmap_total_events: i64 = hm.rows.iter().map(|r| cell_i64(r, 3).unwrap_or(0)).sum();
    let heatmap_buckets: Vec<Value> = hm
        .rows
        .iter()
        .map(|r| {
            let utc_hour = cell_i64(r, 1).unwrap_or(0).clamp(0, 23);
            json!({
                "dow": cell_i64(r, 0).unwrap_or(1),
                "hour": utc_hour,
                "bucket": utc_hour / 2,
                "slot_utc": cell_str(r, 2),
                "total": cell_i64(r, 3).unwrap_or(0),
                "shadow": cell_i64(r, 4).unwrap_or(0),
                "hil": cell_i64(r, 5).unwrap_or(0),
                "deny": cell_i64(r, 6).unwrap_or(0)
            })
        })
        .collect();
    let mut heatmap_day_total_events: i64 = 0;
    let mut heatmap_day_buckets: Vec<Value> = Vec::new();
    if let Ok(hm_day) = hm_day_res {
        for r in &hm_day.rows {
            let slot_utc = cell_str(r, 0);
            let tot = cell_i64(r, 1).unwrap_or(0);
            heatmap_day_total_events += tot;
            heatmap_day_buckets.push(json!({
                "slot_utc": slot_utc,
                "total": tot,
                "shadow": cell_i64(r, 2).unwrap_or(0),
                "hil": cell_i64(r, 3).unwrap_or(0),
                "deny": cell_i64(r, 4).unwrap_or(0)
            }));
        }
    }

    let (server_now_utc, latest_event_at, events_last_1h, events_last_24h, events_last_7d) =
        fresh_res
            .ok()
            .and_then(|res| {
                res.rows.first().map(|r| {
                    (
                        cell_str(r, 0),
                        cell_str(r, 1),
                        cell_i64(r, 2).unwrap_or(0),
                        cell_i64(r, 3).unwrap_or(0),
                        cell_i64(r, 4).unwrap_or(0),
                    )
                })
            })
            .unwrap_or_else(|| (String::new(), String::new(), 0, 0, 0));

    let heatmap_anchor_at = if !server_now_utc.is_empty() {
        server_now_utc.clone()
    } else {
        latest_event_at.clone()
    };

    let mut hil_by_corr_init: BTreeMap<String, Value> = BTreeMap::new();
    let mut hil_by_appr_init: BTreeMap<String, Value> = BTreeMap::new();
    for h in &hil_preview {
        let aid = str_field(h, &["approval_id"]);
        if !aid.is_empty() {
            hil_by_appr_init.insert(aid, h.clone());
        }
        let cid = str_field(h, &["correlation_id"]);
        if !cid.is_empty() {
            hil_by_corr_init.insert(cid, h.clone());
        }
    }
    let mut latest_audit_events: Vec<Value> = Vec::new();
    if let Ok(aud) = audit_res {
        for r in &aud.rows {
            let corr_id = cell_str(r, 1);
            let mut target = cell_str(r, 6);
            let resource_type = cell_str(r, 7);
            let mut rule_id = cell_str(r, 8);
            let mut action_type = cell_str(r, 9);
            let mut severity = cell_str(r, 10);
            let mut approval_id = cell_str(r, 11);
            let reason = cell_str(r, 12);
            if let Some(h) = hil_by_appr_init
                .get(&approval_id)
                .or_else(|| hil_by_corr_init.get(&corr_id))
            {
                if target.is_empty() {
                    target = str_field(h, &["target"]);
                }
                if rule_id.is_empty() {
                    rule_id = str_field(h, &["rule_id"]);
                }
                if action_type.is_empty() {
                    action_type = str_field(h, &["action_type"]);
                }
                if severity.is_empty() {
                    severity = str_field(h, &["severity"]);
                }
                if approval_id.is_empty() {
                    approval_id = str_field(h, &["approval_id"]);
                }
            }
            let resource_name = target
                .rsplit('/')
                .next()
                .filter(|s| !s.is_empty())
                .unwrap_or("")
                .to_string();
            latest_audit_events.push(json!({
                "seq": cell_i64(r, 0),
                "correlation_id": corr_id,
                "action_kind": cell_str(r, 2),
                "actor": cell_str(r, 3),
                "mode": cell_str(r, 4),
                "created_at": cell_str(r, 5),
                "target": target,
                "resource_name": resource_name,
                "resource_type": resource_type,
                "rule_id": rule_id,
                "action_type": action_type,
                "severity": severity,
                "approval_id": approval_id,
                "reason": reason
            }));
        }
    }

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "server_now_utc": server_now_utc,
        "latest_event_at": latest_event_at,
        "events_last_1h": events_last_1h,
        "events_last_24h": events_last_24h,
        "events_last_7d": events_last_7d,
        "active_snapshot": active_snapshot,
        "effective_scope": effective_scope,
        "ontology_resource_count": ontology_resource_count,
        "hil_pending_count": hil_total,
        "latest_audit_events": latest_audit_events,
        "realtime_resources": rt.rows.iter().map(|r| json!({
            "resource_id": cell_str(r, 0),
            "change_kind": cell_str(r, 1),
            "resource_type": cell_str(r, 2),
            "provider_ref": cell_str(r, 3),
            "observed_at": cell_str(r, 4)
        })).collect::<Vec<_>>(),
        "incidents": inc.rows.iter().map(|r| json!({
            "correlation_id": cell_str(r, 0),
            "state": cell_str(r, 1),
            "vertical": cell_str(r, 2),
            "severity": cell_str(r, 3),
            "incident_number": cell_str(r, 4),
            "opened_at": cell_str(r, 5)
        })).collect::<Vec<_>>(),
        "hil_preview": hil_preview,
        "source_health": source_health,
        "state_transitions": trans.rows.iter().map(|r| json!({
            "transition_id": cell_str(r, 0),
            "subject_ref": cell_str(r, 1),
            "subject_type": cell_str(r, 2),
            "state_type": cell_str(r, 3),
            "from_state": cell_str(r, 4),
            "to_state": cell_str(r, 5),
            "lane": cell_str(r, 6),
            "source_identity": cell_str(r, 7),
            "recorded_at": cell_str(r, 8)
        })).collect::<Vec<_>>(),
        "heatmap_buckets": heatmap_buckets,
        "heatmap_day_buckets": heatmap_day_buckets,
        "heatmap_anchor_at": heatmap_anchor_at,
        "heatmap_timezone": "UTC",
        "heatmap_total_events": heatmap_total_events,
        "heatmap_day_total_events": heatmap_day_total_events,
        "outbound_deliveries": dlv.rows.iter().map(|r| json!({
            "delivery_id": cell_str(r, 0),
            "channel_kind": cell_str(r, 1),
            "state": cell_str(r, 2),
            "attempt_count": cell_i64(r, 3),
            "created_at": cell_str(r, 4)
        })).collect::<Vec<_>>()
    })
}

pub async fn fetch_live_stream_snapshot(db: &DbHandle) -> Value {
    let started = std::time::Instant::now();
    let rt_sql = "SELECT resource_id, change_kind, resource_type, \
                  to_char(observed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                  FROM ( \
                    SELECT DISTINCT ON (resource_id) resource_id, change_kind, resource_type, observed_at \
                    FROM ( \
                      (SELECT subject_ref AS resource_id, mutation_kind AS change_kind, \
                              subject_type AS resource_type, recorded_at AS observed_at \
                       FROM inventory_observation_journal \
                       WHERE subject_ref <> 'rule-evaluator/t1-cycle' \
                       ORDER BY recorded_at DESC LIMIT 30) \
                      UNION ALL \
                      (SELECT resource_id, change_kind, resource_type, observed_at \
                       FROM inventory_realtime_resource \
                       ORDER BY observed_at DESC LIMIT 10) \
                    ) raw_combined \
                    ORDER BY resource_id, observed_at DESC \
                  ) deduped \
                  ORDER BY observed_at DESC LIMIT 10";
    let inc_sql =
        "SELECT correlation_id, projected_state, projected_vertical, projected_severity, \
                   COALESCE(canonical_incident_number, canonical_incident_id, correlation_id) \
                   FROM operator_incident_projection \
                   WHERE valid_to_seq IS NULL AND has_canonical_incident \
                   ORDER BY last_seq DESC LIMIT 10";
    let hil_cnt_sql = "SELECT count(*) FROM state_kv kv \
                       WHERE kv.key LIKE 'hil_park:%' \
                         AND COALESCE(lower(kv.value->>'status'), 'pending') NOT IN ('approved', 'approve', 'approved_ready_to_execute', 'rejected', 'reject', 'expired', 'resolved', 'completed', 'cancelled', 'closed') \
                         AND NOT EXISTS ( \
                           SELECT 1 FROM state_kv dec \
                           WHERE dec.key = 'console_v1:operations:hil_decision:' || COALESCE(NULLIF(kv.value->>'approval_id', ''), substring(kv.key from 10)) \
                         )";
    let hil_sql = "SELECT kv.key, kv.value::text, \
                   to_char(kv.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                   FROM state_kv kv \
                   WHERE kv.key LIKE 'hil_park:%' \
                     AND COALESCE(lower(kv.value->>'status'), 'pending') NOT IN ('approved', 'approve', 'approved_ready_to_execute', 'rejected', 'reject', 'expired', 'resolved', 'completed', 'cancelled', 'closed') \
                     AND NOT EXISTS ( \
                       SELECT 1 FROM state_kv dec \
                       WHERE dec.key IN ( \
                         'console_v1:operations:hil_decision:' || COALESCE(NULLIF(kv.value->>'approval_id', ''), substring(kv.key from 10)), \
                         'console_v4:operations:hil_decision:' || COALESCE(NULLIF(kv.value->>'approval_id', ''), substring(kv.key from 10)) \
                       ) \
                     ) \
                   ORDER BY kv.updated_at DESC LIMIT 16";
    let snap_sql = "SELECT \
                    COALESCE(NULLIF((SELECT count(*) FROM ontology_resource WHERE object_type = 'Resource'), 0), COALESCE((SELECT resource_count FROM inventory_snapshot WHERE status = 'active' ORDER BY started_at DESC LIMIT 1), 0)), \
                    COALESCE(NULLIF((SELECT count(*) FROM ontology_link), 0), COALESCE((SELECT link_count FROM inventory_snapshot WHERE status = 'active' ORDER BY started_at DESC LIMIT 1), 0)), \
                    'active'";
    let audit_sql = "SELECT seq, COALESCE(correlation_id, ''), action_kind, COALESCE(actor, ''), \
                     COALESCE(mode, ''), \
                     to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                     COALESCE(entry->'payload'->>'resource_id', entry->>'resource_id', entry->>'target_resource_ref', entry->>'resource_ref', ''), \
                     COALESCE(entry->>'resource_type', ''), \
                     COALESCE(entry->>'rule_id', ''), \
                     COALESCE(entry->>'action_type', ''), \
                     COALESCE(entry->>'severity', ''), \
                     COALESCE(entry->>'approval_id', ''), \
                     COALESCE(entry->>'reason', entry->>'t1_reason', entry->>'rca_cause', entry->>'event_type', '') \
                     FROM audit_log ORDER BY seq DESC LIMIT 8";
    let fresh_sql = "WITH latest_each AS ( \
                       SELECT MAX(created_at) AS ts FROM (SELECT created_at FROM audit_log ORDER BY seq DESC LIMIT 1) a \
                       UNION ALL SELECT MAX(observed_at) FROM (SELECT observed_at FROM inventory_realtime_resource ORDER BY observed_at DESC LIMIT 1) r \
                       UNION ALL SELECT MAX(recorded_at) FROM (SELECT recorded_at FROM inventory_observation_journal ORDER BY recorded_at DESC LIMIT 1) j \
                       UNION ALL SELECT MAX(occurred_at) FROM (SELECT occurred_at FROM llm_invocation ORDER BY occurred_at DESC LIMIT 1) l \
                       UNION ALL SELECT MAX(recorded_at) FROM (SELECT recorded_at FROM operational_state_transition ORDER BY recorded_at DESC LIMIT 1) t \
                       UNION ALL SELECT MAX(created_at) FROM (SELECT created_at FROM conversation_outbound_delivery ORDER BY created_at DESC LIMIT 1) d \
                       UNION ALL SELECT MAX(updated_at) FROM (SELECT updated_at FROM state_kv WHERE key LIKE 'hil_park:%' ORDER BY updated_at DESC LIMIT 1) h \
                     ), recent_24h AS ( \
                       SELECT created_at AS ts FROM audit_log WHERE created_at >= NOW() - INTERVAL '24 hours' \
                       UNION ALL SELECT observed_at FROM inventory_realtime_resource WHERE observed_at >= NOW() - INTERVAL '24 hours' \
                       UNION ALL SELECT recorded_at FROM inventory_observation_journal WHERE recorded_at >= NOW() - INTERVAL '24 hours' \
                       UNION ALL SELECT occurred_at FROM llm_invocation WHERE occurred_at >= NOW() - INTERVAL '24 hours' \
                       UNION ALL SELECT recorded_at FROM operational_state_transition WHERE recorded_at >= NOW() - INTERVAL '24 hours' \
                       UNION ALL SELECT created_at FROM conversation_outbound_delivery WHERE created_at >= NOW() - INTERVAL '24 hours' \
                       UNION ALL SELECT updated_at FROM state_kv WHERE key LIKE 'hil_park:%' AND updated_at >= NOW() - INTERVAL '24 hours' \
                     ) \
                     SELECT to_char(NOW() AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                            COALESCE(to_char((SELECT MAX(ts) FROM latest_each) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), ''), \
                            COUNT(*) FILTER (WHERE ts >= NOW() - INTERVAL '1 hour')::bigint, \
                            COUNT(*)::bigint \
                     FROM recent_24h";
    let recent_5m_sql = "WITH recent_u AS ( \
                           SELECT created_at AS ts, mode, action_kind FROM audit_log WHERE created_at >= NOW() - INTERVAL '2 hours' \
                           UNION ALL SELECT observed_at, 'observed', 'inventory.' || change_kind FROM inventory_realtime_resource WHERE observed_at >= NOW() - INTERVAL '2 hours' \
                           UNION ALL SELECT recorded_at, 'observed', 'journal.observation' FROM inventory_observation_journal WHERE recorded_at >= NOW() - INTERVAL '2 hours' \
                           UNION ALL SELECT occurred_at, 't2', 'llm.invocation' FROM llm_invocation WHERE occurred_at >= NOW() - INTERVAL '2 hours' \
                           UNION ALL SELECT recorded_at, lane, 'transition.' || state_type FROM operational_state_transition WHERE recorded_at >= NOW() - INTERVAL '2 hours' \
                           UNION ALL SELECT created_at, state, 'delivery.' || channel_kind FROM conversation_outbound_delivery WHERE created_at >= NOW() - INTERVAL '2 hours' \
                           UNION ALL SELECT updated_at, 'hil', 'hil.parked' FROM state_kv WHERE key LIKE 'hil_park:%' AND updated_at >= NOW() - INTERVAL '2 hours' \
                         ) \
                         SELECT to_char(date_trunc('hour', ts AT TIME ZONE 'UTC'), 'YYYY-MM-DD\"T\"HH24:') || \
                                LPAD((FLOOR(EXTRACT(MINUTE FROM ts AT TIME ZONE 'UTC') / 5)::int * 5)::text, 2, '0') || ':00Z' AS slot_utc, \
                                count(*)::bigint AS total, \
                                SUM(CASE WHEN mode = 'shadow' THEN 1 ELSE 0 END)::bigint AS shadow_cnt, \
                                SUM(CASE WHEN action_kind LIKE '%hil%' OR action_kind LIKE '%approval%' THEN 1 ELSE 0 END)::bigint AS hil_cnt, \
                                SUM(CASE WHEN action_kind LIKE '%deny%' OR action_kind LIKE '%block%' THEN 1 ELSE 0 END)::bigint AS deny_cnt \
                         FROM recent_u GROUP BY 1 ORDER BY 1";

    let src_sql = "SELECT key, value::text, \
                   to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                   GREATEST(0, EXTRACT(EPOCH FROM (NOW() - COALESCE( \
                     CASE WHEN value->>'observed_at' ~ '^[0-9]{4}-[0-9]{2}-[0-9]{2}T' \
                          THEN (value->>'observed_at')::timestamptz ELSE NULL END, \
                     updated_at \
                   )))::bigint) \
                   FROM state_kv WHERE key LIKE 'observation-campaign:source:%' ORDER BY key LIMIT 32";

    let (
        Ok(rt),
        Ok(inc),
        Ok(hil_cnt),
        Ok(hil),
        Ok(snap),
        audit_res,
        fresh_res,
        recent_5m_res,
        src_res,
    ) = tokio::join!(
        db.query_single_readonly(rt_sql),
        db.query_single_readonly(inc_sql),
        db.query_single_readonly(hil_cnt_sql),
        db.query_single_readonly(hil_sql),
        db.query_single_readonly(snap_sql),
        db.query_single_readonly(audit_sql),
        db.query_single_readonly(fresh_sql),
        db.query_single_readonly(recent_5m_sql),
        db.query_single_readonly(src_sql),
    )
    else {
        return db.not_measured(
            "operations",
            "/api/v1/operations/live/stream",
            "postgres_unreachable",
        );
    };

    let db_latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let hil_total = hil_cnt
        .rows
        .first()
        .and_then(|r| cell_i64(r, 0))
        .unwrap_or(0);
    let resource_count = snap.rows.first().and_then(|r| cell_i64(r, 0)).unwrap_or(0);
    let link_count = snap.rows.first().and_then(|r| cell_i64(r, 1)).unwrap_or(0);

    let mut hil_by_corr: BTreeMap<String, Value> = BTreeMap::new();
    let mut hil_by_approval: BTreeMap<String, Value> = BTreeMap::new();
    let mut hil_queue_items: Vec<Value> = Vec::new();
    for (idx, r) in hil.rows.iter().enumerate() {
        let v = parse_json_cell(r, 1);
        let approval_id = str_field(&v, &["approval_id"]);
        let corr_id = str_field(&v, &["correlation_id"]);
        let item = json!({
            "key": cell_str(r, 0),
            "approval_id": approval_id,
            "correlation_id": corr_id,
            "rule_id": str_field(&v, &["rule_id"]),
            "action_type": str_field(&v, &["action_type"]),
            "severity": str_field(&v, &["severity"]),
            "status": str_field(&v, &["status"]),
            "target": str_field(&v, &["action", "target_resource_ref"]),
            "updated_at": cell_str(r, 2)
        });
        if !corr_id.is_empty() {
            hil_by_corr.entry(corr_id).or_insert_with(|| item.clone());
        }
        if !approval_id.is_empty() {
            hil_by_approval
                .entry(approval_id)
                .or_insert_with(|| item.clone());
        }
        if idx < 8 {
            hil_queue_items.push(item);
        }
    }

    let mut latest_audit_seq: Option<i64> = None;
    let mut latest_audit_events: Vec<Value> = Vec::new();
    if let Ok(aud) = audit_res {
        latest_audit_seq = aud.rows.first().and_then(|r| cell_i64(r, 0));
        for r in &aud.rows {
            let corr_id = cell_str(r, 1);
            let mut target = cell_str(r, 6);
            let resource_type = cell_str(r, 7);
            let mut rule_id = cell_str(r, 8);
            let mut action_type = cell_str(r, 9);
            let mut severity = cell_str(r, 10);
            let mut approval_id = cell_str(r, 11);
            let reason = cell_str(r, 12);

            let linked_hil = hil_by_approval
                .get(&approval_id)
                .or_else(|| hil_by_corr.get(&corr_id));
            if let Some(h) = linked_hil {
                if target.is_empty() {
                    target = str_field(h, &["target"]);
                }
                if rule_id.is_empty() {
                    rule_id = str_field(h, &["rule_id"]);
                }
                if action_type.is_empty() {
                    action_type = str_field(h, &["action_type"]);
                }
                if severity.is_empty() {
                    severity = str_field(h, &["severity"]);
                }
                if approval_id.is_empty() {
                    approval_id = str_field(h, &["approval_id"]);
                }
            }
            let resource_name = target
                .rsplit('/')
                .next()
                .filter(|s| !s.is_empty())
                .unwrap_or("")
                .to_string();
            latest_audit_events.push(json!({
                "seq": cell_i64(r, 0),
                "correlation_id": corr_id,
                "action_kind": cell_str(r, 2),
                "actor": cell_str(r, 3),
                "mode": cell_str(r, 4),
                "created_at": cell_str(r, 5),
                "target": target,
                "resource_name": resource_name,
                "resource_type": resource_type,
                "rule_id": rule_id,
                "action_type": action_type,
                "severity": severity,
                "approval_id": approval_id,
                "reason": reason
            }));
        }
    }
    let (server_now_utc, latest_event_at, events_last_1h, events_last_24h) = fresh_res
        .ok()
        .and_then(|res| {
            res.rows.first().map(|r| {
                (
                    cell_str(r, 0),
                    cell_str(r, 1),
                    cell_i64(r, 2).unwrap_or(0),
                    cell_i64(r, 3).unwrap_or(0),
                )
            })
        })
        .unwrap_or_else(|| (String::new(), String::new(), 0, 0));
    let recent_5m_buckets: Vec<Value> = recent_5m_res
        .ok()
        .map(|res| {
            res.rows
                .iter()
                .map(|r| {
                    json!({
                        "slot_utc": cell_str(r, 0),
                        "total": cell_i64(r, 1).unwrap_or(0),
                        "shadow": cell_i64(r, 2).unwrap_or(0),
                        "hil": cell_i64(r, 3).unwrap_or(0),
                        "deny": cell_i64(r, 4).unwrap_or(0)
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let observed_at = if !latest_event_at.is_empty() {
        latest_event_at.clone()
    } else {
        latest_audit_events
            .first()
            .and_then(|e| e.get("created_at").and_then(Value::as_str))
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .or_else(|| {
                rt.rows
                    .first()
                    .map(|r| cell_str(r, 3))
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or_default()
    };

    let source_health: Vec<Value> = src_res
        .ok()
        .map(|res| {
            res.rows
                .iter()
                .map(|r| super::source_freshness::build_source_health_entry(r))
                .collect()
        })
        .unwrap_or_default();
    let (open_op_alerts, open_prev_gaps, unauth_changes_open, latest_rca_present) =
        super::observability_closed_loop::fetch_closed_loop_live_counts(db).await;

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "server_now_utc": server_now_utc,
        "latest_event_at": latest_event_at,
        "events_last_1h": events_last_1h,
        "events_last_24h": events_last_24h,
        "recent_5m_buckets": recent_5m_buckets,
        "source_health": source_health,
        "db_latency_ms": db_latency_ms,
        "observed_at": observed_at,
        "latest_audit_seq": latest_audit_seq,
        "latest_audit_events": latest_audit_events,
        "counts": {
            "realtime_resources": rt.rows.len(),
            "incidents": inc.rows.len(),
            "hil_pending": hil_total,
            "observed_resources": resource_count,
            "observed_links": link_count,
            "operational_alerts_open": open_op_alerts,
            "open_preventive_guard_gaps": open_prev_gaps,
            "unauthorized_changes_open": unauth_changes_open,
            "latest_rca_present": latest_rca_present
        },
        "realtime_resources": rt.rows.iter().map(|r| json!({
            "resource_id": cell_str(r, 0),
            "change_kind": cell_str(r, 1),
            "resource_type": cell_str(r, 2),
            "observed_at": cell_str(r, 3)
        })).collect::<Vec<_>>(),
        "incidents": inc.rows.iter().map(|r| json!({
            "correlation_id": cell_str(r, 0),
            "state": cell_str(r, 1),
            "vertical": cell_str(r, 2),
            "severity": cell_str(r, 3),
            "incident_number": cell_str(r, 4)
        })).collect::<Vec<_>>(),
        "hil_queue": hil_queue_items
    })
}

pub(crate) fn is_synthetic_gpu_observation(key: &str, parsed: &Value, detail: &Value) -> bool {
    let key_low = key.trim().to_ascii_lowercase();
    if key_low.starts_with("runtime:gpu-observation:gpu-h100-0:") {
        return true;
    }
    let corr = str_field(parsed, &["correlation_id"]).to_ascii_lowercase();
    let ev_id = str_field(parsed, &["event_id"]).to_ascii_lowercase();
    let src = str_field(detail, &["source"]).to_ascii_lowercase();
    let origin = str_field(detail, &["evidence_origin"]).to_ascii_lowercase();
    corr == "gpu-live-observation"
        || ev_id.starts_with("gpu-live-")
        || src == "synthetic"
        || origin == "synthetic"
}

pub(crate) fn is_vm_power_state_stopped(power_state: &str) -> bool {
    let low = power_state.trim().to_ascii_lowercase();
    low.contains("deallocated") || low.contains("stopped") || low == "off"
}

pub(crate) fn infer_azure_gpu_model(vm_size: &str) -> Option<String> {
    let trimmed = vm_size.trim();
    let up = trimmed.to_ascii_uppercase();
    let is_n_series = up.starts_with("STANDARD_NC")
        || up.starts_with("STANDARD_ND")
        || up.starts_with("STANDARD_NV")
        || up.starts_with("STANDARD_NG");
    if !is_n_series {
        return None;
    }
    let family = if up.contains("H200") {
        "NVIDIA H200"
    } else if up.contains("H100") {
        "NVIDIA H100"
    } else if up.contains("A100") {
        "NVIDIA A100"
    } else if up.contains("A10G") {
        "NVIDIA A10G"
    } else if up.contains("A10") {
        "NVIDIA A10"
    } else if up.contains("L40S") {
        "NVIDIA L40S"
    } else if up.contains("T4") {
        "NVIDIA T4"
    } else if up.contains("V100")
        || up.contains("NC6S_V3")
        || up.contains("NC12S_V3")
        || up.contains("NC24S_V3")
    {
        "NVIDIA V100"
    } else if up.contains("MI300") {
        "AMD Instinct MI300X"
    } else if up.contains("V710") {
        "AMD Radeon PRO V710"
    } else if up.contains("V620") {
        "AMD Radeon PRO V620"
    } else {
        "Azure GPU Accelerator"
    };
    Some(format!("{family} ({trimmed})"))
}

pub(super) fn extract_gpu_vm_sku(doc: &Value) -> String {
    for path in [
        &["properties", "properties", "hardwareProfile", "vmSize"][..],
        &["properties", "hardwareProfile", "vmSize"][..],
        &["hardwareProfile", "vmSize"][..],
        &["properties", "sku", "name"][..],
        &["sku", "name"][..],
        &["properties", "vm_size"][..],
        &["vm_size"][..],
    ] {
        let v = str_field(doc, path);
        if !v.is_empty() {
            return v;
        }
    }
    String::new()
}

pub(super) fn extract_vm_power_state(doc: &Value) -> String {
    for path in [
        &[
            "properties",
            "properties",
            "extended",
            "instanceView",
            "powerState",
            "code",
        ][..],
        &[
            "properties",
            "extended",
            "instanceView",
            "powerState",
            "code",
        ][..],
        &["properties", "status"][..],
        &["status"][..],
    ] {
        let v = str_field(doc, path);
        if !v.is_empty() {
            return v;
        }
    }
    String::new()
}

pub async fn fetch_gpu_observations(db: &DbHandle) -> Value {
    let obs_sql = "SELECT key, value::text, \
                   to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                   EXTRACT(EPOCH FROM (NOW() - updated_at))::bigint \
                   FROM state_kv WHERE key LIKE 'runtime:gpu-observation:%' \
                   ORDER BY updated_at DESC, key DESC LIMIT 50";
    let onto_gpu_sql = "SELECT id, properties::text, \
                        to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                        FROM ontology_resource \
                        WHERE object_type = 'Resource' \
                          AND properties::text ~* 'Standard_N[CDVG]' \
                        ORDER BY updated_at DESC LIMIT 30";
    let snap_gpu_sql = "SELECT r.resource_id, r.props::text, \
                        to_char(r.last_seen AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                        FROM inventory_snapshot_resource r \
                        JOIN inventory_snapshot s ON r.snapshot_id = s.id \
                        WHERE s.status = 'active' \
                          AND r.props::text ~* 'Standard_N[CDVG]' \
                        ORDER BY r.last_seen DESC LIMIT 30";
    let (obs_res, onto_res, snap_res) = tokio::join!(
        db.query_single_readonly(obs_sql),
        db.query_single_readonly(onto_gpu_sql),
        db.query_single_readonly(snap_gpu_sql),
    );
    let Ok(res) = obs_res else {
        return db.not_measured(
            "operations",
            "/api/v1/operations/gpu",
            "postgres_unreachable",
        );
    };

    const STALE_OBS_SECS: i64 = 24 * 3600;
    let mut latest_by_gpu: BTreeMap<String, Value> = BTreeMap::new();
    let mut observed_resource_refs: std::collections::BTreeSet<String> =
        std::collections::BTreeSet::new();
    let mut driver_observations: Vec<fdai_domain_core::gpu_driver_verification::GpuDriverObservation> =
        Vec::new();
    let mut samples: Vec<Value> = Vec::new();
    let mut synthetic_filtered: usize = 0;

    for row in &res.rows {
        let key = cell_str(row, 0);
        let parsed = parse_json_cell(row, 1);
        let updated_at = cell_str(row, 2);
        let age_secs = cell_i64(row, 3).unwrap_or(0);
        let detail = parsed.get("detail").unwrap_or(&parsed);
        if is_synthetic_gpu_observation(&key, &parsed, detail) {
            synthetic_filtered += 1;
            continue;
        }
        if let Some(obs) = super::gpu_driver_probe::parse_gpu_driver_observation_from_kv_row(
            &key,
            &parsed,
            &updated_at,
            age_secs,
        ) {
            driver_observations.push(obs);
        }
        let gpu_id = {
            let id = str_field(detail, &["gpu_id"]);
            if id.is_empty() {
                key.clone()
            } else {
                id
            }
        };
        let is_stale = age_secs > STALE_OBS_SECS;
        let mem_used = num_field(detail, &["memory_used_mib"]);
        let mem_total = num_field(detail, &["memory_total_mib"]);
        let vram_pct = match (mem_used, mem_total) {
            (Some(u), Some(t)) if t > 0.0 => Some(((u / t) * 1000.0).round() / 10.0),
            _ => None,
        };
        let observed_at = {
            let ts = str_field(detail, &["observed_at"]);
            if ts.is_empty() {
                updated_at.clone()
            } else {
                ts
            }
        };
        let raw_collector = str_field(detail, &["collector_status"]);
        let collector_status = if is_stale {
            String::from("stale")
        } else if raw_collector.is_empty() {
            String::from("ready")
        } else {
            raw_collector
        };
        let resource_ref = str_field(detail, &["resource_ref"]);
        if !resource_ref.is_empty() {
            observed_resource_refs.insert(resource_ref.to_ascii_lowercase());
        }
        let model_str = str_field(detail, &["model"]);
        let driver_version = {
            let dv = str_field(detail, &["driver_version"]);
            if dv.is_empty() {
                str_field(detail, &["nvidia_driver_version"])
            } else {
                dv
            }
        };
        let cuda_version = str_field(detail, &["cuda_version"]);
        let gpu_vendor = if model_str.to_ascii_lowercase().contains("nvidia")
            || str_field(detail, &["source"])
                .to_ascii_lowercase()
                .contains("nvidia")
        {
            "NVIDIA"
        } else if model_str.to_ascii_lowercase().contains("amd") {
            "AMD"
        } else {
            "Unknown"
        };
        let entry = json!({
            "key": key,
            "gpu_id": gpu_id,
            "model": model_str,
            "gpu_vendor": gpu_vendor,
            "driver_version": if driver_version.is_empty() { Value::Null } else { json!(driver_version) },
            "cuda_version": if cuda_version.is_empty() { Value::Null } else { json!(cuda_version) },
            "source": str_field(detail, &["source"]),
            "resource_ref": resource_ref,
            "collector_status": collector_status,
            "stale": is_stale,
            "age_seconds": age_secs,
            "evidence_origin": str_field(detail, &["evidence_origin"]),
            "utilization_pct": if is_stale { Value::Null } else { json!(num_field(detail, &["utilization_pct"])) },
            "temperature_c": if is_stale { Value::Null } else { json!(num_field(detail, &["temperature_c"])) },
            "power_w": if is_stale { Value::Null } else { json!(num_field(detail, &["power_w"])) },
            "power_limit_w": num_field(detail, &["power_limit_w"]).or_else(|| num_field(detail, &["max_power_w"])),
            "queue_depth": if is_stale { Value::Null } else { json!(num_field(detail, &["queue_depth"]).or_else(|| num_field(detail, &["inference_queue"]))) },
            "xid_code": num_field(detail, &["xid_code"]),
            "memory_used_mib": if is_stale { Value::Null } else { json!(mem_used) },
            "memory_total_mib": mem_total,
            "vram_pct": if is_stale { Value::Null } else { json!(vram_pct) },
            "finding": detail.get("finding").cloned().unwrap_or(Value::Null),
            "action": detail.get("action").cloned().unwrap_or(Value::Null),
            "agent_path": detail.get("agent_path").cloned().unwrap_or_else(|| json!([])),
            "observed_at": observed_at,
            "updated_at": updated_at
        });
        latest_by_gpu.entry(gpu_id).or_insert_with(|| entry.clone());
        samples.push(entry);
    }

    let mut azure_gpu_nodes: Vec<Value> = Vec::new();
    let mut seen_azure_ids: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut arm_docs_by_ref: BTreeMap<String, Value> = BTreeMap::new();
    for query_res in [onto_res, snap_res] {
        let Ok(qr) = query_res else {
            continue;
        };
        for row in &qr.rows {
            let res_id = cell_str(row, 0);
            let res_id_low = res_id.to_ascii_lowercase();
            if res_id.is_empty() {
                continue;
            }
            let doc = parse_json_cell(row, 1);
            arm_docs_by_ref
                .entry(res_id_low.clone())
                .or_insert_with(|| doc.clone());
            if seen_azure_ids.contains(&res_id_low)
                || observed_resource_refs.contains(&res_id_low)
            {
                continue;
            }
            let updated_at = cell_str(row, 2);
            let vm_size = extract_gpu_vm_sku(&doc);
            let Some(model) = infer_azure_gpu_model(&vm_size) else {
                continue;
            };
            seen_azure_ids.insert(res_id_low);
            let vm_name = {
                let n = str_field(&doc, &["name"]);
                if !n.is_empty() {
                    n
                } else {
                    res_id.rsplit('/').next().unwrap_or(&res_id).to_string()
                }
            };
            let power_state = extract_vm_power_state(&doc);
            let stopped = is_vm_power_state_stopped(&power_state);
            let location = {
                let l = str_field(&doc, &["location"]);
                if !l.is_empty() {
                    l
                } else {
                    str_field(&doc, &["properties", "location"])
                }
            };
            let resource_group = {
                let rg = str_field(&doc, &["properties", "resourceGroup"]);
                if !rg.is_empty() {
                    rg
                } else {
                    str_field(&doc, &["resourceGroup"])
                }
            };
            let collector_status = if stopped { "stopped" } else { "not-measured" };
            let gpu_vendor = if model.to_ascii_lowercase().contains("nvidia") {
                "NVIDIA"
            } else if model.to_ascii_lowercase().contains("amd") {
                "AMD"
            } else {
                "Unknown"
            };
            let os_type = {
                let o1 = str_field(&doc, &["properties", "properties", "storageProfile", "osDisk", "osType"]);
                if !o1.is_empty() {
                    o1
                } else {
                    str_field(&doc, &["properties", "storageProfile", "osDisk", "osType"])
                }
            };
            azure_gpu_nodes.push(json!({
                "key": format!("inventory:gpu-vm:{vm_name}"),
                "gpu_id": vm_name,
                "model": model,
                "gpu_vendor": gpu_vendor,
                "vm_size": vm_size,
                "os_type": if os_type.is_empty() { Value::Null } else { json!(os_type) },
                "driver_version": Value::Null,
                "cuda_version": Value::Null,
                "power_state": power_state,
                "location": location,
                "resource_group": resource_group,
                "source": "azure_inventory",
                "resource_ref": res_id,
                "collector_status": collector_status,
                "evidence_origin": "azure_inventory_projection",
                "utilization_pct": Value::Null,
                "temperature_c": Value::Null,
                "power_w": Value::Null,
                "power_limit_w": Value::Null,
                "queue_depth": Value::Null,
                "xid_code": Value::Null,
                "memory_used_mib": Value::Null,
                "memory_total_mib": Value::Null,
                "vram_pct": Value::Null,
                "finding": Value::Null,
                "action": Value::Null,
                "agent_path": ["Huginn"],
                "observed_at": updated_at,
                "updated_at": updated_at
            }));
        }
    }

    let mut nodes: Vec<Value> = azure_gpu_nodes;
    nodes.extend(latest_by_gpu.into_values());

    let tier4_policy = super::gpu_driver_probe::load_tier4_probe_policy(db).await;
    super::gpu_driver_probe::enrich_gpu_nodes_with_driver_provenance(
        &mut nodes,
        &driver_observations,
        &arm_docs_by_ref,
        tier4_policy.opt_in_enabled,
    );

    let any_live_connected = nodes.iter().any(|n| {
        n.get("collector_status").and_then(Value::as_str) == Some("ready")
            && n.get("stale").and_then(Value::as_bool) != Some(true)
    });
    let any_stopped = nodes
        .iter()
        .any(|n| n.get("collector_status").and_then(Value::as_str) == Some("stopped"));
    let collector_status = if any_live_connected {
        "connected"
    } else if any_stopped {
        "stopped"
    } else {
        "not-measured"
    };

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "collector_status": collector_status,
        "count": nodes.len(),
        "sample_count": samples.len(),
        "synthetic_filtered": synthetic_filtered,
        "nodes": nodes,
        "samples": samples
    })
}

pub async fn fetch_incidents(db: &DbHandle, limit: Option<usize>) -> Value {
    fetch_incidents_filtered(db, limit, None).await
}

pub(super) async fn merge_saved_azure_scope_into_effective(db: &DbHandle, mut eff: Value) -> Value {
    let saved_q = db
        .query_single_readonly(
            "SELECT value::text FROM state_kv WHERE key = 'settings:onboarding:azure-scope:v1' LIMIT 1",
        )
        .await;
    let Ok(sq) = saved_q else {
        return eff;
    };
    let Some(row) = sq.rows.first() else {
        return eff;
    };
    let parsed = parse_json_cell(row, 0);
    if parsed
        .get("disconnected")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return eff;
    }
    let Some(scopes) = parsed.get("scopes").and_then(Value::as_array) else {
        return eff;
    };
    if scopes.is_empty() {
        return eff;
    }
    let mut entries: Vec<Value> = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for sc in scopes {
        let Some(sub_id) = sc
            .get("subscriptionId")
            .or_else(|| sc.get("subscription_id"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        if seen.insert(sub_id.to_ascii_lowercase()) {
            entries.push(json!({
                "subscription": sub_id,
                "address": sub_id,
                "level": "subscription",
                "resource_group": Value::Null,
                "state": "included"
            }));
        }
    }
    if entries.is_empty() {
        return eff;
    }
    if !eff.is_object() {
        eff = json!({
            "action": { "axis": "action", "entries": [] },
            "executor_boundary": { "resource_groups": [] }
        });
    }
    if let Some(obj) = eff.as_object_mut() {
        obj.insert(
            String::from("monitoring"),
            json!({ "axis": "monitoring", "entries": entries }),
        );
    }
    eff
}

pub async fn fetch_incidents_filtered(
    db: &DbHandle,
    limit: Option<usize>,
    search: Option<&str>,
) -> Value {
    fetch_incidents_filtered_scoped(db, limit, search, None).await
}

pub async fn fetch_incidents_filtered_scoped(
    db: &DbHandle,
    limit: Option<usize>,
    search: Option<&str>,
    subscription: Option<&str>,
) -> Value {
    let lim = clamp_limit(limit, 50, 100);
    let sub_clean = subscription
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"));
    let sub_scope = sub_clean.map(crate::repos::overview::subscription_scope_hash);
    let mut clauses: Vec<String> = vec![
        String::from("valid_to_seq IS NULL"),
        String::from("has_canonical_incident"),
    ];
    if let Some(q) = search.map(str::trim).filter(|s| !s.is_empty()) {
        let pat = quote_like_contains(q);
        clauses.push(format!(
            "(correlation_id ILIKE {pat} OR COALESCE(canonical_incident_id, '') ILIKE {pat} \
              OR COALESCE(canonical_incident_number, '') ILIKE {pat} OR COALESCE(search_document, '') ILIKE {pat})"
        ));
    }
    if let Some(sub) = sub_clean {
        let pat = quote_like_contains(sub);
        let scope_pat = quote_like_contains(sub_scope.as_deref().unwrap_or(sub));
        clauses.push(format!(
            "(COALESCE(search_document, '') ILIKE {pat} ESCAPE '\\' \
              OR COALESCE(search_document, '') ILIKE {scope_pat} ESCAPE '\\' \
              OR COALESCE(history::text, '') ILIKE {pat} ESCAPE '\\' \
              OR COALESCE(history::text, '') ILIKE {scope_pat} ESCAPE '\\')"
        ));
    }
    let where_clause = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };
    let sql = format!(
        "SELECT correlation_id, last_seq, projected_state, projected_vertical, \
         projected_severity, group_history_count, COALESCE(canonical_incident_id, ''), \
         COALESCE(canonical_incident_number, ''), COALESCE(canonical_opened_at, ''), \
         COALESCE(history::text, '[]') \
         FROM operator_incident_projection {where_clause} ORDER BY last_seq DESC LIMIT {lim}"
    );
    let local_inc_sql = "SELECT key, value::text, \
                         to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                         FROM state_kv WHERE (key LIKE 'console_v1:operations:incident:%' OR key LIKE 'console_v4:operations:incident:%') \
                         ORDER BY updated_at DESC LIMIT 30";
    let local_int_sql = "SELECT key, value::text, \
                         to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                         FROM state_kv WHERE (key LIKE 'console_v1:operations:intervention:%' OR key LIKE 'console_v4:operations:intervention:%') \
                         ORDER BY updated_at DESC LIMIT 50";
    let scope_sql = "SELECT value::text FROM state_kv WHERE key = 'operator-projection:operations:scope.effective' LIMIT 1";

    let (Ok(res), local_inc_res, local_int_res, scope_res) = tokio::join!(
        db.query_single_readonly(&sql),
        db.query_single_readonly(local_inc_sql),
        db.query_single_readonly(local_int_sql),
        db.query_single_readonly(scope_sql),
    ) else {
        return db.not_measured(
            "operations",
            "/api/v1/operations/incidents",
            "postgres_unreachable",
        );
    };
    let effective_scope = merge_saved_azure_scope_into_effective(
        db,
        scope_res
            .ok()
            .and_then(|r| r.rows.first().map(|row| parse_json_cell(row, 0)))
            .unwrap_or(Value::Null),
    )
    .await;

    let mut interventions_by_corr: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    if let Ok(int_rows) = local_int_res {
        for row in &int_rows.rows {
            let v = parse_json_cell(row, 1);
            let corr = str_field(&v, &["correlation_id"]);
            if !corr.is_empty() {
                interventions_by_corr.entry(corr).or_default().push(json!({
                    "key": cell_str(row, 0),
                    "action": str_field(&v, &["action"]),
                    "reason": str_field(&v, &["reason"]),
                    "actor": str_field(&v, &["actor"]),
                    "recorded_at": cell_str(row, 2)
                }));
            }
        }
    }

    let mut items: Vec<Value> = res
        .rows
        .iter()
        .map(|row| {
            let corr = cell_str(row, 0);
            let history = parse_json_cell(row, 9);
            let first_entry = history
                .as_array()
                .and_then(|arr| arr.first())
                .and_then(|it| it.get("entry"));
            let title = first_entry
                .map(|e| str_field(e, &["title"]))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| corr.clone());
            let summary = first_entry
                .map(|e| str_field(e, &["summary"]))
                .unwrap_or_default();
            let resource = first_entry
                .map(|e| str_field(e, &["target_ref", "resource_id", "resource_ref"]))
                .unwrap_or_default();
            let subscription = first_entry
                .map(|e| str_field(e, &["subscription"]))
                .unwrap_or_default();
            let rule_id = first_entry
                .map(|e| str_field(e, &["rule_id"]))
                .unwrap_or_default();
            let actor = history
                .as_array()
                .and_then(|arr| arr.first())
                .map(|it| str_field(it, &["actor"]))
                .unwrap_or_default();
            let canonical_id = cell_str(row, 6);
            let canonical_num = cell_str(row, 7);
            let mut extra_interventions: Vec<Value> = Vec::new();
            let mut seen_iv_keys: std::collections::BTreeSet<String> =
                std::collections::BTreeSet::new();
            for lookup in [&corr, &canonical_id, &canonical_num] {
                if lookup.is_empty() {
                    continue;
                }
                if let Some(list) = interventions_by_corr.get(lookup) {
                    for iv in list {
                        let k = str_field(iv, &["key"]);
                        if k.is_empty() || seen_iv_keys.insert(k) {
                            extra_interventions.push(iv.clone());
                        }
                    }
                }
            }
            json!({
                "correlation_id": corr,
                "last_seq": cell_i64(row, 1),
                "state": cell_str(row, 2),
                "vertical": cell_str(row, 3),
                "severity": cell_str(row, 4),
                "history_count": cell_i64(row, 5),
                "canonical_incident_id": canonical_id,
                "canonical_incident_number": canonical_num,
                "opened_at": cell_str(row, 8),
                "title": title,
                "summary": summary,
                "resource": resource,
                "target_ref": resource,
                "subscription": subscription,
                "rule_id": rule_id,
                "lead_agent": actor,
                "history": history,
                "interventions": extra_interventions
            })
        })
        .collect();

    if let Ok(local_rows) = local_inc_res {
        for row in &local_rows.rows {
            let v = parse_json_cell(row, 1);
            let id = str_field(&v, &["id"]);
            let local_sub = str_field(&v, &["subscription"]);
            let local_matches_sub = match sub_clean {
                None => true,
                Some(f) => {
                    let f_low = f.to_ascii_lowercase();
                    let s_low = local_sub.to_ascii_lowercase();
                    let f_scope = sub_scope.as_deref().unwrap_or("");
                    s_low.contains(&f_low)
                        || (f_low.contains(&s_low) && !s_low.is_empty())
                        || (!f_scope.is_empty()
                            && crate::repos::overview::subscription_scope_hash(&local_sub) == f_scope)
                }
            };
            if !id.is_empty() && local_matches_sub {
                items.push(json!({
                    "correlation_id": id,
                    "last_seq": 0,
                    "state": "in_progress",
                    "vertical": str_field(&v, &["vertical"]),
                    "severity": str_field(&v, &["severity"]),
                    "history_count": 1,
                    "canonical_incident_id": id,
                    "canonical_incident_number": id,
                    "opened_at": cell_str(row, 2),
                    "title": str_field(&v, &["title"]),
                    "summary": str_field(&v, &["summary"]),
                    "subscription": str_field(&v, &["subscription"]),
                    "resource": str_field(&v, &["resource"]),
                    "origin": "human-manual",
                    "lead_agent": "Operator",
                    "history": [],
                    "interventions": []
                }));
            }
        }
    }

    // Merge live critical alerts for active direct PostgreSQL query-tool sessions (Track B).
    let pg_live = fetch_pg_direct_access_live(db).await;
    if let Some(pg_alerts) = pg_live.get("alerts").and_then(Value::as_array) {
        for alert in pg_alerts.iter().rev() {
            let id = str_field(alert, &["id"]);
            if id.is_empty() {
                continue;
            }
            items.insert(
                0,
                json!({
                    "correlation_id": id,
                    "last_seq": 0,
                    "state": "open",
                    "vertical": "security",
                    "severity": "critical",
                    "history_count": 1,
                    "canonical_incident_id": id,
                    "canonical_incident_number": id,
                    "opened_at": str_field(alert, &["opened_at"]),
                    "title": str_field(alert, &["title"]),
                    "summary": str_field(alert, &["summary"]),
                    "resource": str_field(alert, &["database"]),
                    "rule_id": "postgresql-server.direct-query-tool-access",
                    "notification_route": "database_direct_access_critical_alert",
                    "origin": "pg-direct-access-guard",
                    "lead_agent": "Heimdall",
                    "execution_authority": false,
                    "hil_queue_path": "/operations/hil-queue",
                    "history": [],
                    "interventions": []
                }),
            );
        }
    }

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "effective_scope": effective_scope,
        "count": items.len(),
        "items": items
    })
}

pub async fn fetch_hil_queue(db: &DbHandle) -> Value {
    let cnt_sql = "SELECT count(*), \
                   COUNT(*) FILTER ( \
                     WHERE COALESCE(lower(kv.value->>'status'), 'pending') NOT IN ('approved', 'approve', 'approved_ready_to_execute', 'rejected', 'reject', 'expired', 'resolved', 'completed', 'cancelled', 'closed') \
                       AND NOT ( \
                         COALESCE(kv.value->'approval_context'->>'expires_at', '') ~ '^[0-9]{4}-[0-9]{2}-[0-9]{2}T' \
                         AND (kv.value->'approval_context'->>'expires_at')::timestamptz <= NOW() \
                       ) \
                       AND NOT EXISTS ( \
                         SELECT 1 FROM state_kv dec \
                         WHERE dec.key = 'console_v1:operations:hil_decision:' || COALESCE(NULLIF(kv.value->>'approval_id', ''), substring(kv.key from 10)) \
                       ) \
                   ) \
                   FROM state_kv kv WHERE kv.key LIKE 'hil_park:%'";
    let sql = "SELECT key, value::text, \
               to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
               CASE \
                 WHEN COALESCE(value->'approval_context'->>'expires_at', '') ~ '^[0-9]{4}-[0-9]{2}-[0-9]{2}T' \
                  AND (value->'approval_context'->>'expires_at')::timestamptz <= NOW() \
                 THEN 'true' ELSE 'false' \
               END \
               FROM state_kv WHERE key LIKE 'hil_park:%' ORDER BY updated_at DESC LIMIT 60";
    let dec_sql = "SELECT key, value::text, \
                   to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                   FROM state_kv WHERE (key LIKE 'console_v1:operations:hil_decision:%' OR key LIKE 'console_v4:operations:hil_decision:%') \
                   ORDER BY updated_at DESC LIMIT 60";
    let audit_sql = "SELECT seq, COALESCE(correlation_id, ''), \
                     COALESCE(entry->>'approval_id', ''), \
                     COALESCE(entry->'payload'->>'resource_id', entry->>'resource_id', entry->>'target_resource_ref', '') \
                     FROM audit_log WHERE action_kind LIKE 'hil.%' OR action_kind LIKE 'approval%' \
                     ORDER BY seq DESC LIMIT 120";
    let (Ok(cnt_res), Ok(res), dec_res, audit_res) = tokio::join!(
        db.query_single_readonly(cnt_sql),
        db.query_single_readonly(sql),
        db.query_single_readonly(dec_sql),
        db.query_single_readonly(audit_sql),
    ) else {
        return db.not_measured(
            "operations",
            "/api/v1/operations/hil-queue",
            "postgres_unreachable",
        );
    };

    let mut audit_seq_by_corr: BTreeMap<String, i64> = BTreeMap::new();
    let mut audit_seq_by_approval: BTreeMap<String, i64> = BTreeMap::new();
    let mut audit_seq_by_target: BTreeMap<String, i64> = BTreeMap::new();
    if let Ok(arows) = audit_res {
        for r in &arows.rows {
            if let Some(seq) = cell_i64(r, 0) {
                let corr = cell_str(r, 1);
                if !corr.is_empty() {
                    audit_seq_by_corr.entry(corr).or_insert(seq);
                }
                let appr = cell_str(r, 2);
                if !appr.is_empty() {
                    audit_seq_by_approval.entry(appr).or_insert(seq);
                }
                let tgt = cell_str(r, 3);
                if !tgt.is_empty() {
                    audit_seq_by_target.entry(tgt).or_insert(seq);
                }
            }
        }
    }

    let total_count = cnt_res
        .rows
        .first()
        .and_then(|r| cell_i64(r, 0))
        .unwrap_or(0);
    let pending_count = cnt_res
        .rows
        .first()
        .and_then(|r| cell_i64(r, 1))
        .unwrap_or(0);

    let mut decisions_map: BTreeMap<String, Value> = BTreeMap::new();
    if let Ok(drows) = dec_res {
        for r in &drows.rows {
            let v = parse_json_cell(r, 1);
            let aid = str_field(&v, &["approval_id"]);
            if !aid.is_empty() {
                decisions_map.insert(
                    aid,
                    json!({
                        "decision": str_field(&v, &["decision"]),
                        "reason": str_field(&v, &["reason"]),
                        "actor": str_field(&v, &["actor"]),
                        "recorded_at": cell_str(r, 2)
                    }),
                );
            }
        }
    }

    let items: Vec<Value> = res
        .rows
        .iter()
        .map(|row| {
            let key = cell_str(row, 0);
            let parsed = parse_json_cell(row, 1);
            let updated_at = cell_str(row, 2);
            let approval_id = {
                let id = str_field(&parsed, &["approval_id"]);
                if id.is_empty() {
                    key.strip_prefix("hil_park:").unwrap_or(&key).to_string()
                } else {
                    id
                }
            };
            let local_decision = decisions_map.get(&approval_id).cloned().unwrap_or(Value::Null);
            let is_expired_row = cell_str(row, 3) == "true";
            let raw_status = if !local_decision.is_null() {
                str_field(&local_decision, &["decision"])
            } else {
                str_field(&parsed, &["status"])
            };
            let is_terminal = matches!(
                raw_status.trim().to_ascii_lowercase().as_str(),
                "approved"
                    | "approve"
                    | "approved_ready_to_execute"
                    | "rejected"
                    | "reject"
                    | "expired"
                    | "resolved"
                    | "completed"
                    | "cancelled"
                    | "closed"
            );
            let status = if !is_terminal && is_expired_row {
                "expired".to_string()
            } else if raw_status.is_empty() {
                "pending".to_string()
            } else {
                raw_status
            };
            let correlation_id = str_field(&parsed, &["correlation_id"]);
            let target_ref = str_field(&parsed, &["action", "target_resource_ref"]);
            let audit_seq = audit_seq_by_approval
                .get(&approval_id)
                .copied()
                .or_else(|| audit_seq_by_corr.get(&correlation_id).copied())
                .or_else(|| audit_seq_by_target.get(&target_ref).copied());
            json!({
                "key": key,
                "approval_id": approval_id,
                "audit_seq": audit_seq,
                "rule_id": str_field(&parsed, &["rule_id"]),
                "category": str_field(&parsed, &["category"]),
                "severity": str_field(&parsed, &["severity"]),
                "status": status,
                "expired": !is_terminal && is_expired_row,
                "action_type": str_field(&parsed, &["action_type"]),
                "mode": str_field(&parsed, &["action", "mode"]),
                "target_resource_ref": target_ref,
                "correlation_id": correlation_id,
                "submitter_oid": str_field(&parsed, &["submitter_oid"]),
                "parked_at": str_field(&parsed, &["parked_at"]),
                "quorum_required": str_field(&parsed, &["effective_quorum_required"]),
                "idempotency_key": str_field(&parsed, &["idempotency_key"]),
                "rollback_ref": str_field(&parsed, &["action", "rollback_ref"]),
                "stop_condition": parsed.pointer("/action/stop_condition").cloned().unwrap_or(Value::Null),
                "blast_radius": parsed.pointer("/action/blast_radius").cloned().unwrap_or(Value::Null),
                "approval_context": parsed.get("approval_context").cloned().unwrap_or(Value::Null),
                "local_decision": local_decision,
                "updated_at": updated_at
            })
        })
        .collect();

    let private_aks = crate::repos::private_aks::fetch_private_aks_proposals(db).await;

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "total_count": total_count,
        "pending_count": pending_count,
        "count": items.len(),
        "items": items,
        "private_aks_proposals": private_aks,
    })
}

pub(crate) fn normalize_security_priority(severity: &str) -> &'static str {
    match severity.trim().to_ascii_lowercase().as_str() {
        "critical" => "P0",
        "high" => "P1",
        "medium" => "P2",
        "low" | "info" | "clear" => "P3",
        _ => "TBD",
    }
}

pub(crate) fn security_severity_rank(severity: &str) -> u8 {
    match severity.trim().to_ascii_lowercase().as_str() {
        "critical" => 0,
        "high" => 1,
        "medium" => 2,
        "undetermined" => 3,
        "low" | "info" => 4,
        _ => 5,
    }
}

pub(crate) fn infer_code_ecosystem(file_path: &str) -> &'static str {
    let lower = file_path.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return "Container/Deps";
    }
    let file_name = lower.rsplit('/').next().unwrap_or(&lower);
    if file_name.starts_with("dockerfile") || file_name.ends_with(".dockerfile") {
        "Dockerfile"
    } else if file_name == "requirements.txt"
        || (file_name.starts_with("requirements") && file_name.ends_with(".txt"))
        || file_name == "pyproject.toml"
        || file_name == "poetry.lock"
        || file_name == "uv.lock"
        || file_name.ends_with(".py")
    {
        "Python"
    } else if file_name == "package-lock.json"
        || file_name == "package.json"
        || file_name == "yarn.lock"
        || file_name == "pnpm-lock.yaml"
        || file_name.ends_with(".ts")
        || file_name.ends_with(".tsx")
        || file_name.ends_with(".js")
        || file_name.ends_with(".jsx")
    {
        "Node.js"
    } else if file_name == "go.mod" || file_name == "go.sum" || file_name.ends_with(".go") {
        "Go"
    } else if file_name == "cargo.toml" || file_name == "cargo.lock" || file_name.ends_with(".rs") {
        "Rust"
    } else if file_name.ends_with(".tf")
        || file_name.ends_with(".tfvars")
        || file_name.ends_with(".hcl")
    {
        "Terraform"
    } else if file_name.ends_with(".yaml") || file_name.ends_with(".yml") {
        "Kubernetes YAML"
    } else if file_name == "pom.xml"
        || file_name.starts_with("build.gradle")
        || file_name.ends_with(".java")
    {
        "Java"
    } else if file_name.ends_with(".csproj")
        || file_name == "packages.lock.json"
        || file_name.ends_with(".cs")
    {
        ".NET"
    } else {
        "Container/Deps"
    }
}

pub(crate) fn extract_cvss_score(rationale: &str) -> Option<f64> {
    if !rationale.to_ascii_lowercase().contains("cvss") {
        return None;
    }
    let mut best: Option<f64> = None;
    for token in rationale.split(|c: char| c.is_whitespace() || c == ',' || c == ';') {
        if let Some((_, rhs)) = token.split_once('=') {
            let cleaned = rhs.trim_matches(|c: char| !c.is_ascii_digit() && c != '.');
            if let Ok(v) = cleaned.parse::<f64>() {
                if (0.0..=10.0).contains(&v) {
                    best = Some(best.map_or(v, |prev| prev.max(v)));
                }
            }
        }
    }
    best
}
