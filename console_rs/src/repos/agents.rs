//! Domain 3 (`agents`, 6 panels) PostgreSQL repository.
//! Queries `audit_log`, `state_kv` projections (`stewardship.coverage`,
//! `capabilities`, `workflow.action-type-list`), and `workflow_definition`
//! with `pg_quote_literal` parameter escaping and honest `not-measured` fallbacks.

use crate::db::{cell_i64, cell_str, clamp_limit, DbHandle};
use fdai_adapter_postgres::pg_quote_literal;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

const PANTHEON_NAMES: [&str; 15] = [
    "Odin",
    "Thor",
    "Forseti",
    "Huginn",
    "Heimdall",
    "Vidar",
    "Var",
    "Bragi",
    "Saga",
    "Mimir",
    "Muninn",
    "Norns",
    "Njord",
    "Freyr",
    "Loki",
];

/// Map a runtime `audit_log` `(actor, action_kind)` pair onto its owning
/// canonical 15-agent Pantheon member when deterministic attribution exists.
#[must_use]
pub fn attribute_pantheon_agent(actor: &str, action_kind: &str) -> Option<&'static str> {
    let trimmed_actor = actor.trim();
    if let Some(direct) = PANTHEON_NAMES
        .iter()
        .copied()
        .find(|name| name.eq_ignore_ascii_case(trimmed_actor))
    {
        return Some(direct);
    }

    let actor_low = trimmed_actor.to_ascii_lowercase();
    let kind_low = action_kind.trim().to_ascii_lowercase();

    match actor_low.as_str() {
        "fdai.core.control_loop" => Some("Forseti"),
        "fdai.measurement" | "fdai.delivery.observation_campaign" => Some("Heimdall"),
        "fdai.core.rca" => Some("Norns"),
        "fdai.core.hil_resume" | "fdai.core.hil_resume.load_control" => Some("Var"),
        "handover-readiness-observer" | "runtime.startup" => Some("Odin"),
        "fdai.system" => {
            if kind_low.starts_with("mimir.") {
                Some("Mimir")
            } else if kind_low.starts_with("decision-evidence.") {
                Some("Muninn")
            } else if kind_low.starts_with("observer.") {
                Some("Huginn")
            } else {
                Some("Odin")
            }
        }
        _ => None,
    }
}

/// Build a safe SQL predicate matching direct and attributed `audit_log` rows
/// for one canonical Pantheon agent using `pg_quote_literal`.
#[must_use]
pub fn build_agent_where_clause(agent_name: &str) -> String {
    let q_direct = pg_quote_literal(agent_name);
    match agent_name {
        "Forseti" => format!(
            "(lower(actor) = lower({q_direct}) OR actor = {})",
            pg_quote_literal("fdai.core.control_loop")
        ),
        "Heimdall" => format!(
            "(lower(actor) = lower({q_direct}) OR actor IN ({}, {}))",
            pg_quote_literal("fdai.measurement"),
            pg_quote_literal("fdai.delivery.observation_campaign")
        ),
        "Norns" => format!(
            "(lower(actor) = lower({q_direct}) OR actor = {})",
            pg_quote_literal("fdai.core.rca")
        ),
        "Var" => format!(
            "(lower(actor) = lower({q_direct}) OR actor IN ({}, {}))",
            pg_quote_literal("fdai.core.hil_resume"),
            pg_quote_literal("fdai.core.hil_resume.load_control")
        ),
        "Mimir" => format!(
            "(lower(actor) = lower({q_direct}) OR (actor = {} AND action_kind LIKE {}))",
            pg_quote_literal("fdai.system"),
            pg_quote_literal("mimir.%")
        ),
        "Muninn" => format!(
            "(lower(actor) = lower({q_direct}) OR (actor = {} AND action_kind LIKE {}))",
            pg_quote_literal("fdai.system"),
            pg_quote_literal("decision-evidence.%")
        ),
        "Huginn" => format!(
            "(lower(actor) = lower({q_direct}) OR (actor = {} AND action_kind LIKE {}))",
            pg_quote_literal("fdai.system"),
            pg_quote_literal("observer.%")
        ),
        "Odin" => format!(
            "(lower(actor) = lower({q_direct}) OR actor IN ({}, {}) OR (actor = {} AND action_kind LIKE {}))",
            pg_quote_literal("handover-readiness-observer"),
            pg_quote_literal("runtime.startup"),
            pg_quote_literal("fdai.system"),
            pg_quote_literal("startup_readiness.%")
        ),
        _ => format!("lower(actor) = lower({q_direct})"),
    }
}

#[derive(Default)]
struct AgentAgg {
    direct_count: i64,
    attributed_count: i64,
    last_seen_at: String,
    last_seen_epoch_ms: i64,
    latest_action_kind: String,
    latest_target_name: String,
    latest_rule_id: String,
    latest_remediation_action: String,
    latest_severity: String,
    modes: BTreeSet<String>,
    top_actions: Vec<(String, i64)>,
}

/// Structured incident/event context extracted honestly from `audit_log.entry`,
/// `state_kv` (`hil_park:%`), and `operator_incident_projection`.
/// Empty fields stay empty/null — never fabricated as "구독 전체" or synthetic scores.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct EventContext {
    pub target_resource_ref: String,
    pub target_resource_name: String,
    pub rule_id: String,
    pub remediation_action: String,
    pub severity: String,
    pub incident_number: String,
    pub incident_state: String,
}

fn first_json_str(val: &Value, paths: &[&[&str]]) -> String {
    for path in paths {
        let mut cur = val;
        let mut found = true;
        for key in *path {
            if let Some(next) = cur.get(*key) {
                cur = next;
            } else {
                found = false;
                break;
            }
        }
        if found {
            if let Some(s) = cur.as_str() {
                let trimmed = s.trim();
                if !trimmed.is_empty() {
                    return trimmed.to_string();
                }
            }
        }
    }
    String::new()
}

/// Extract the human-readable leaf resource name from an Azure ARM ID or ontology ref.
/// Returns an empty string when input is empty (never fabricates a synthetic scope).
#[must_use]
pub fn extract_resource_name(raw_ref: &str) -> String {
    let trimmed = raw_ref.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let tail = trimmed
        .rsplit('/')
        .find(|seg| !seg.trim().is_empty())
        .unwrap_or(trimmed)
        .trim();
    if tail.is_empty() {
        String::new()
    } else {
        tail.to_string()
    }
}

