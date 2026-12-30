// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What waits for a person, what the agents published, and the captured browser evidence, read from
//! PostgreSQL. `None` means that the read failed or that no database is configured. It is never an
//! empty list.

use super::*;
use crate::incident_interventions::{
    record_intervention, Intervention, InterventionError, InterventionOutcome,
};

/// `limit` of a list request: the default without one, and always between 1 and `max`.
pub(super) fn list_limit(params: &BTreeMap<String, String>, default: usize, max: usize) -> usize {
    params
        .get("limit")
        .and_then(|raw| raw.trim().parse::<usize>().ok())
        .unwrap_or(default)
        .clamp(1, max)
}

/// The text of a query parameter as a quoted literal, or `None` without one.
pub(super) fn literal(params: &BTreeMap<String, String>, name: &str) -> Option<String> {
    params
        .get(name)
        .map(|raw| clamp_filter_query(raw))
        .filter(|text| !text.is_empty())
        .map(|text| pg_quote_literal(&text))
}

const UTC_FORMAT: &str = "'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'";

impl LiveInfraHandle {
    /// Stores an operator's request on an incident. See [`crate::incident_interventions`].
    pub async fn record_intervention(
        &self,
        intervention: &Intervention,
    ) -> Result<InterventionOutcome, InterventionError> {
        let cfg = self
            .pg_cfg
            .as_ref()
            .ok_or_else(|| InterventionError::Storage(String::from("database_not_configured")))?;
        let _permit = self
            .pg_sem
            .acquire()
            .await
            .map_err(|_| InterventionError::Storage(String::from("database_closed")))?;
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX));
        record_intervention(cfg, intervention, now_ms).await
    }

    /// The approval requests that a person can still decide. `total` counts all of them.
    pub async fn query_hil_queue(&self, query_str: &str, now_iso: &str) -> Option<Value> {
        let params = parse_query_params(query_str);
        let limit = list_limit(&params, 60, 200);
        let search = params
            .get("q")
            .map(|raw| clamp_filter_query(raw))
            .filter(|text| !text.is_empty())
            .map_or_else(String::new, |text| {
                let like = quote_like_contains(&text);
                format!(
                    "AND concat_ws(' ', kv.key, kv.value->>'rule_id', kv.value->>'action_type', \
                     kv.value->>'correlation_id', kv.value->'action'->>'target_resource_ref', \
                     kv.value->'approval_context'->>'title') ILIKE {like}"
                )
            });
        let sql = format!(
            "SELECT kv.key, kv.value::text, \
               to_char(kv.updated_at AT TIME ZONE 'UTC', {UTC_FORMAT}), count(*) OVER () \
             FROM state_kv kv WHERE {} {search} ORDER BY kv.updated_at DESC, kv.key LIMIT {limit}",
            crate::hil_park_pending_predicate_sql!()
        );
        let rows = self.pg_query(&sql, now_iso).await?.rows;
        let items = rows.iter().map(|row| queue_item(row)).collect::<Option<Vec<Value>>>()?;
        Some(json!({
            "items": items,
            "total": rows.first().map_or(0, |row| cell_u64(row, 3)),
            "detail_level": "full",
            "measurement_status": "measured",
            "source": "postgres-live",
        }))
    }

    /// The newest events of the agents, without their payload: it can be large, and it can hold
    /// text from the systems that the agents watch.
    pub async fn query_agent_activity(&self, query_str: &str, now_iso: &str) -> Option<Value> {
        let params = parse_query_params(query_str);
        let limit = list_limit(&params, 50, 500);
        let agent = literal(&params, "agent")
            .map_or_else(String::new, |name| format!("AND lower(publisher) = lower({name})"));
        let correlation = literal(&params, "correlation_id")
            .map_or_else(String::new, |id| format!("AND correlation_id = {id}"));
        // `left` bounds a value that an agent took from outside.
        let short = |field: &str| format!("left(payload->>'{field}', 256)");
        let sql = format!(
            "SELECT seq, event_id::text, topic, publisher, correlation_id, \
               COALESCE({state}, {status}, ''), COALESCE({action_kind}, ''), COALESCE({mode}, ''), \
               COALESCE({severity}, ''), COALESCE({rule_id}, ''), COALESCE({resource_ref}, ''), \
               to_char(emitted_at AT TIME ZONE 'UTC', {UTC_FORMAT}), \
               (extract(epoch FROM emitted_at) * 1000)::bigint \
             FROM agent_event WHERE TRUE {agent} {correlation} ORDER BY seq DESC LIMIT {limit}",
            state = short("state"),
            status = short("status"),
            action_kind = short("action_kind"),
            mode = short("mode"),
            severity = short("severity"),
            rule_id = short("rule_id"),
            resource_ref = short("resource_ref"),
        );
        let rows = self.pg_query(&sql, now_iso).await?.rows;
        let items: Vec<Value> = rows.iter().map(|row| activity_item(row)).collect();
        Some(json!({
            "items": items,
            "snapshot_at": now_iso,
            "source": "authoritative",
            "measurement_status": "measured",
        }))
    }

    /// The metadata of captured pages, through the view that hides their content.
    pub async fn query_browser_evidence(&self, query_str: &str, now_iso: &str) -> Option<Value> {
        let limit = list_limit(&parse_query_params(query_str), 50, 200);
        let sql = format!(
            "SELECT artifact_id, policy_id, policy_version, canonical_source_url, \
               canonical_final_url, to_char(captured_at AT TIME ZONE 'UTC', {UTC_FORMAT}), \
               to_char(expires_at AT TIME ZONE 'UTC', {UTC_FORMAT}), screenshot_hash, text_hash, \
               snapshot_hash, browser_version, chain_of_custody_audit_ref, legal_hold::text, \
               prompt_injection_finding_count \
             FROM operator_browser_evidence_metadata ORDER BY captured_at DESC LIMIT {limit}"
        );
        let rows = self.pg_query(&sql, now_iso).await?.rows;
        let items: Vec<Value> = rows
            .iter()
            .map(|row| {
                json!({
                    "artifact_id": cell_str(row, 0),
                    "policy_id": cell_str(row, 1),
                    "policy_version": cell_str(row, 2),
                    "canonical_source_url": cell_str(row, 3),
                    "canonical_final_url": cell_str(row, 4),
                    "captured_at": cell_str(row, 5),
                    "expires_at": cell_str(row, 6),
                    "screenshot_hash": cell_str(row, 7),
                    "text_hash": cell_str(row, 8),
                    "snapshot_hash": cell_str(row, 9),
                    "browser_version": cell_str(row, 10),
                    "chain_of_custody_audit_ref": cell_str(row, 11),
                    "legal_hold": cell_str(row, 12) == "true",
                    "injection_count": cell_u64(row, 13),
                })
            })
            .collect();
        Some(json!({"items": items, "next_cursor": null, "measurement_status": "measured"}))
    }
}

