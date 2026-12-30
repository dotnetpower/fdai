// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Background tasks (`operations/background-tasks`) PostgreSQL repository.
//! Separates read-only operator investigations (`operator_background_task_projection`)
//! from inventory sync progress ledgers (`inventory_progress_event`) so callers never
//! fabricate broken `/evidence/audit?item=inventory.<hex>` deep links.

#[allow(unused_imports)]
use super::*;
use crate::repos::sample_records::real_progress_sql;

const SNAPSHOT_MATCH_WINDOW_SECS: i64 = 3600;
const NEARBY_AUDIT_WINDOW_SECS: i64 = 300;

#[derive(Debug, Clone)]
pub(super) struct SnapshotCandidate {
    pub id: String,
    pub status: String,
    pub source: String,
    pub resource_count: Option<i64>,
    pub link_count: Option<i64>,
    pub started_at: String,
    pub completed_at: String,
}

#[derive(Debug, Clone)]
pub(super) struct NearbyAuditCandidate {
    pub seq: i64,
    pub actor: String,
    pub action_kind: String,
    pub created_at: String,
}

pub(super) fn extract_linked_audit_seq(evidence_refs: &Value) -> Option<i64> {
    let items = evidence_refs.as_array()?;
    for item in items {
        let raw = item
            .as_str()
            .or_else(|| item.get("ref").and_then(Value::as_str))
            .or_else(|| item.get("id").and_then(Value::as_str))
            .or_else(|| item.get("item").and_then(Value::as_str))
            .unwrap_or("")
            .trim();
        let lower = raw.to_ascii_lowercase();
        let tail = lower
            .strip_prefix("audit:")
            .or_else(|| lower.strip_prefix("audit-"))
            .or_else(|| lower.strip_prefix("seq:"));
        if let Some(num_str) = tail {
            if let Ok(seq) = num_str.trim().parse::<i64>() {
                if seq > 0 {
                    return Some(seq);
                }
            }
        }
    }
    None
}

/// Parses an ISO-8601 UTC timestamp (`YYYY-MM-DDTHH:MM:SSZ` or with fractional seconds)
/// into Unix epoch seconds using Howard Hinnant's civil-to-days formula.
pub(crate) fn parse_utc_iso_epoch_secs(ts: &str) -> Option<i64> {
    let trimmed = ts.trim();
    if trimmed.len() < 19 {
        return None;
    }
    let bytes = trimmed.as_bytes();
    if bytes[4] != b'-' || bytes[7] != b'-' || (bytes[10] != b'T' && bytes[10] != b' ') {
        return None;
    }
    if bytes[13] != b':' || bytes[16] != b':' {
        return None;
    }
    let year: i64 = trimmed[0..4].parse().ok()?;
    let month: i64 = trimmed[5..7].parse().ok()?;
    let day: i64 = trimmed[8..10].parse().ok()?;
    let hour: i64 = trimmed[11..13].parse().ok()?;
    let min: i64 = trimmed[14..16].parse().ok()?;
    let sec: i64 = trimmed[17..19].parse().ok()?;
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || !(0..=23).contains(&hour)
        || !(0..=59).contains(&min)
        || !(0..=60).contains(&sec)
    {
        return None;
    }
    let y = year - i64::from(month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + hour * 3_600 + min * 60 + sec.min(59))
}

pub(super) fn extract_progress_payload_summary(payload: &Value) -> Value {
    let Some(obj) = payload.as_object() else {
        return Value::Null;
    };
    let mut out = Map::new();
    for key in [
        "scope_id",
        "subscription_id",
        "source",
        "summary",
        "message",
    ] {
        if let Some(s) = obj.get(key).and_then(Value::as_str).map(str::trim) {
            if !s.is_empty() {
                out.insert(
                    key.to_string(),
                    Value::String(s.chars().take(180).collect()),
                );
            }
        }
    }
    for key in [
        "resource_count",
        "observed_count",
        "link_count",
        "subscription_count",
    ] {
        if let Some(n) = obj.get(key).and_then(Value::as_i64) {
            if n >= 0 {
                out.insert(key.to_string(), Value::from(n));
            }
        }
    }
    if out.is_empty() {
        Value::Null
    } else {
        Value::Object(out)
    }
}