/// Extract event-centric metadata (target resource, rule, remediation action,
/// real severity, incident number) from an `audit_log.entry` JSON object.
#[must_use]
pub fn extract_entry_event_context(entry: &Value) -> EventContext {
    let target_ref = first_json_str(
        entry,
        &[
            &["target_resource_ref"],
            &["action", "target_resource_ref"],
            &["resource_ref"],
            &["resource_id"],
            &["subject_ref"],
            &["target"],
        ],
    );
    let explicit_name = first_json_str(entry, &[&["resource_name"], &["target_name"]]);
    let target_name = if !explicit_name.is_empty() {
        explicit_name
    } else {
        extract_resource_name(&target_ref)
    };
    let rule_id = first_json_str(
        entry,
        &[
            &["rule_id"],
            &["rule_ref"],
            &["policy_id"],
            &["verdict", "rule_id"],
        ],
    );
    let remediation_action = first_json_str(
        entry,
        &[
            &["remediation_action"],
            &["action_type"],
            &["action", "action_type"],
            &["action", "kind"],
            &["proposed_action"],
        ],
    );
    let severity = first_json_str(
        entry,
        &[
            &["severity"],
            &["projected_severity"],
            &["risk_class"],
            &["verdict", "severity"],
        ],
    );
    let incident_number = first_json_str(
        entry,
        &[
            &["canonical_incident_number"],
            &["incident_number"],
            &["incident_id"],
        ],
    );
    let incident_state = first_json_str(entry, &[&["projected_state"], &["incident_state"]]);
    EventContext {
        target_resource_ref: target_ref,
        target_resource_name: target_name,
        rule_id,
        remediation_action,
        severity,
        incident_number,
        incident_state,
    }
}

/// Fill empty fields in `base` from an enrichment overlay without overwriting
/// values explicitly recorded in the primary `audit_log.entry`.
pub fn merge_event_context(base: &mut EventContext, overlay: &EventContext) {
    if base.target_resource_ref.is_empty() && !overlay.target_resource_ref.is_empty() {
        base.target_resource_ref = overlay.target_resource_ref.clone();
    }
    if base.target_resource_name.is_empty() && !overlay.target_resource_name.is_empty() {
        base.target_resource_name = overlay.target_resource_name.clone();
    }
    if base.rule_id.is_empty() && !overlay.rule_id.is_empty() {
        base.rule_id = overlay.rule_id.clone();
    }
    if base.remediation_action.is_empty() && !overlay.remediation_action.is_empty() {
        base.remediation_action = overlay.remediation_action.clone();
    }
    if base.severity.is_empty() && !overlay.severity.is_empty() {
        base.severity = overlay.severity.clone();
    }
    if base.incident_number.is_empty() && !overlay.incident_number.is_empty() {
        base.incident_number = overlay.incident_number.clone();
    }
    if base.incident_state.is_empty() && !overlay.incident_state.is_empty() {
        base.incident_state = overlay.incident_state.clone();
    }
}

fn opt_nonempty(s: &str) -> Value {
    if s.trim().is_empty() {
        Value::Null
    } else {
        json!(s.trim())
    }
}

fn is_sensitive_entry_key(key: &str) -> bool {
    let k = key.to_ascii_lowercase();
    k.contains("secret")
        || k.contains("token")
        || k.contains("password")
        || k.contains("passwd")
        || k.contains("credential")
        || k.contains("authorization")
        || k.contains("cookie")
        || k.contains("private_key")
        || k.contains("connection_string")
        || k.contains("dsn")
}

fn format_compact_json_val(v: &Value) -> String {
    let raw = match v {
        Value::Null => return String::new(),
        Value::String(s) => s.trim().to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::Array(arr) => {
            if arr.is_empty() {
                return String::new();
            }
            let parts: Vec<String> = arr
                .iter()
                .take(6)
                .map(|x| match x {
                    Value::String(s) => s.trim().to_string(),
                    Value::Number(n) => n.to_string(),
                    Value::Bool(b) => b.to_string(),
                    _ => serde_json::to_string(x).unwrap_or_default(),
                })
                .filter(|s| !s.is_empty())
                .collect();
            let mut joined = parts.join(", ");
            if arr.len() > 6 {
                joined.push_str(&format!(" (+{})", arr.len() - 6));
            }
            joined
        }
        Value::Object(_) => serde_json::to_string(v).unwrap_or_default(),
    };
    if raw.chars().count() > 220 {
        let truncated: String = raw.chars().take(217).collect();
        format!("{truncated}...")
    } else {
        raw
    }
}

fn extract_kv_pairs(obj: Option<&Value>, max_items: usize, skip_keys: &[&str]) -> Vec<Value> {
    let Some(map) = obj.and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (k, v) in map {
        if out.len() >= max_items {
            break;
        }
        if is_sensitive_entry_key(k) || skip_keys.iter().any(|s| s.eq_ignore_ascii_case(k)) {
            continue;
        }
        let val_str = format_compact_json_val(v);
        if val_str.is_empty() {
            continue;
        }
        out.push(json!([k, val_str]));
    }
    out
}

fn first_json_i64(val: &Value, keys: &[&str]) -> Option<i64> {
    let map = val.as_object()?;
    for key in keys {
        if let Some(v) = map.get(*key) {
            if let Some(n) = v.as_i64() {
                return Some(n);
            }
            if let Some(f) = v.as_f64() {
                if f.is_finite() && f >= 0.0 {
                    return Some(f.round() as i64);
                }
            }
        }
    }
    None
}

