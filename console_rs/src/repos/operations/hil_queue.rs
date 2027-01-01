// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `hil_queue` split from `operations`.

#[allow(unused_imports)]
use super::*;
use fdai_agents::promotion::{own_approval, RUNTIME_POLICY_KEY};
use fdai_domain_core::change_freeze::{is_only_work, touching, ACTIVE_HOLDS_SQL};

/// Whether the person who approves made the request.
#[derive(Debug, PartialEq, Eq)]
pub enum OwnRequest {
    /// Somebody else made it.
    No,
    /// Nobody approves an own request.
    Refused,
    /// The same for a restart, for which an owner could allow it.
    RestartRefused,
    /// A restart, and an owner allows it.
    RestartAllowed,
}

/// Whether this person made the request, and whether they may approve it anyway.
///
/// The agents check it again, also for more than one requester. This answer only tells the person at once.
pub async fn own_request(db: &DbHandle, approval_id: &str, person: &str) -> OwnRequest {
    let sql = format!(
        "SELECT value->>'submitter_oid', value->>'action_type', \
           (SELECT value::text FROM state_kv WHERE key = '{RUNTIME_POLICY_KEY}') FROM state_kv WHERE key = {}",
        fdai_adapter_postgres::pg_quote_literal(&format!("hil_park:{approval_id}"))
    );
    let Ok(found) = db.query_single_readonly(&sql).await else {
        return OwnRequest::No;
    };
    match found.rows.first() {
        Some(row) if cell_str(row, 0).eq_ignore_ascii_case(person) => {
            let action = cell_str(row, 1);
            if own_approval(Some(&parse_json_cell(row, 2)), &action).is_some() {
                OwnRequest::RestartAllowed
            } else if action == fdai_agents::change::RESTART {
                OwnRequest::RestartRefused
            } else {
                OwnRequest::Refused
            }
        }
        _ => OwnRequest::No,
    }
}

/// The change of the agents' own rules, which touches no resource.
const RULE_CHANGE: &str = "governance.retire-rule";

/// The code of the reason why only an administrator can settle this request: a freeze period is active
/// for its resource, or somebody works on it. When two people must approve, one of them may be another
/// approver.
///
/// The agents check it again before anything runs. This answer only tells the person at once.
pub async fn needs_an_administrator(db: &DbHandle, approval_id: &str) -> Option<&'static str> {
    let sql = format!(
        "SELECT COALESCE(value->'action'->>'target_resource_ref', '') FROM state_kv WHERE key = {} \
           AND value->'action'->>'mode' = 'enforce' AND value->>'action_type' <> '{RULE_CHANGE}' \
           AND COALESCE(value->>'effective_quorum_required', '1') IN ('0', '1')",
        fdai_adapter_postgres::pg_quote_literal(&format!("hil_park:{approval_id}"))
    );
    let (Ok(asked), Ok(freezes)) =
        tokio::join!(db.query_single_readonly(&sql), db.query_single_readonly(ACTIVE_HOLDS_SQL))
    else {
        return None;
    };
    let holds = touching(&freezes.rows, &cell_str(asked.rows.first()?, 0));
    match holds.is_empty() {
        true => None,
        false if is_only_work(&holds) => Some("work_needs_administrator"),
        false => Some("freeze_needs_administrator"),
    }
}

pub async fn fetch_hil_queue(db: &DbHandle) -> Value {
    let cnt_sql = concat!(
        "SELECT count(*), COUNT(*) FILTER (WHERE ",
        crate::repos::overview::hil_park_pending_predicate_sql!(),
        ") FROM state_kv kv WHERE kv.key LIKE 'hil_park:%'"
    );
    let sql = "SELECT key, value::text, \
               to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
               CASE \
                 WHEN COALESCE(value->'approval_context'->>'expires_at', '') ~ '^[0-9]{4}-[0-9]{2}-[0-9]{2}T' \
                  AND (value->'approval_context'->>'expires_at')::timestamptz <= NOW() \
                 THEN 'true' ELSE 'false' \
               END \
               FROM state_kv WHERE key LIKE 'hil_park:%' \
               ORDER BY (COALESCE(value->>'status', 'pending') = 'pending') DESC, updated_at DESC LIMIT 80";
    let dec_sql = "SELECT key, value::text, \
                   to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                   FROM state_kv WHERE key LIKE 'console_v1:operations:hil_decision:%' \
                   ORDER BY updated_at DESC LIMIT 60";
    let audit_sql = "SELECT seq, COALESCE(correlation_id, ''), \
                     COALESCE(entry->>'approval_id', ''), \
                     COALESCE(entry->'payload'->>'resource_id', entry->>'resource_id', entry->>'target_resource_ref', '') \
                     FROM audit_log WHERE action_kind LIKE 'hil.%' OR action_kind LIKE 'approval%' \
                     ORDER BY seq DESC LIMIT 120";
    // Var opens a limited number of questions. The rest wait in its memory until there is room.
    let waiting_sql = "SELECT count(*), \
                       count(*) FILTER (WHERE value->'request'->>'mode' = 'enforce') \
                       FROM agent_state WHERE agent = 'Var' AND starts_with(key, 'ask:')";
    let (Ok(cnt_res), Ok(res), dec_res, audit_res, waiting_res, freeze_res) = tokio::join!(
        db.query_single_readonly(cnt_sql),
        db.query_single_readonly(sql),
        db.query_single_readonly(dec_sql),
        db.query_single_readonly(audit_sql),
        db.query_single_readonly(waiting_sql),
        db.query_single_readonly(ACTIVE_HOLDS_SQL),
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

    // Null when the calendar was not read, because an empty list would say that no freeze is active.
    let freezes = freeze_res.ok().map(|found| found.rows);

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
                        "actor_name": str_field(&v, &["actor_name"]),
                        "actor_role": str_field(&v, &["actor_role"]),
                        "own_request": v["own_request"] == true,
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
            let real = parsed["action"]["mode"] == "enforce" && parsed["action_type"] != RULE_CHANGE;
            let frozen = if real && !is_terminal && !is_expired_row {
                freezes.as_ref().map_or(Value::Null, |rows| json!(touching(rows, &target_ref)))
            } else {
                json!([])
            };
            let action = str_field(&parsed, &["action_type"]);
            json!({
                "key": key,
                "can_change": requested_actions::can_change(&action, &target_ref),
                "proof": fdai_agents::proof::of(&action, target_ref.trim_start_matches("resource:")),
                "freezes": frozen,
                "during_freeze": parsed["during_freeze"],
                "administrator": parsed["administrator_name"].as_str().or_else(|| parsed["administrator"].as_str()),
                "approval_id": approval_id,
                "audit_seq": audit_seq,
                "rule_id": str_field(&parsed, &["rule_id"]),
                "category": str_field(&parsed, &["category"]),
                "severity": str_field(&parsed, &["severity"]),
                "status": status,
                "checks": str_field(&parsed, &["checks"]),
                "checks_wait_for": str_field(&parsed, &["checks_wait_for"]),
                "expired": !is_terminal && is_expired_row,
                "action_type": action,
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

    // An unreadable count stays null, because zero would say that nothing waits.
    let waiting = waiting_res.ok().and_then(|found| {
        let row = found.rows.first()?;
        Some(json!({"total": cell_i64(row, 0)?, "real": cell_i64(row, 1)?}))
    });

    let private_aks = crate::repos::private_aks::fetch_private_aks_proposals(db).await;

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "total_count": total_count,
        "pending_count": pending_count,
        "count": items.len(),
        "waiting_questions": waiting,
        "items": items,
        "private_aks_proposals": private_aks,
    })
}