fn snapshot_to_json(snap: &SnapshotCandidate) -> Value {
    json!({
        "id": snap.id,
        "status": snap.status,
        "source": snap.source,
        "resource_count": snap.resource_count,
        "link_count": snap.link_count,
        "started_at": snap.started_at,
        "completed_at": snap.completed_at
    })
}

pub(super) fn select_snapshot_for_run(
    run_recorded_at: &str,
    snapshots: &[SnapshotCandidate],
) -> (Value, &'static str) {
    if snapshots.is_empty() {
        return (Value::Null, "none");
    }
    if let Some(run_epoch) = parse_utc_iso_epoch_secs(run_recorded_at) {
        let mut best: Option<(i64, &SnapshotCandidate)> = None;
        for snap in snapshots {
            let ref_ts = if !snap.completed_at.is_empty() {
                snap.completed_at.as_str()
            } else {
                snap.started_at.as_str()
            };
            if let Some(snap_epoch) = parse_utc_iso_epoch_secs(ref_ts) {
                let delta = (snap_epoch - run_epoch).abs();
                if delta <= SNAPSHOT_MATCH_WINDOW_SECS
                    && best.is_none_or(|(best_delta, _)| delta < best_delta)
                {
                    best = Some((delta, snap));
                }
            }
        }
        if let Some((_, matched)) = best {
            return (snapshot_to_json(matched), "time_window");
        }
    }
    (snapshot_to_json(&snapshots[0]), "latest_fallback")
}

pub(super) fn select_nearby_inventory_audit(
    run_recorded_at: &str,
    audits: &[NearbyAuditCandidate],
) -> Value {
    let Some(run_epoch) = parse_utc_iso_epoch_secs(run_recorded_at) else {
        return Value::Null;
    };
    let mut match_count: usize = 0;
    let mut best: Option<(i64, &NearbyAuditCandidate)> = None;
    for audit in audits {
        if let Some(audit_epoch) = parse_utc_iso_epoch_secs(&audit.created_at) {
            let delta = (audit_epoch - run_epoch).abs();
            if delta <= NEARBY_AUDIT_WINDOW_SECS {
                match_count += 1;
                if best.is_none_or(|(best_delta, _)| delta < best_delta) {
                    best = Some((delta, audit));
                }
            }
        }
    }
    match best {
        Some((delta_seconds, cand)) => json!({
            "match_kind": "time_window_reference_only",
            "window_seconds": NEARBY_AUDIT_WINDOW_SECS,
            "delta_seconds": delta_seconds,
            "window_match_count": match_count,
            "seq": cand.seq,
            "actor": cand.actor,
            "action_kind": cand.action_kind,
            "created_at": cand.created_at
        }),
        None => Value::Null,
    }
}