fn extract_conversation_turns(entry: &Value) -> Vec<Value> {
    let arr = entry
        .get("conversation")
        .or_else(|| entry.get("messages"))
        .or_else(|| entry.get("turns"))
        .and_then(Value::as_array);
    let Some(items) = arr else {
        return Vec::new();
    };
    items
        .iter()
        .take(8)
        .filter_map(|item| {
            let obj = item.as_object()?;
            let text = obj
                .get("text")
                .or_else(|| obj.get("message"))
                .or_else(|| obj.get("content"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())?;
            let from = obj
                .get("from")
                .or_else(|| obj.get("sender"))
                .or_else(|| obj.get("agent"))
                .and_then(Value::as_str)
                .unwrap_or("System");
            let to = obj
                .get("to")
                .or_else(|| obj.get("recipient"))
                .and_then(Value::as_str)
                .unwrap_or("EventBus");
            Some(json!({ "from": from, "to": to, "text": text }))
        })
        .collect()
}

async fn fetch_correlation_enrichment_for(
    db: &DbHandle,
    corr_ids: &BTreeSet<String>,
) -> BTreeMap<String, EventContext> {
    let mut by_corr: BTreeMap<String, EventContext> = BTreeMap::new();
    if corr_ids.is_empty() {
        return by_corr;
    }

    let in_list = corr_ids
        .iter()
        .take(40)
        .map(|cid| pg_quote_literal(cid))
        .collect::<Vec<_>>()
        .join(", ");

    let hil_sql = "SELECT value::text FROM state_kv WHERE key LIKE 'hil_park:%' \
                   ORDER BY updated_at DESC LIMIT 40";
    let inc_sql = format!(
        "SELECT COALESCE(correlation_id, ''), \
         COALESCE(canonical_incident_number, canonical_incident_id, ''), \
         COALESCE(projected_severity, ''), \
         COALESCE(projected_state, '') \
         FROM operator_incident_projection \
         WHERE correlation_id IN ({in_list}) \
         ORDER BY last_seq DESC LIMIT 40"
    );

    let (hil_opt, inc_opt) = tokio::join!(
        db.query_single_readonly(hil_sql),
        db.query_single_readonly(&inc_sql),
    );

    if let Ok(hil_res) = hil_opt {
        for row in &hil_res.rows {
            let raw = cell_str(row, 0);
            if let Ok(parsed) = serde_json::from_str::<Value>(&raw) {
                let cid = first_json_str(&parsed, &[&["correlation_id"]]);
                if cid.is_empty() || !corr_ids.contains(&cid) {
                    continue;
                }
                let ctx = extract_entry_event_context(&parsed);
                let slot = by_corr.entry(cid).or_default();
                merge_event_context(slot, &ctx);
            }
        }
    }

    if let Ok(inc_res) = inc_opt {
        for row in &inc_res.rows {
            let cid = cell_str(row, 0);
            if cid.is_empty() {
                continue;
            }
            let overlay = EventContext {
                incident_number: cell_str(row, 1),
                severity: cell_str(row, 2),
                incident_state: cell_str(row, 3),
                ..EventContext::default()
            };
            let slot = by_corr.entry(cid).or_default();
            merge_event_context(slot, &overlay);
        }
    }

    by_corr
}

fn classify_agent_status(direct_count: i64, total_count: i64) -> &'static str {
    if total_count <= 0 {
        "idle"
    } else if direct_count > 0 || total_count >= 25 {
        "working"
    } else {
        "watching"
    }
}

fn activity_label_7d(total_count: i64) -> String {
    if total_count <= 0 {
        String::from("최근 7일 활동 0건 · 대기")
    } else {
        format!("최근 7일 활동 {total_count}건")
    }
}