/// `None` for a request that isn't JSON: the queue must not hide it.
fn queue_item(row: &[Option<String>]) -> Option<Value> {
    let key = cell_str(row, 0);
    let park: Value = serde_json::from_str(cell_str(row, 1)).ok()?;
    let updated_at = cell_str(row, 2);
    let text = |path: &str| park.pointer(path).and_then(Value::as_str).unwrap_or("");
    let approval_id =
        non_empty_or(text("/approval_id"), key.trim_start_matches("hil_park:")).to_string();
    let expires_at = opt_non_empty(text("/approval_context/expires_at"));
    // A safeguard is a sentence or an object with one, depending on who made the request.
    let summary = |name: &str| match park["action"].get(name) {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Object(map)) => {
            map.get("summary").and_then(Value::as_str).unwrap_or("").to_string()
        }
        _ => String::new(),
    };
    Some(json!({
        "key": key,
        "approval_id": approval_id,
        "event_id": approval_id,
        // Two requests may carry the same key, and this list needs a unique one.
        "idempotency_key": key,
        "request_idempotency_key": text("/idempotency_key"),
        "status": non_empty_or(text("/status"), "pending"),
        "action_kind": text("/action_type"),
        "action_type": text("/action_type"),
        "rule_id": text("/rule_id"),
        "category": text("/category"),
        "severity": text("/severity"),
        "reason": non_empty_or(text("/approval_context/reason"), text("/approval_context/title")),
        "mode": normalize_mode(text("/action/mode")),
        "target_resource_ref": text("/action/target_resource_ref"),
        "correlation_id": opt_non_empty(text("/correlation_id")),
        "submitter_oid": text("/submitter_oid"),
        "requested_at": cell_rfc3339(&[Some(text("/parked_at").to_string())], 0, updated_at),
        "ttl_expires_at": expires_at,
        "rollback_ref": text("/action/rollback_ref"),
        "stop_condition": summary("stop_condition"),
        "blast_radius_summary": summary("blast_radius"),
        "approval_context": park["approval_context"],
        "updated_at": updated_at,
    }))
}

fn activity_item(row: &[Option<String>]) -> Value {
    let publisher = cell_str(row, 3);
    let topic = cell_str(row, 2);
    let state = cell_str(row, 5);
    json!({
        "type": "agent.event",
        "seq": cell_i64(row, 0),
        "event_id": cell_str(row, 1),
        "topic": topic,
        "event_type": topic,
        "publisher": publisher,
        "actor": publisher,
        "canonical_agent": publisher,
        "attributed": true,
        "correlation_id": cell_str(row, 4),
        "state": opt_non_empty(state),
        "action_kind": non_empty_or(cell_str(row, 6), topic),
        "outcome": non_empty_or(state, "recorded"),
        "mode": opt_non_empty(cell_str(row, 7)),
        "severity": opt_non_empty(cell_str(row, 8)),
        "rule_id": opt_non_empty(cell_str(row, 9)),
        "target_resource_ref": opt_non_empty(cell_str(row, 10)),
        "created_at": cell_str(row, 11),
        "created_at_ms": cell_i64(row, 12),
        "source": "agent_event",
    })
}