pub async fn fetch_background_tasks(db: &DbHandle) -> Value {
    let proj_sql = "SELECT task_id, task_kind, status, COALESCE(request_summary, ''), \
                    COALESCE(accountable_agent, ''), COALESCE(result_summary, ''), \
                    to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                    COALESCE(evidence_refs::text, '[]') \
                    FROM operator_background_task_projection ORDER BY updated_at DESC LIMIT 50";
    let prog_sql = concat!("SELECT run_id, MAX(sequence)::bigint AS max_seq, \
                    (ARRAY_AGG(stage ORDER BY event_id DESC))[1] AS latest_stage, \
                    (ARRAY_AGG(state ORDER BY event_id DESC))[1] AS latest_state, \
                    to_char(MAX(recorded_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                    (ARRAY_AGG(attempt_id ORDER BY event_id DESC))[1] AS latest_attempt_id, \
                    (ARRAY_AGG(record_digest ORDER BY event_id DESC))[1] AS latest_record_digest, \
                    (ARRAY_AGG(payload::text ORDER BY event_id DESC))[1] AS latest_payload \
                    FROM inventory_progress_event WHERE ", real_progress_sql!(), " \
                    GROUP BY run_id ORDER BY MAX(event_id) DESC LIMIT 20");
    let events_sql = concat!("SELECT run_id, sequence, attempt_id, stage, state, record_digest, \
                      to_char(recorded_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                      FROM inventory_progress_event \
                      WHERE run_id IN ( \
                          SELECT run_id FROM inventory_progress_event WHERE ", real_progress_sql!(), " \
                          GROUP BY run_id ORDER BY MAX(event_id) DESC LIMIT 20 \
                      ) \
                      ORDER BY run_id ASC, sequence ASC, event_id ASC LIMIT 200");
    let snap_sql = "SELECT id, status, source, resource_count, link_count, \
                    COALESCE(to_char(started_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), ''), \
                    COALESCE(to_char(completed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
                    FROM inventory_snapshot ORDER BY started_at DESC LIMIT 20";
    let nearby_audit_sql = "SELECT seq, actor, action_kind, \
                            to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                            FROM audit_log \
                            WHERE seq > (SELECT COALESCE(max(seq), 0) - 20000 FROM audit_log) \
                              AND (action_kind LIKE 'inventory%' \
                               OR COALESCE(entry->>'idempotency_key', '') LIKE 'inventory%') \
                            ORDER BY seq DESC LIMIT 80";
    let deliberation_sql = "SELECT id, title_ko, title_en, summary_ko, summary_en, cadence, \
                            trigger_kind, status, consensus_state, \
                            to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                            COALESCE(to_char(completed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), ''), \
                            duration_ms, moderator_agent \
                            FROM agent_deliberation_session ORDER BY created_at DESC LIMIT 60";
    let (proj_res, prog_res, events_res, snap_res, audit_res, deliberation_res) = tokio::join!(
        db.query_single_readonly(proj_sql),
        db.query_single_readonly(prog_sql),
        db.query_single_readonly(events_sql),
        db.query_single_readonly(snap_sql),
        db.query_single_readonly(nearby_audit_sql),
        db.query_single_readonly(deliberation_sql),
    );
    let (Ok(proj), Ok(prog)) = (proj_res, prog_res) else {
        return db.not_measured(
            "operations",
            "/api/v1/operations/background-tasks",
            "postgres_unreachable",
        );
    };

    let mut events_by_run: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    if let Ok(ev_rows) = events_res {
        for r in &ev_rows.rows {
            let run_id = cell_str(r, 0);
            if run_id.is_empty() {
                continue;
            }
            events_by_run.entry(run_id).or_default().push(json!({
                "sequence": cell_i64(r, 1),
                "attempt_id": cell_str(r, 2),
                "stage": cell_str(r, 3),
                "state": cell_str(r, 4),
                "record_digest": cell_str(r, 5),
                "recorded_at": cell_str(r, 6)
            }));
        }
    }

    let snapshots: Vec<SnapshotCandidate> = snap_res
        .ok()
        .map(|s| {
            s.rows
                .iter()
                .map(|r| SnapshotCandidate {
                    id: cell_str(r, 0),
                    status: cell_str(r, 1),
                    source: cell_str(r, 2),
                    resource_count: cell_i64(r, 3),
                    link_count: cell_i64(r, 4),
                    started_at: cell_str(r, 5),
                    completed_at: cell_str(r, 6),
                })
                .collect()
        })
        .unwrap_or_default();

    let nearby_audits: Vec<NearbyAuditCandidate> = audit_res
        .ok()
        .map(|a| {
            a.rows
                .iter()
                .filter_map(|r| {
                    let seq = cell_i64(r, 0)?;
                    Some(NearbyAuditCandidate {
                        seq,
                        actor: cell_str(r, 1),
                        action_kind: cell_str(r, 2),
                        created_at: cell_str(r, 3),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let operator_tasks: Vec<Value> = proj
        .rows
        .iter()
        .map(|r| {
            let refs_val = parse_json_cell(r, 7);
            let linked_audit_seq = extract_linked_audit_seq(&refs_val);
            let evidence_refs = if refs_val.is_array() {
                refs_val
            } else {
                json!([])
            };
            json!({
                "task_source": "operator_task",
                "task_id": cell_str(r, 0),
                "task_kind": cell_str(r, 1),
                "status": cell_str(r, 2),
                "request_summary": cell_str(r, 3),
                "accountable_agent": cell_str(r, 4),
                "result_summary": cell_str(r, 5),
                "updated_at": cell_str(r, 6),
                "evidence_refs": evidence_refs,
                "linked_audit_seq": linked_audit_seq
            })
        })
        .collect();

    let inventory_progress_runs: Vec<Value> = prog
        .rows
        .iter()
        .map(|r| {
            let run_id = cell_str(r, 0);
            let recorded_at = cell_str(r, 4);
            let payload_val = parse_json_cell(r, 7);
            let payload_summary = extract_progress_payload_summary(&payload_val);
            let (matched_snapshot, snapshot_match_kind) =
                select_snapshot_for_run(&recorded_at, &snapshots);
            let nearby_inventory_audit =
                select_nearby_inventory_audit(&recorded_at, &nearby_audits);
            let run_events = events_by_run.remove(&run_id).unwrap_or_default();
            json!({
                "task_source": "inventory_progress",
                "audit_linkage": "separate_progress_ledger",
                "run_id": run_id,
                "steps": cell_i64(r, 1),
                "stage": cell_str(r, 2),
                "state": cell_str(r, 3),
                "recorded_at": recorded_at,
                "attempt_id": cell_str(r, 5),
                "record_digest": cell_str(r, 6),
                "payload_summary": payload_summary,
                "events": run_events,
                "latest_snapshot": matched_snapshot,
                "snapshot_match_kind": snapshot_match_kind,
                "nearby_inventory_audit": nearby_inventory_audit,
                "linked_audit_seq": Value::Null
            })
        })
        .collect();

    // Null when they could not be read, so that the page does not say "none".
    let deliberations = deliberation_res.map_or(Value::Null, |found| {
        found
            .rows
            .iter()
            .map(|r| {
                json!({
                    "task_source": "deliberation",
                    "id": cell_str(r, 0),
                    "title_ko": cell_str(r, 1),
                    "title_en": cell_str(r, 2),
                    "summary_ko": cell_str(r, 3),
                    "summary_en": cell_str(r, 4),
                    "cadence": cell_str(r, 5),
                    "trigger_kind": cell_str(r, 6),
                    "status": cell_str(r, 7),
                    "consensus_state": cell_str(r, 8),
                    "created_at": cell_str(r, 9),
                    "completed_at": cell_str(r, 10),
                    "duration_ms": cell_i64(r, 11),
                    "moderator_agent": cell_str(r, 12)
                })
            })
            .collect()
    });

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "count": operator_tasks.len() + inventory_progress_runs.len(),
        "deliberations": deliberations,
        "operator_tasks": operator_tasks,
        "inventory_progress_runs": inventory_progress_runs
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_linked_audit_seq_parses_verified_audit_refs_only() {
        assert_eq!(
            extract_linked_audit_seq(&json!(["rca:case-1", "audit:86641"])),
            Some(86641)
        );
        assert_eq!(
            extract_linked_audit_seq(&json!([{ "ref": "seq:9012" }])),
            Some(9012)
        );
        assert_eq!(
            extract_linked_audit_seq(&json!([
                "inventory.0fe7392f569f4529b011853eee8f7bee",
                "audit:0",
                "audit:-5"
            ])),
            None
        );
        assert_eq!(extract_linked_audit_seq(&json!([])), None);
    }

    #[test]
    fn parse_utc_iso_epoch_secs_computes_exact_deltas() {
        let t1 = parse_utc_iso_epoch_secs("2026-11-25T10:33:54Z").unwrap();
        let t2 = parse_utc_iso_epoch_secs("2026-11-25T10:34:55Z").unwrap();
        assert_eq!(t2 - t1, 61);
        assert_eq!(parse_utc_iso_epoch_secs("invalid"), None);
    }

    #[test]
    fn select_snapshot_for_run_prefers_time_window_and_falls_back_honestly() {
        let snaps = vec![
            SnapshotCandidate {
                id: "snap-new".to_string(),
                status: "active".to_string(),
                source: "azure".to_string(),
                resource_count: Some(870),
                link_count: Some(120),
                started_at: "2026-12-08T02:00:00Z".to_string(),
                completed_at: "2026-12-08T02:01:00Z".to_string(),
            },
            SnapshotCandidate {
                id: "snap-match".to_string(),
                status: "superseded".to_string(),
                source: "azure".to_string(),
                resource_count: Some(640),
                link_count: None,
                started_at: "2026-11-25T10:30:00Z".to_string(),
                completed_at: "2026-11-25T10:35:00Z".to_string(),
            },
        ];
        let (matched, kind) = select_snapshot_for_run("2026-11-25T10:33:54Z", &snaps);
        assert_eq!(kind, "time_window");
        assert_eq!(matched["id"], "snap-match");
        assert!(matched["link_count"].is_null());

        let (fallback, fb_kind) = select_snapshot_for_run("2026-10-01T00:00:00Z", &snaps);
        assert_eq!(fb_kind, "latest_fallback");
        assert_eq!(fallback["id"], "snap-new");

        let (empty, empty_kind) = select_snapshot_for_run("2026-11-25T10:33:54Z", &[]);
        assert_eq!(empty_kind, "none");
        assert!(empty.is_null());
    }

    #[test]
    fn select_nearby_inventory_audit_matches_within_window_only() {
        let audits = vec![
            NearbyAuditCandidate {
                seq: 86641,
                actor: "fdai.measurement".to_string(),
                action_kind: "measurement.control_loop.v1".to_string(),
                created_at: "2026-11-25T10:34:55Z".to_string(),
            },
            NearbyAuditCandidate {
                seq: 86640,
                actor: "fdai.measurement".to_string(),
                action_kind: "inventory.observed".to_string(),
                created_at: "2026-11-25T10:36:00Z".to_string(),
            },
            NearbyAuditCandidate {
                seq: 90000,
                actor: "fdai.measurement".to_string(),
                action_kind: "inventory.observed".to_string(),
                created_at: "2026-12-01T00:00:00Z".to_string(),
            },
        ];
        let hit = select_nearby_inventory_audit("2026-11-25T10:33:54Z", &audits);
        assert_eq!(hit["match_kind"], "time_window_reference_only");
        assert_eq!(hit["seq"], 86641);
        assert_eq!(hit["delta_seconds"], 61);
        assert_eq!(hit["window_match_count"], 2);

        let miss = select_nearby_inventory_audit("2026-10-01T00:00:00Z", &audits);
        assert!(miss.is_null());
    }

    #[test]
    fn extract_progress_payload_summary_omits_unmeasured_fields() {
        let summary = extract_progress_payload_summary(&json!({
            "run_id": "inventory.0fe7392f569f4529b011853eee8f7bee",
            "scope_id": "sub-ddcc51",
            "resource_count": 870,
            "secret_token": "should-not-appear"
        }));
        assert_eq!(summary["scope_id"], "sub-ddcc51");
        assert_eq!(summary["resource_count"], 870);
        assert!(summary.get("secret_token").is_none());
        assert!(summary.get("link_count").is_none());
        assert!(extract_progress_payload_summary(&json!({"run_id": "x"})).is_null());
    }
}