pub async fn fetch_actor_summary(db: &DbHandle) -> Value {
    let totals_sql = "SELECT count(*), \
                      count(*) FILTER (WHERE mode = 'shadow'), \
                      count(*) FILTER (WHERE mode = 'enforce'), \
                      COALESCE(max(seq), 0), \
                      COALESCE(max(to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')), ''), \
                      count(*) FILTER (WHERE created_at >= now() - interval '7 days'), \
                      COALESCE(min(to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')), '') \
                      FROM audit_log";
    let actors_sql = "SELECT actor, action_kind, count(*), \
                      COALESCE(max(to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')), ''), \
                      COALESCE(string_agg(DISTINCT mode, ','), ''), \
                      COALESCE((EXTRACT(EPOCH FROM max(created_at)) * 1000)::bigint, 0) \
                      FROM audit_log \
                      GROUP BY actor, action_kind \
                      ORDER BY count(*) DESC \
                      LIMIT 80";

    let latest_events_sql = "SELECT COALESCE(correlation_id, ''), actor, action_kind, \
                             COALESCE(entry::text, '{}') \
                             FROM audit_log \
                             ORDER BY seq DESC LIMIT 40";

    let (totals_q, actors_q, latest_q) = tokio::join!(
        db.query_single_readonly(totals_sql),
        db.query_single_readonly(actors_sql),
        db.query_single_readonly(latest_events_sql),
    );
    let (Ok(totals_res), Ok(actors_res)) = (totals_q, actors_q) else {
        return db.not_measured("agents", "/api/v4/agents/summary", "postgres_unreachable");
    };

    let tr = totals_res.rows.first().map(Vec::as_slice).unwrap_or(&[]);
    let total_events = cell_i64(tr, 0).unwrap_or(0);
    let shadow_events = cell_i64(tr, 1).unwrap_or(0);
    let enforce_events = cell_i64(tr, 2).unwrap_or(0);
    let latest_seq = cell_i64(tr, 3).unwrap_or(0);
    let latest_audit_at = cell_str(tr, 4);
    let audit_7d_total = cell_i64(tr, 5).unwrap_or(0);
    let earliest_audit_at = cell_str(tr, 6);

    let mut pantheon_map: BTreeMap<&'static str, AgentAgg> = BTreeMap::new();
    for name in PANTHEON_NAMES {
        pantheon_map.insert(name, AgentAgg::default());
    }

    let mut raw_actor_totals: BTreeMap<String, (i64, String, BTreeSet<String>)> = BTreeMap::new();

    for row in &actors_res.rows {
        let actor = cell_str(row, 0);
        let action_kind = cell_str(row, 1);
        let count = cell_i64(row, 2).unwrap_or(0);
        let last_seen = cell_str(row, 3);
        let modes_csv = cell_str(row, 4);
        let last_seen_ms = cell_i64(row, 5).unwrap_or(0);

        let raw_entry = raw_actor_totals.entry(actor.clone()).or_insert_with(|| {
            (0_i64, String::new(), BTreeSet::new())
        });
        raw_entry.0 = raw_entry.0.saturating_add(count);
        if last_seen > raw_entry.1 {
            raw_entry.1 = last_seen.clone();
        }
        for m in modes_csv.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            raw_entry.2.insert(m.to_string());
        }

        if let Some(canon) = attribute_pantheon_agent(&actor, &action_kind) {
            if let Some(agg) = pantheon_map.get_mut(canon) {
                if actor.eq_ignore_ascii_case(canon) {
                    agg.direct_count = agg.direct_count.saturating_add(count);
                } else {
                    agg.attributed_count = agg.attributed_count.saturating_add(count);
                }
                if last_seen > agg.last_seen_at {
                    agg.last_seen_at = last_seen.clone();
                    agg.last_seen_epoch_ms = last_seen_ms;
                    agg.latest_action_kind = action_kind.clone();
                } else if last_seen_ms > agg.last_seen_epoch_ms {
                    agg.last_seen_epoch_ms = last_seen_ms;
                }
                for m in modes_csv.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    agg.modes.insert(m.to_string());
                }
                if agg.top_actions.len() < 6 {
                    agg.top_actions.push((action_kind, count));
                }
            }
        }
    }

    let mut actors: Vec<Value> = raw_actor_totals
        .into_iter()
        .map(|(actor, (cnt, last_seen, modes))| {
            let modes_vec: Vec<String> = modes.into_iter().collect();
            json!({
                "actor": actor,
                "event_count": cnt,
                "last_seen_at": last_seen,
                "modes": modes_vec
            })
        })
        .collect();
    actors.sort_by(|a, b| {
        let ca = a["event_count"].as_i64().unwrap_or(0);
        let cb = b["event_count"].as_i64().unwrap_or(0);
        cb.cmp(&ca)
    });

    if let Ok(latest_res) = latest_q {
        let cids: BTreeSet<String> = latest_res
            .rows
            .iter()
            .map(|r| cell_str(r, 0))
            .filter(|cid| !cid.is_empty())
            .collect();
        let corr_enrichment = fetch_correlation_enrichment_for(db, &cids).await;
        for row in &latest_res.rows {
            let cid = cell_str(row, 0);
            let actor = cell_str(row, 1);
            let action_kind = cell_str(row, 2);
            let entry_raw = cell_str(row, 3);
            if let Some(canon) = attribute_pantheon_agent(&actor, &action_kind) {
                if let Some(agg) = pantheon_map.get_mut(canon) {
                    if !agg.latest_target_name.is_empty()
                        && !agg.latest_rule_id.is_empty()
                        && !agg.latest_remediation_action.is_empty()
                    {
                        continue;
                    }
                    let parsed = serde_json::from_str::<Value>(&entry_raw).unwrap_or(Value::Null);
                    let mut ctx = extract_entry_event_context(&parsed);
                    if !cid.is_empty() {
                        if let Some(overlay) = corr_enrichment.get(&cid) {
                            merge_event_context(&mut ctx, overlay);
                        }
                    }
                    if agg.latest_target_name.is_empty() && !ctx.target_resource_name.is_empty() {
                        agg.latest_target_name = ctx.target_resource_name;
                    }
                    if agg.latest_rule_id.is_empty() && !ctx.rule_id.is_empty() {
                        agg.latest_rule_id = ctx.rule_id;
                    }
                    if agg.latest_remediation_action.is_empty()
                        && !ctx.remediation_action.is_empty()
                    {
                        agg.latest_remediation_action = ctx.remediation_action;
                    }
                    if agg.latest_severity.is_empty() && !ctx.severity.is_empty() {
                        agg.latest_severity = ctx.severity;
                    }
                }
            }
        }
    }

    let mut pantheon_activity = Map::new();
    let mut working_count = 0_usize;
    let mut watching_count = 0_usize;
    let mut idle_count = 0_usize;
    let mut unobserved_count = 0_usize;

    for name in PANTHEON_NAMES {
        if let Some(agg) = pantheon_map.get(name) {
            let total = agg.direct_count.saturating_add(agg.attributed_count);
            let status = classify_agent_status(agg.direct_count, total);
            match status {
                "working" => working_count += 1,
                "watching" => watching_count += 1,
                "idle" => idle_count += 1,
                _ => unobserved_count += 1,
            }
            let modes_vec: Vec<String> = agg.modes.iter().cloned().collect();
            let top_actions: Vec<Value> = agg
                .top_actions
                .iter()
                .map(|(k, c)| json!({ "action_kind": k, "count": c }))
                .collect();
            pantheon_activity.insert(
                name.to_string(),
                json!({
                    "agent": name,
                    "observed": true,
                    "active_7d": total > 0,
                    "status": status,
                    "activity_label": activity_label_7d(total),
                    "event_count": total,
                    "direct_event_count": agg.direct_count,
                    "attributed_event_count": agg.attributed_count,
                    "last_seen_at": if agg.last_seen_at.is_empty() { Value::Null } else { json!(agg.last_seen_at) },
                    "last_seen_epoch_ms": if agg.last_seen_epoch_ms > 0 { json!(agg.last_seen_epoch_ms) } else { Value::Null },
                    "latest_action_kind": if agg.latest_action_kind.is_empty() { Value::Null } else { json!(agg.latest_action_kind) },
                    "latest_target_name": opt_nonempty(&agg.latest_target_name),
                    "latest_rule_id": opt_nonempty(&agg.latest_rule_id),
                    "latest_remediation_action": opt_nonempty(&agg.latest_remediation_action),
                    "latest_severity": opt_nonempty(&agg.latest_severity),
                    "modes": modes_vec,
                    "top_actions": top_actions
                }),
            );
        }
    }

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "window_days": 7,
        "audit_total": total_events,
        "audit_7d_total": audit_7d_total,
        "audit_shadow": shadow_events,
        "audit_enforce": enforce_events,
        "latest_seq": latest_seq,
        "earliest_audit_at": if earliest_audit_at.is_empty() { Value::Null } else { json!(earliest_audit_at) },
        "latest_audit_at": latest_audit_at,
        "status_counts": {
            "working": working_count,
            "watching": watching_count,
            "idle": idle_count,
            "unobserved": unobserved_count
        },
        "pantheon_activity": Value::Object(pantheon_activity),
        "actors": actors
    })
}

pub async fn fetch_agent_detail(
    db: &DbHandle,
    agent_name: &str,
    limit: Option<usize>,
) -> Value {
    let lim = clamp_limit(limit, 20, 100);
    let where_clause = build_agent_where_clause(agent_name);

    let count_sql = format!(
        "SELECT count(*), \
         COALESCE(max(to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')), ''), \
         COALESCE(string_agg(DISTINCT mode, ','), ''), \
         COALESCE((EXTRACT(EPOCH FROM max(created_at)) * 1000)::bigint, 0) \
         FROM audit_log WHERE {where_clause}"
    );
    let list_sql = format!(
        "SELECT seq, COALESCE(correlation_id, ''), actor, action_kind, mode, \
         COALESCE(entry_hash, ''), \
         COALESCE(entry->>'stage', ''), \
         COALESCE(entry->>'reason', ''), \
         COALESCE(entry->>'source', ''), \
         COALESCE(entry->>'tier', ''), \
         to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
         (EXTRACT(EPOCH FROM created_at) * 1000)::bigint, \
         COALESCE(entry::text, '{{}}') \
         FROM audit_log WHERE {where_clause} \
         ORDER BY seq DESC LIMIT {lim}"
    );

    let (cnt_q, list_q) = tokio::join!(
        db.query_single_readonly(&count_sql),
        db.query_single_readonly(&list_sql),
    );
    let (Ok(cnt_res), Ok(list_res)) = (cnt_q, list_q) else {
        return db.not_measured("agents", "/api/v4/agents/pantheon", "postgres_unreachable");
    };
    let detail_cids: BTreeSet<String> = list_res
        .rows
        .iter()
        .map(|r| cell_str(r, 1))
        .filter(|cid| !cid.is_empty())
        .collect();
    let corr_enrichment = fetch_correlation_enrichment_for(db, &detail_cids).await;

    let cr = cnt_res.rows.first().map(Vec::as_slice).unwrap_or(&[]);
    let event_count = cell_i64(cr, 0).unwrap_or(0);
    let last_seen_at = cell_str(cr, 1);
    let modes_csv = cell_str(cr, 2);
    let last_seen_epoch_ms = cell_i64(cr, 3).unwrap_or(0);
    let modes: Vec<String> = modes_csv
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();

    let items: Vec<Value> = list_res
        .rows
        .iter()
        .map(|row| {
            let cid = cell_str(row, 1);
            let entry_raw = cell_str(row, 12);
            let parsed = serde_json::from_str::<Value>(&entry_raw).unwrap_or(Value::Null);
            let mut ctx = extract_entry_event_context(&parsed);
            if !cid.is_empty() {
                if let Some(overlay) = corr_enrichment.get(&cid) {
                    merge_event_context(&mut ctx, overlay);
                }
            }
            json!({
                "seq": cell_i64(row, 0),
                "correlation_id": cid,
                "actor": cell_str(row, 2),
                "canonical_agent": agent_name,
                "action_kind": cell_str(row, 3),
                "mode": cell_str(row, 4),
                "entry_hash": cell_str(row, 5),
                "stage": cell_str(row, 6),
                "reason": cell_str(row, 7),
                "source": cell_str(row, 8),
                "tier": cell_str(row, 9),
                "created_at": cell_str(row, 10),
                "created_at_ms": cell_i64(row, 11),
                "target_resource_name": opt_nonempty(&ctx.target_resource_name),
                "target_resource_ref": opt_nonempty(&ctx.target_resource_ref),
                "rule_id": opt_nonempty(&ctx.rule_id),
                "remediation_action": opt_nonempty(&ctx.remediation_action),
                "severity": opt_nonempty(&ctx.severity),
                "incident_number": opt_nonempty(&ctx.incident_number),
                "incident_state": opt_nonempty(&ctx.incident_state)
            })
        })
        .collect();

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "window_days": 7,
        "agent": agent_name,
        "observed": true,
        "active_7d": event_count > 0,
        "status": classify_agent_status(0, event_count),
        "activity_label": activity_label_7d(event_count),
        "event_count": event_count,
        "last_seen_at": if last_seen_at.is_empty() { Value::Null } else { json!(last_seen_at) },
        "last_seen_epoch_ms": if last_seen_epoch_ms > 0 { json!(last_seen_epoch_ms) } else { Value::Null },
        "modes": modes,
        "items": items
    })
}

pub async fn fetch_handover_stewardship(db: &DbHandle) -> Value {
    let key = pg_quote_literal("operator-projection:operations:stewardship.coverage");
    let kv_sql = format!(
        "SELECT value::text, \
         COALESCE(to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
         FROM state_kv WHERE key = {key} LIMIT 1"
    );
    let obs_sql = format!(
        "SELECT seq, COALESCE(correlation_id, ''), actor, action_kind, mode, \
         COALESCE(entry_hash, ''), \
         to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
         FROM audit_log \
         WHERE action_kind = {} \
         ORDER BY seq DESC LIMIT 5",
        pg_quote_literal("handover.readiness.observed")
    );
    let obs_cnt_sql = format!(
        "SELECT count(*) FROM audit_log WHERE action_kind = {}",
        pg_quote_literal("handover.readiness.observed")
    );

    let Ok(kv_res) = db.query_single_readonly(&kv_sql).await else {
        return db.not_measured("agents", "/api/v4/agents/handover", "postgres_unreachable");
    };
    let Some(first_row) = kv_res.rows.first() else {
        return db.not_measured(
            "agents",
            "/api/v4/agents/handover",
            "stewardship_projection_not_found",
        );
    };
    let raw_json = cell_str(first_row, 0);
    let updated_at = cell_str(first_row, 1);
    let Ok(parsed) = serde_json::from_str::<Value>(&raw_json) else {
        return db.not_measured(
            "agents",
            "/api/v4/agents/handover",
            "stewardship_projection_invalid_json",
        );
    };

    let obs_count = db
        .query_single_readonly(&obs_cnt_sql)
        .await
        .ok()
        .and_then(|r| r.rows.first().and_then(|row| cell_i64(row, 0)))
        .unwrap_or(0);
    let readiness_observations: Vec<Value> = db
        .query_single_readonly(&obs_sql)
        .await
        .map(|res| {
            res.rows
                .iter()
                .map(|row| {
                    json!({
                        "seq": cell_i64(row, 0),
                        "correlation_id": cell_str(row, 1),
                        "actor": cell_str(row, 2),
                        "action_kind": cell_str(row, 3),
                        "mode": cell_str(row, 4),
                        "entry_hash": cell_str(row, 5),
                        "created_at": cell_str(row, 6)
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "projection_key": "operator-projection:operations:stewardship.coverage",
        "updated_at": updated_at,
        "revision": parsed.get("_revision").cloned().unwrap_or(Value::Null),
        "map": parsed.get("map").cloned().unwrap_or(Value::Null),
        "coverage": parsed.get("coverage").cloned().unwrap_or(Value::Null),
        "identity_health": parsed.get("identity_health").cloned().unwrap_or(Value::Null),
        "readiness_observation_count": obs_count,
        "readiness_observations": readiness_observations
    })
}

pub async fn fetch_activity(
    db: &DbHandle,
    agent: Option<&str>,
    correlation_id: Option<&str>,
    limit: Option<usize>,
) -> Value {
    let lim = clamp_limit(limit, 120, 250);
    let mut clauses: Vec<String> = Vec::new();
    if let Some(ag) = agent.map(str::trim).filter(|s| !s.is_empty()) {
        clauses.push(build_agent_where_clause(ag));
    }
    if let Some(cid) = correlation_id.map(str::trim).filter(|s| !s.is_empty()) {
        clauses.push(format!("correlation_id = {}", pg_quote_literal(cid)));
    }
    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };

    let list_sql = format!(
        "SELECT seq, COALESCE(correlation_id, ''), actor, action_kind, mode, \
         COALESCE(entry_hash, ''), \
         COALESCE(entry->>'stage', ''), \
         COALESCE(entry->>'reason', ''), \
         COALESCE(entry->>'source', ''), \
         COALESCE(entry->>'tier', ''), \
         COALESCE(entry->>'t1_outcome', ''), \
         COALESCE(entry->>'resource_id', COALESCE(entry->>'target', '')), \
         to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
         (EXTRACT(EPOCH FROM created_at) * 1000)::bigint, \
         COALESCE(entry::text, '{{}}') \
         FROM audit_log {where_sql} \
         ORDER BY seq DESC LIMIT {lim}"
    );
    let total_sql = format!("SELECT count(*) FROM audit_log {where_sql}");
    let corr_sql = "SELECT correlation_id, count(*), \
                    max(to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')), \
                    max(seq) \
                    FROM audit_log \
                    WHERE correlation_id IS NOT NULL AND correlation_id <> '' \
                    GROUP BY correlation_id \
                    ORDER BY max(seq) DESC \
                    LIMIT 16";
    let heatmap_where = if clauses.is_empty() {
        String::from("WHERE created_at >= now() - interval '7 days'")
    } else {
        format!(
            "WHERE created_at >= now() - interval '7 days' AND {}",
            clauses.join(" AND ")
        )
    };
    let heatmap_sql = format!(
        "SELECT EXTRACT(ISODOW FROM created_at AT TIME ZONE 'UTC')::int AS dow, \
         (EXTRACT(HOUR FROM created_at AT TIME ZONE 'UTC')::int / 2) AS slot, \
         count(*) \
         FROM audit_log \
         {heatmap_where} \
         GROUP BY 1, 2 \
         ORDER BY 1, 2"
    );
    let heatmap_buckets_sql = format!(
        "SELECT to_char(date_trunc('hour', created_at AT TIME ZONE 'UTC'), 'YYYY-MM-DD\"T\"HH24:00:00\"Z\"') AS bucket_utc, \
         count(*) \
         FROM audit_log \
         {heatmap_where} \
         GROUP BY 1 \
         ORDER BY 1 ASC \
         LIMIT 168"
    );

    let (list_q, total_q, corr_q, hm_q, hm_buckets_q) = tokio::join!(
        db.query_single_readonly(&list_sql),
        db.query_single_readonly(&total_sql),
        db.query_single_readonly(corr_sql),
        db.query_single_readonly(&heatmap_sql),
        db.query_single_readonly(&heatmap_buckets_sql),
    );
    let (Ok(list_res), Ok(total_res)) = (list_q, total_q) else {
        return db.not_measured("agents", "/api/v4/agents/activity", "postgres_unreachable");
    };

    let total_matching = total_res
        .rows
        .first()
        .and_then(|r| cell_i64(r, 0))
        .unwrap_or(0);

    let activity_cids: BTreeSet<String> = list_res
        .rows
        .iter()
        .map(|r| cell_str(r, 1))
        .filter(|cid| !cid.is_empty())
        .collect();
    let corr_enrichment = fetch_correlation_enrichment_for(db, &activity_cids).await;

    let mut uncorrelated_count: usize = 0;
    let items: Vec<Value> = list_res
        .rows
        .iter()
        .map(|row| {
            let cid = cell_str(row, 1);
            if cid.is_empty() {
                uncorrelated_count += 1;
            }
            let actor = cell_str(row, 2);
            let action_kind = cell_str(row, 3);
            let attributed_agent = attribute_pantheon_agent(&actor, &action_kind);
            let canonical_agent = attributed_agent.unwrap_or("Odin");
            let entry_raw = cell_str(row, 14);
            let parsed = serde_json::from_str::<Value>(&entry_raw).unwrap_or(Value::Null);
            let mut ctx = extract_entry_event_context(&parsed);
            if !cid.is_empty() {
                if let Some(overlay) = corr_enrichment.get(&cid) {
                    merge_event_context(&mut ctx, overlay);
                }
            }
            let target_col = cell_str(row, 11);
            if ctx.target_resource_name.is_empty() && !target_col.is_empty() {
                ctx.target_resource_name = extract_resource_name(&target_col);
            }
            if ctx.target_resource_ref.is_empty() && !target_col.is_empty() {
                ctx.target_resource_ref = target_col.clone();
            }
            let decision = first_json_str(
                &parsed,
                &[
                    &["decision"],
                    &["verdict", "decision"],
                    &["verdict", "outcome"],
                    &["outcome"],
                    &["t1_outcome"],
                ],
            );
            let summary = first_json_str(
                &parsed,
                &[
                    &["summary"],
                    &["message"],
                    &["rationale"],
                    &["explanation"],
                    &["detail"],
                ],
            );
            let resource_type = first_json_str(
                &parsed,
                &[
                    &["resource_type"],
                    &["target_resource_type"],
                    &["object_type"],
                ],
            );
            let event_type = first_json_str(
                &parsed,
                &[&["event_type"], &["signal_type"], &["trigger_type"]],
            );
            let event_id = first_json_str(&parsed, &[&["event_id"], &["id"]]);
            let duration_ms = first_json_i64(&parsed, &["duration_ms", "latency_ms", "elapsed_ms"]);
            let inputs = extract_kv_pairs(
                parsed.get("inputs").or_else(|| parsed.get("input")),
                10,
                &[],
            );
            let outputs = extract_kv_pairs(
                parsed.get("outputs").or_else(|| parsed.get("output")),
                10,
                &[],
            );
            let conversation = extract_conversation_turns(&parsed);
            let entry_fields = extract_kv_pairs(
                Some(&parsed),
                16,
                &[
                    "inputs",
                    "input",
                    "outputs",
                    "output",
                    "conversation",
                    "messages",
                    "turns",
                    "correlation_id",
                    "entry_hash",
                    "previous_hash",
                ],
            );
            json!({
                "seq": cell_i64(row, 0),
                "correlation_id": cid,
                "actor": actor,
                "canonical_agent": canonical_agent,
                "attributed": attributed_agent.is_some(),
                "action_kind": action_kind,
                "mode": cell_str(row, 4),
                "entry_hash": cell_str(row, 5),
                "stage": cell_str(row, 6),
                "reason": cell_str(row, 7),
                "source": cell_str(row, 8),
                "tier": cell_str(row, 9),
                "outcome": cell_str(row, 10),
                "decision": opt_nonempty(&decision),
                "summary": opt_nonempty(&summary),
                "duration_ms": duration_ms,
                "resource_type": opt_nonempty(&resource_type),
                "event_type": opt_nonempty(&event_type),
                "event_id": opt_nonempty(&event_id),
                "inputs": inputs,
                "outputs": outputs,
                "conversation": conversation,
                "entry_fields": entry_fields,
                "target": target_col,
                "target_resource_name": opt_nonempty(&ctx.target_resource_name),
                "target_resource_ref": opt_nonempty(&ctx.target_resource_ref),
                "rule_id": opt_nonempty(&ctx.rule_id),
                "remediation_action": opt_nonempty(&ctx.remediation_action),
                "severity": opt_nonempty(&ctx.severity),
                "incident_number": opt_nonempty(&ctx.incident_number),
                "incident_state": opt_nonempty(&ctx.incident_state),
                "created_at": cell_str(row, 12),
                "created_at_ms": cell_i64(row, 13)
            })
        })
        .collect();

    let correlations: Vec<Value> = corr_q
        .map(|res| {
            res.rows
                .iter()
                .map(|row| {
                    json!({
                        "correlation_id": cell_str(row, 0),
                        "event_count": cell_i64(row, 1).unwrap_or(0),
                        "last_seen_at": cell_str(row, 2),
                        "latest_seq": cell_i64(row, 3).unwrap_or(0)
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let mut grid: [[i64; 12]; 7] = [[0; 12]; 7];
    if let Ok(hm_res) = hm_q {
        for row in &hm_res.rows {
            let dow = cell_i64(row, 0).unwrap_or(0);
            let slot = cell_i64(row, 1).unwrap_or(-1);
            let cnt = cell_i64(row, 2).unwrap_or(0);
            if (1..=7).contains(&dow) && (0..12).contains(&slot) {
                if let (Ok(di), Ok(si)) = (usize::try_from(dow - 1), usize::try_from(slot)) {
                    grid[di][si] = cnt;
                }
            }
        }
    }
    let heatmap_buckets: Vec<Value> = hm_buckets_q
        .map(|res| {
            res.rows
                .iter()
                .map(|row| {
                    json!({
                        "bucket_utc": cell_str(row, 0),
                        "count": cell_i64(row, 1).unwrap_or(0)
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let mut active_slots = 0_usize;
    for row in &grid {
        for &v in row {
            if v > 0 {
                active_slots += 1;
            }
        }
    }
    let heatmap_rows: Vec<Vec<i64>> = grid.iter().map(|r| r.to_vec()).collect();

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "window_days": 7,
        "total_matching": total_matching,
        "uncorrelated_count": uncorrelated_count,
        "activity_label": activity_label_7d(total_matching),
        "returned": items.len(),
        "items": items,
        "correlations": correlations,
        "heatmap_active_slots": active_slots,
        "heatmap": heatmap_rows,
        "heatmap_buckets": heatmap_buckets
    })
}

pub async fn fetch_skills(db: &DbHandle) -> Value {
    let at_key = pg_quote_literal("operator-projection:workflow:workflow.action-type-list");
    let at_sql = format!(
        "SELECT value::text, \
         COALESCE(to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
         FROM state_kv WHERE key = {at_key} LIMIT 1"
    );
    let wf_sql = "SELECT definition_id, workflow_name, workflow_version, \
                  COALESCE(origin, ''), COALESCE(visibility, ''), COALESCE(lifecycle, ''), \
                  COALESCE(owner_ref, ''), COALESCE(definition_hash, ''), \
                  COALESCE(resolved_action_versions::text, '{}'), \
                  COALESCE(to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
                  FROM workflow_definition \
                  ORDER BY workflow_name ASC \
                  LIMIT 100";

    let (at_q, wf_q) = tokio::join!(
        db.query_single_readonly(&at_sql),
        db.query_single_readonly(wf_sql),
    );
    let (Ok(at_res), Ok(wf_res)) = (at_q, wf_q) else {
        return db.not_measured("agents", "/api/v4/agents/skills", "postgres_unreachable");
    };

    let (action_types, action_types_revision, action_types_updated_at) =
        if let Some(row) = at_res.rows.first() {
            let raw = cell_str(row, 0);
            let updated = cell_str(row, 1);
            match serde_json::from_str::<Value>(&raw) {
                Ok(parsed) => {
                    let list = parsed
                        .get("action_types")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default();
                    let rev = parsed.get("_revision").cloned().unwrap_or(Value::Null);
                    (list, rev, updated)
                }
                Err(_) => (Vec::new(), Value::Null, updated),
            }
        } else {
            (Vec::new(), Value::Null, String::new())
        };

    let workflows: Vec<Value> = wf_res
        .rows
        .iter()
        .map(|row| {
            let resolved_raw = cell_str(row, 8);
            let resolved_actions = serde_json::from_str::<Value>(&resolved_raw)
                .unwrap_or_else(|_| json!({}));
            json!({
                "definition_id": cell_str(row, 0),
                "workflow_name": cell_str(row, 1),
                "workflow_version": cell_str(row, 2),
                "origin": cell_str(row, 3),
                "visibility": cell_str(row, 4),
                "lifecycle": cell_str(row, 5),
                "owner_ref": cell_str(row, 6),
                "definition_hash": cell_str(row, 7),
                "resolved_action_versions": resolved_actions,
                "created_at": cell_str(row, 9),
                "read_only_boundary": true,
                "authority_escalation": "not_applicable"
            })
        })
        .collect();

    if action_types.is_empty() && workflows.is_empty() {
        return db.not_measured("agents", "/api/v4/agents/skills", "skills_catalog_empty");
    }

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "read_only_boundary": true,
        "authority_escalation": "not_applicable",
        "grants_execution_authority": false,
        "workflow_count": workflows.len(),
        "action_type_count": action_types.len(),
        "action_types_revision": action_types_revision,
        "action_types_updated_at": action_types_updated_at,
        "workflows": workflows,
        "action_types": action_types
    })
}

pub async fn fetch_capabilities(db: &DbHandle) -> Value {
    let key = pg_quote_literal("operator-projection:operations:capabilities");
    let sql = format!(
        "SELECT value::text, \
         COALESCE(to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
         FROM state_kv WHERE key = {key} LIMIT 1"
    );

    let Ok(res) = db.query_single_readonly(&sql).await else {
        return db.not_measured("agents", "/api/v4/agents/capabilities", "postgres_unreachable");
    };
    let Some(row) = res.rows.first() else {
        return db.not_measured(
            "agents",
            "/api/v4/agents/capabilities",
            "capabilities_projection_not_found",
        );
    };
    let raw = cell_str(row, 0);
    let updated_at = cell_str(row, 1);
    let Ok(parsed) = serde_json::from_str::<Value>(&raw) else {
        return db.not_measured(
            "agents",
            "/api/v4/agents/capabilities",
            "capabilities_projection_invalid_json",
        );
    };

    let caps = parsed
        .get("capabilities")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut category_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut mutating_count = 0_usize;
    for cap in &caps {
        let cat = cap
            .get("category")
            .and_then(Value::as_str)
            .unwrap_or("other")
            .to_string();
        let entry = category_counts.entry(cat).or_insert(0);
        *entry += 1;
        let side_effect = cap
            .get("side_effect_class")
            .and_then(Value::as_str)
            .unwrap_or("read");
        if side_effect != "read" {
            mutating_count += 1;
        }
    }

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "projection_key": "operator-projection:operations:capabilities",
        "updated_at": updated_at,
        "catalog_source": parsed.get("source").cloned().unwrap_or_else(|| json!("default-capability-catalog")),
        "revision": parsed.get("_revision").cloned().unwrap_or(Value::Null),
        "count": caps.len(),
        "mutating_count": mutating_count,
        "execution_eligibility": false,
        "grants_execution_authority": false,
        "category_counts": category_counts,
        "capabilities": caps
    })
}

pub async fn fetch_stream_snapshot(db: &DbHandle) -> Value {
    let started = Instant::now();
    let summary_sql = "SELECT count(*), COALESCE(max(seq), 0), \
                       COALESCE(max(to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')), '') \
                       FROM audit_log";
    let recent_sql = "SELECT seq, COALESCE(correlation_id, ''), actor, action_kind, mode, \
                      to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                      (EXTRACT(EPOCH FROM created_at) * 1000)::bigint, \
                      COALESCE(entry_hash, ''), \
                      COALESCE(entry->>'stage', ''), \
                      COALESCE(entry->>'reason', ''), \
                      COALESCE(entry->>'source', ''), \
                      COALESCE(entry->>'tier', ''), \
                      COALESCE(entry->>'t1_outcome', ''), \
                      COALESCE(entry->>'resource_id', COALESCE(entry->>'target', '')), \
                      COALESCE(entry::text, '{}') \
                      FROM audit_log ORDER BY seq DESC LIMIT 16";

    let (sum_q, rec_q) = tokio::join!(
        db.query_single_readonly(summary_sql),
        db.query_single_readonly(recent_sql),
    );
    let (Ok(sum_res), Ok(rec_res)) = (sum_q, rec_q) else {
        return db.not_measured("agents", "/api/v4/agents/stream", "postgres_unreachable");
    };
    let stream_cids: BTreeSet<String> = rec_res
        .rows
        .iter()
        .map(|r| cell_str(r, 1))
        .filter(|cid| !cid.is_empty())
        .collect();
    let corr_enrichment = fetch_correlation_enrichment_for(db, &stream_cids).await;
    let db_latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

    let sr = sum_res.rows.first().map(Vec::as_slice).unwrap_or(&[]);
    let total_events = cell_i64(sr, 0).unwrap_or(0);
    let latest_seq = cell_i64(sr, 1).unwrap_or(0);
    let latest_audit_at = cell_str(sr, 2);

    let mut active_agents: BTreeSet<&'static str> = BTreeSet::new();
    let recent: Vec<Value> = rec_res
        .rows
        .iter()
        .map(|row| {
            let cid = cell_str(row, 1);
            let actor = cell_str(row, 2);
            let action_kind = cell_str(row, 3);
            let attributed_agent = attribute_pantheon_agent(&actor, &action_kind);
            let canonical_agent = attributed_agent.unwrap_or("Odin");
            active_agents.insert(canonical_agent);
            let entry_raw = cell_str(row, 14);
            let parsed = serde_json::from_str::<Value>(&entry_raw).unwrap_or(Value::Null);
            let mut ctx = extract_entry_event_context(&parsed);
            if !cid.is_empty() {
                if let Some(overlay) = corr_enrichment.get(&cid) {
                    merge_event_context(&mut ctx, overlay);
                }
            }
            let target_col = cell_str(row, 13);
            if ctx.target_resource_name.is_empty() && !target_col.is_empty() {
                ctx.target_resource_name = extract_resource_name(&target_col);
            }
            if ctx.target_resource_ref.is_empty() && !target_col.is_empty() {
                ctx.target_resource_ref = target_col.clone();
            }
            json!({
                "seq": cell_i64(row, 0),
                "correlation_id": cid,
                "actor": actor,
                "canonical_agent": canonical_agent,
                "attributed": attributed_agent.is_some(),
                "action_kind": action_kind,
                "mode": cell_str(row, 4),
                "created_at": cell_str(row, 5),
                "created_at_ms": cell_i64(row, 6),
                "entry_hash": cell_str(row, 7),
                "stage": cell_str(row, 8),
                "reason": cell_str(row, 9),
                "source": cell_str(row, 10),
                "tier": cell_str(row, 11),
                "outcome": cell_str(row, 12),
                "target": target_col,
                "target_resource_name": opt_nonempty(&ctx.target_resource_name),
                "target_resource_ref": opt_nonempty(&ctx.target_resource_ref),
                "rule_id": opt_nonempty(&ctx.rule_id),
                "remediation_action": opt_nonempty(&ctx.remediation_action),
                "severity": opt_nonempty(&ctx.severity),
                "incident_number": opt_nonempty(&ctx.incident_number),
                "incident_state": opt_nonempty(&ctx.incident_state)
            })
        })
        .collect();

    let active_list: Vec<&str> = active_agents.into_iter().collect();

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "db_latency_ms": db_latency_ms,
        "audit_total": total_events,
        "latest_seq": latest_seq,
        "latest_audit_at": latest_audit_at,
        "active_agents_recent": active_list,
        "recent": recent
    })
}

