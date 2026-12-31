// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part1_now_epoch_ms` split from `agents`.

#[allow(unused_imports)]
use super::*;

pub(super) const RECENT_ACTIVE_WINDOW_MS: i64 = 24 * 3600 * 1000;
pub(super) const WORKING_WINDOW_MS: i64 = 3600 * 1000;
pub(super) const WINDOW_7D_MS: i64 = 7 * 24 * 3600 * 1000;

pub(super) fn now_epoch_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

pub(super) const PANTHEON_NAMES: [&str; 15] = [
    "Odin", "Thor", "Forseti", "Huginn", "Heimdall", "Vidar", "Var", "Bragi", "Saga", "Mimir",
    "Muninn", "Norns", "Njord", "Freyr", "Loki",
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

    // Match canonical `fdai.pantheon.<slug>` and `fdai.pantheon.<slug>.*` runtime actors
    if let Some(rest) = actor_low.strip_prefix("fdai.pantheon.") {
        let slug = rest.split('.').next().unwrap_or("");
        if let Some(direct) = PANTHEON_NAMES
            .iter()
            .copied()
            .find(|name| name.eq_ignore_ascii_case(slug))
        {
            return Some(direct);
        }
    }

    if actor_low == "fdai.delivery.observation_campaign"
        || actor_low.starts_with("fdai.delivery.observation_campaign:")
    {
        let suffix = actor_low
            .strip_prefix("fdai.delivery.observation_campaign:")
            .unwrap_or("");
        return Some(match suffix {
            "inventory" | "activity-log" => "Huginn",
            "rules" => "Forseti",
            "cost" => "Njord",
            "recovery" => "Vidar",
            _ if kind_low.contains("inventory") || kind_low.contains("activity-log") => "Huginn",
            _ if kind_low.contains("rules") => "Forseti",
            _ if kind_low.contains("cost") => "Njord",
            _ if kind_low.contains("recovery") => "Vidar",
            _ => "Heimdall",
        });
    }

    match actor_low.as_str() {
        "fdai.core.control_loop" => Some("Forseti"),
        "fdai.measurement" => Some("Heimdall"),
        "fdai.delivery.azure_log_observer" => {
            if kind_low.starts_with("azure.monitor.")
                || kind_low.starts_with("azure.log_analytics.")
                || kind_low.contains("resourcehealth")
            {
                Some("Heimdall")
            } else {
                Some("Huginn")
            }
        }
        "fdai.delivery.rule_evaluator" => Some("Mimir"),
        "fdai.delivery.azure_inventory_observer"
        | "fdai.delivery.inventory_delta"
        | "fdai-live-cve-sync"
        | "fdai-cve-sync-worker" => Some("Huginn"),
        "fdai.delivery.ontology_projection" | "fdai.ontology.writer" => Some("Muninn"),
        "fdai.core.rca" => Some("Norns"),
        "fdai.core.hil_resume" | "fdai.core.hil_resume.load_control" => Some("Var"),
        "console-chat" => Some("Bragi"),
        "handover-readiness-observer" | "runtime.startup" => Some("Odin"),
        "fdai-model-provision-executor" => Some("Thor"),
        "fdai-aks-observer-provision-executor" => {
            if kind_low.contains("image.verify") || kind_low.contains("security") {
                Some("Vidar")
            } else {
                Some("Thor")
            }
        }
        "local-console-operator" => {
            if kind_low.starts_with("hil.") {
                Some("Var")
            } else if kind_low.contains("plan.") {
                Some("Odin")
            } else {
                Some("Saga")
            }
        }
        "console-v1-operator" => {
            if kind_low.starts_with("hil.") {
                Some("Var")
            } else {
                Some("Saga")
            }
        }
        "fdai.system" => {
            if kind_low.starts_with("mimir.") {
                Some("Mimir")
            } else if kind_low.starts_with("decision-evidence.") {
                Some("Muninn")
            } else if kind_low.starts_with("observer.") {
                Some("Huginn")
            } else {
                None
            }
        }
        _ => {
            if kind_low.starts_with("hil.") {
                Some("Var")
            } else if kind_low.starts_with("aks_observer.image.verify") {
                Some("Vidar")
            } else if kind_low.starts_with("aks_observer.bundle.")
                || kind_low.starts_with("aks_observer.job.")
            {
                Some("Thor")
            } else if kind_low.starts_with("aks_observer.plan.") {
                Some("Odin")
            } else if kind_low.starts_with("azure.monitor.")
                || kind_low.starts_with("azure.log_analytics.")
            {
                Some("Heimdall")
            } else if kind_low.starts_with("fdai.rule_evaluator.") {
                Some("Mimir")
            } else if kind_low.starts_with("azure.resource_graph.")
                || kind_low.starts_with("inventory.")
            {
                Some("Huginn")
            } else if kind_low.starts_with("ontology.finding.") {
                Some("Forseti")
            } else if kind_low.starts_with("ontology.") {
                Some("Muninn")
            } else if kind_low.starts_with("settings.") {
                Some("Saga")
            } else {
                None
            }
        }
    }
}

/// Build a safe SQL predicate matching direct and attributed `audit_log` rows
/// for one canonical Pantheon agent using `pg_quote_literal`.
#[must_use]
pub fn build_agent_where_clause(agent_name: &str) -> String {
    let q_direct = pg_quote_literal(agent_name);
    let pantheon_exact = pg_quote_literal(&format!(
        "fdai.pantheon.{}",
        agent_name.to_ascii_lowercase()
    ));
    let pantheon_prefix = pg_quote_literal(&format!(
        "fdai.pantheon.{}.%",
        agent_name.to_ascii_lowercase()
    ));
    let base = format!(
        "lower(actor) = lower({q_direct}) OR lower(actor) = {pantheon_exact} OR lower(actor) LIKE {pantheon_prefix}"
    );
    match agent_name {
        "Forseti" => format!(
            "({base} OR actor IN ({}, {}))",
            pg_quote_literal("fdai.core.control_loop"),
            pg_quote_literal("fdai.delivery.observation_campaign:rules")
        ),
        "Heimdall" => format!(
            "({base} OR actor IN ({}, {}) OR (actor LIKE {} AND actor NOT IN ({}, {}, {}, {}, {})))",
            pg_quote_literal("fdai.measurement"),
            pg_quote_literal("fdai.delivery.observation_campaign"),
            pg_quote_literal("fdai.delivery.observation_campaign:%"),
            pg_quote_literal("fdai.delivery.observation_campaign:inventory"),
            pg_quote_literal("fdai.delivery.observation_campaign:activity-log"),
            pg_quote_literal("fdai.delivery.observation_campaign:rules"),
            pg_quote_literal("fdai.delivery.observation_campaign:cost"),
            pg_quote_literal("fdai.delivery.observation_campaign:recovery")
        ),
        "Norns" => format!(
            "({base} OR actor = {})",
            pg_quote_literal("fdai.core.rca")
        ),
        "Var" => format!(
            "({base} OR actor IN ({}, {}))",
            pg_quote_literal("fdai.core.hil_resume"),
            pg_quote_literal("fdai.core.hil_resume.load_control")
        ),
        "Mimir" => format!(
            "({base} OR actor = {} OR (actor = {} AND action_kind LIKE {}))",
            pg_quote_literal("fdai.delivery.rule_evaluator"),
            pg_quote_literal("fdai.system"),
            pg_quote_literal("mimir.%")
        ),
        "Muninn" => format!(
            "({base} OR (actor = {} AND action_kind LIKE {}))",
            pg_quote_literal("fdai.system"),
            pg_quote_literal("decision-evidence.%")
        ),
        "Huginn" => format!(
            "({base} OR actor IN ({}, {}, {}, {}, {}, {}) OR (actor = {} AND action_kind LIKE {}))",
            pg_quote_literal("fdai.delivery.observation_campaign:inventory"),
            pg_quote_literal("fdai.delivery.observation_campaign:activity-log"),
            pg_quote_literal("fdai.delivery.azure_inventory_observer"),
            pg_quote_literal("fdai.delivery.inventory_delta"),
            pg_quote_literal("fdai-live-cve-sync"),
            pg_quote_literal("fdai-cve-sync-worker"),
            pg_quote_literal("fdai.system"),
            pg_quote_literal("observer.%")
        ),
        "Bragi" => format!(
            "({base} OR actor = {})",
            pg_quote_literal("console-chat")
        ),
        "Thor" => format!(
            "({base} OR actor IN ({}, {}))",
            pg_quote_literal("fdai-model-provision-executor"),
            pg_quote_literal("fdai-aks-observer-provision-executor")
        ),
        "Njord" => format!(
            "({base} OR actor = {})",
            pg_quote_literal("fdai.delivery.observation_campaign:cost")
        ),
        "Vidar" => format!(
            "({base} OR actor = {})",
            pg_quote_literal("fdai.delivery.observation_campaign:recovery")
        ),
        "Odin" => format!(
            "({base} OR actor IN ({}, {}) OR (actor = {} AND action_kind LIKE {}))",
            pg_quote_literal("handover-readiness-observer"),
            pg_quote_literal("runtime.startup"),
            pg_quote_literal("fdai.system"),
            pg_quote_literal("startup_readiness.%")
        ),
        _ => format!("({base})"),
    }
}

#[derive(Default)]
pub(super) struct AgentAgg {
    pub(super) direct_count: i64,
    pub(super) attributed_count: i64,
    pub(super) count_7d: i64,
    pub(super) last_seen_at: String,
    pub(super) last_seen_epoch_ms: i64,
    pub(super) latest_action_kind: String,
    pub(super) latest_target_name: String,
    pub(super) latest_rule_id: String,
    pub(super) latest_remediation_action: String,
    pub(super) latest_severity: String,
    pub(super) modes: BTreeSet<String>,
    pub(super) top_actions: Vec<(String, i64)>,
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

pub(super) fn first_json_str(val: &Value, paths: &[&[&str]]) -> String {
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

pub(super) fn opt_nonempty(s: &str) -> Value {
    if s.trim().is_empty() {
        Value::Null
    } else {
        json!(s.trim())
    }
}

pub(super) fn is_sensitive_entry_key(key: &str) -> bool {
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

pub(super) fn format_compact_json_val(v: &Value) -> String {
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

pub(super) fn extract_kv_pairs(
    obj: Option<&Value>,
    max_items: usize,
    skip_keys: &[&str],
) -> Vec<Value> {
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

pub(super) fn first_json_i64(val: &Value, keys: &[&str]) -> Option<i64> {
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

pub(super) fn extract_conversation_turns(entry: &Value) -> Vec<Value> {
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

pub(super) async fn fetch_correlation_enrichment_for(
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
         COALESCE({}, '') \
         FROM operator_incident_projection \
         WHERE valid_to_seq IS NULL AND correlation_id IN ({in_list}) \
         ORDER BY last_seq DESC LIMIT 40",
        crate::repos::overview::INCIDENT_STATE_SQL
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

/// Classify an agent's live runtime status honestly using both activity count and recency:
/// - `idle`: zero observed events in the window
/// - `working`: real observed activity within the last hour
/// - `watching`: observed within the 7-day window, quiet for more than an hour
#[must_use]
pub fn classify_agent_status_with_recency(
    total_count: i64,
    last_seen_epoch_ms: i64,
    now_ms: i64,
) -> &'static str {
    if total_count <= 0 {
        // No record at all is not the same as an agent that is known to be idle.
        "unobserved"
    } else if last_seen_epoch_ms > 0
        && now_ms.saturating_sub(last_seen_epoch_ms) <= WORKING_WINDOW_MS
    {
        "working"
    } else if last_seen_epoch_ms <= 0 || now_ms.saturating_sub(last_seen_epoch_ms) <= WINDOW_7D_MS {
        "watching"
    } else {
        "idle"
    }
}

/// An agent that handled events in the last week is watching, even when none of them needed a record.
pub fn status_with_handled_events(status: &'static str, handled_7d: i64) -> &'static str {
    match status {
        "unobserved" | "idle" if handled_7d > 0 => "watching",
        other => other,
    }
}

/// An agent that does not run is stopped, whatever its records say. An agent that runs without any
/// record waits for work. `running` is empty when the console cannot read the state of the agents.
pub fn status_with_live_state(status: &'static str, running: Option<bool>) -> &'static str {
    match (running, status) {
        (Some(false), _) => "stopped",
        (Some(true), "unobserved") => "idle",
        (_, other) => other,
    }
}

pub(super) fn activity_label_7d(total_count: i64) -> String {
    if total_count <= 0 {
        String::from("최근 7일 활동 0건 · 대기")
    } else {
        format!("최근 7일 활동 {total_count}건")
    }
}

#[derive(Debug, Clone)]
pub(super) struct SupplementaryActivity {
    pub(super) seq: i64,
    pub(super) correlation_id: String,
    pub(super) actor: String,
    pub(super) canonical_agent: &'static str,
    pub(super) action_kind: String,
    pub(super) mode: String,
    pub(super) entry_hash: String,
    pub(super) stage: String,
    pub(super) reason: String,
    pub(super) source: String,
    pub(super) target: String,
    pub(super) target_resource_name: String,
    pub(super) target_resource_ref: String,
    pub(super) resource_type: String,
    pub(super) rule_id: String,
    pub(super) severity: String,
    pub(super) summary: String,
    pub(super) created_at: String,
    pub(super) created_at_ms: i64,
    pub(super) dow: i64,
    pub(super) slot: i64,
    pub(super) hour_bucket_utc: String,
}

pub(super) fn extract_kv_target_name(raw_key: &str) -> String {
    let trimmed = raw_key.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.contains('/') {
        return extract_resource_name(trimmed);
    }
    if let Some(tail) = trimmed.rsplit(':').next() {
        if !tail.is_empty() && tail != "v1" && tail != "v2" {
            return tail.to_string();
        }
    }
    trimmed.to_string()
}

pub(super) fn derive_console_audit_correlation(
    idempotency_key: &str,
    action_kind: &str,
    created_at: &str,
) -> String {
    let idem = idempotency_key.trim();
    for prefix in ["plan-", "hil-", "exec-"] {
        if let Some(rest) = idem.strip_prefix(prefix) {
            let tag: String = rest.chars().take(8).collect();
            if tag.len() >= 6 {
                return format!("aks-observer:{tag}");
            }
        }
    }
    if idem.starts_with("job-") {
        let parts: Vec<&str> = idem.split('-').collect();
        if parts.len() >= 3 {
            let candidate = parts[parts.len() - 2];
            if candidate.len() >= 6 && candidate.chars().all(|c| c.is_ascii_hexdigit()) {
                return format!("aks-observer:{candidate}");
            }
        }
    }
    if action_kind == "aks_observer.image.verify" {
        return format!(
            "aks-observer-verify:{}",
            idem.strip_prefix("img-").unwrap_or(idem)
        );
    }
    let day = created_at.get(..10).unwrap_or("recent");
    if action_kind.starts_with("settings.") {
        return format!("console-settings:{day}");
    }
    if !idem.is_empty() {
        return idem.to_string();
    }
    format!("console-audit:{day}")
}

impl SupplementaryActivity {
    pub(super) fn to_activity_json(&self) -> Value {
        json!({
            "seq": self.seq,
            "correlation_id": self.correlation_id,
            "actor": self.actor,
            "canonical_agent": self.canonical_agent,
            "attributed": true,
            "action_kind": self.action_kind,
            "mode": self.mode,
            "entry_hash": self.entry_hash,
            "stage": self.stage,
            "reason": self.reason,
            "source": self.source,
            "tier": "",
            "outcome": "recorded",
            "decision": Value::Null,
            "summary": opt_nonempty(&self.summary),
            "duration_ms": Value::Null,
            "resource_type": opt_nonempty(&self.resource_type),
            "event_type": opt_nonempty(&self.action_kind),
            "event_id": Value::Null,
            "inputs": [],
            "outputs": [],
            "conversation": [],
            "entry_fields": [],
            "target": self.target,
            "target_resource_name": opt_nonempty(&self.target_resource_name),
            "target_resource_ref": opt_nonempty(&self.target_resource_ref),
            "rule_id": opt_nonempty(&self.rule_id),
            "remediation_action": Value::Null,
            "severity": opt_nonempty(&self.severity),
            "incident_number": Value::Null,
            "incident_state": Value::Null,
            "created_at": self.created_at,
            "created_at_ms": self.created_at_ms
        })
    }
}

/// Newest rows read from each supplementary source. Totals come from `supplementary_totals`.
pub(super) const SUPP_CONSOLE_AUDIT_ROWS: usize = 120;
pub(super) const SUPP_ANALYZER_ROWS: usize = 60;
pub(super) const SUPP_JOURNAL_ROWS: usize = 250;
pub(super) const SUPP_ONTOLOGY_ROWS: usize = 200;
pub(super) const SUPP_FINDING_ROWS: usize = 80;

/// Mode of a console audit record, which does not store one.
pub(super) fn console_audit_mode(action_kind: &str) -> &'static str {
    if action_kind.starts_with("settings.")
        || action_kind.starts_with("hil.")
        || action_kind.contains("execute")
    {
        "enforce"
    } else {
        "shadow"
    }
}

/// SQL that limits `column` to an optional `[from, to)` window in epoch milliseconds.
fn window_sql(column: &str, window: Option<(i64, i64)>) -> String {
    window.map_or_else(String::new, |(from, to)| {
        format!(
            " AND {column} >= to_timestamp({from} / 1000.0) AND {column} < to_timestamp({to} / 1000.0)"
        )
    })
}

pub(super) async fn fetch_supplementary_activities(
    db: &DbHandle,
) -> (Vec<SupplementaryActivity>, i64, Value) {
    fetch_supplementary_activities_in(db, 0, None).await
}

/// Fetch real operational activity recorded outside `audit_log` during the last 7 days:
/// - `state_kv` (`console-audit:%`, `inventory-observer:latest-status`,
///   `observation-campaign:source:%`, `runtime:analyzer-finding-current:%`)
/// - `inventory_observation_journal` (Azure Resource Graph / Log / Metrics / Rule evaluator events)
/// - `ontology_resource` (recent ontology graph projections)
/// - `ontology_finding` (recent open rule detections)
/// Each query degrades gracefully when a table/row is absent in minimal test databases.
/// `min_rows` raises the newest-row limit of each source; `window` narrows the time range.
pub(super) async fn fetch_supplementary_activities_in(
    db: &DbHandle,
    min_rows: usize,
    window: Option<(i64, i64)>,
) -> (Vec<SupplementaryActivity>, i64, Value) {
    let updated_window = window_sql("updated_at", window);
    let console_audit_sql = format!("SELECT key, \
                             COALESCE(value::text, '{{}}'), \
                             to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                             (EXTRACT(EPOCH FROM updated_at) * 1000)::bigint, \
                             EXTRACT(ISODOW FROM updated_at AT TIME ZONE 'UTC')::int, \
                             (EXTRACT(HOUR FROM updated_at AT TIME ZONE 'UTC')::int / 2), \
                             to_char(date_trunc('hour', updated_at AT TIME ZONE 'UTC'), 'YYYY-MM-DD\"T\"HH24:00:00\"Z\"') \
                             FROM state_kv \
                             WHERE key LIKE 'console-audit:%' \
                               AND updated_at >= now() - interval '7 days'{updated_window} \
                             ORDER BY updated_at DESC \
                             LIMIT {}", SUPP_CONSOLE_AUDIT_ROWS.max(min_rows));
    let inv_status_sql = format!("SELECT COALESCE(value::text, '{{}}'), \
                          to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                          (EXTRACT(EPOCH FROM updated_at) * 1000)::bigint, \
                          EXTRACT(ISODOW FROM updated_at AT TIME ZONE 'UTC')::int, \
                          (EXTRACT(HOUR FROM updated_at AT TIME ZONE 'UTC')::int / 2), \
                          to_char(date_trunc('hour', updated_at AT TIME ZONE 'UTC'), 'YYYY-MM-DD\"T\"HH24:00:00\"Z\"') \
                          FROM state_kv \
                          WHERE key = 'inventory-observer:latest-status' \
                            AND updated_at >= now() - interval '7 days'{updated_window} \
                          LIMIT 1");
    let campaign_sql = format!("SELECT key, \
                        COALESCE(value::text, '{{}}'), \
                        to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                        (EXTRACT(EPOCH FROM updated_at) * 1000)::bigint, \
                        EXTRACT(ISODOW FROM updated_at AT TIME ZONE 'UTC')::int, \
                        (EXTRACT(HOUR FROM updated_at AT TIME ZONE 'UTC')::int / 2), \
                        to_char(date_trunc('hour', updated_at AT TIME ZONE 'UTC'), 'YYYY-MM-DD\"T\"HH24:00:00\"Z\"') \
                        FROM state_kv \
                        WHERE key LIKE 'observation-campaign:source:%' \
                          AND updated_at >= now() - interval '7 days'{updated_window} \
                        ORDER BY updated_at DESC \
                        LIMIT 20");
    let analyzer_sql = format!("SELECT key, \
                        COALESCE(value::text, '{{}}'), \
                        to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                        (EXTRACT(EPOCH FROM updated_at) * 1000)::bigint, \
                        EXTRACT(ISODOW FROM updated_at AT TIME ZONE 'UTC')::int, \
                        (EXTRACT(HOUR FROM updated_at AT TIME ZONE 'UTC')::int / 2), \
                        to_char(date_trunc('hour', updated_at AT TIME ZONE 'UTC'), 'YYYY-MM-DD\"T\"HH24:00:00\"Z\"') \
                        FROM state_kv \
                        WHERE key LIKE 'runtime:analyzer-finding-current:%' AND {} \
                          AND updated_at >= now() - interval '7 days'{updated_window} \
                        ORDER BY updated_at DESC \
                        LIMIT {}", fdai_http_runtime::real_finding_sql!(), SUPP_ANALYZER_ROWS.max(min_rows));
    let journal_window = window_sql("effective_at", window);
    let journal_sql = format!("SELECT watermark, \
                       COALESCE(source_identity, 'fdai.delivery.azure_inventory_observer'), \
                       COALESCE(operation, 'azure.resource_graph.observe'), \
                       COALESCE(subject_type, ''), \
                       COALESCE(subject_ref, ''), \
                       COALESCE(projection_mode, 'shadow'), \
                       COALESCE(source_revision, ''), \
                       COALESCE(content_digest, ''), \
                       to_char(effective_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                       (EXTRACT(EPOCH FROM effective_at) * 1000)::bigint, \
                       EXTRACT(ISODOW FROM effective_at AT TIME ZONE 'UTC')::int, \
                       (EXTRACT(HOUR FROM effective_at AT TIME ZONE 'UTC')::int / 2), \
                       to_char(date_trunc('hour', effective_at AT TIME ZONE 'UTC'), 'YYYY-MM-DD\"T\"HH24:00:00\"Z\"') \
                       FROM inventory_observation_journal \
                       WHERE effective_at >= now() - interval '7 days' AND source_revision IS DISTINCT FROM 'filled'{journal_window} \
                       ORDER BY effective_at DESC, watermark DESC \
                       LIMIT {}", SUPP_JOURNAL_ROWS.max(min_rows));
    let journal_cnt_sql = "SELECT count(*) FROM inventory_observation_journal \
                           WHERE effective_at >= now() - interval '7 days' AND source_revision IS DISTINCT FROM 'filled'";
    let ontology_sql = format!("SELECT id, \
                        COALESCE(object_type, 'Resource'), \
                        COALESCE(revision, 0), \
                        COALESCE(properties->>'name', ''), \
                        to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                        (EXTRACT(EPOCH FROM updated_at) * 1000)::bigint, \
                        EXTRACT(ISODOW FROM updated_at AT TIME ZONE 'UTC')::int, \
                        (EXTRACT(HOUR FROM updated_at AT TIME ZONE 'UTC')::int / 2), \
                        to_char(date_trunc('hour', updated_at AT TIME ZONE 'UTC'), 'YYYY-MM-DD\"T\"HH24:00:00\"Z\"') \
                        FROM ontology_resource \
                        WHERE updated_at >= now() - interval '7 days'{updated_window} \
                        ORDER BY updated_at DESC \
                        LIMIT {}", SUPP_ONTOLOGY_ROWS.max(min_rows));
    let ontology_cnt_sql = "SELECT count(*) FROM ontology_resource \
                            WHERE updated_at >= now() - interval '7 days'";
    let finding_window = window_sql("detected_at", window);
    let finding_sql = format!("SELECT id::text, \
                       COALESCE(rule_id, ''), \
                       COALESCE(resource_ref, ''), \
                       COALESCE(severity, ''), \
                       COALESCE(state, 'open'), \
                       COALESCE(details::text, '{{}}'), \
                       to_char(detected_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                       (EXTRACT(EPOCH FROM detected_at) * 1000)::bigint, \
                       EXTRACT(ISODOW FROM detected_at AT TIME ZONE 'UTC')::int, \
                       (EXTRACT(HOUR FROM detected_at AT TIME ZONE 'UTC')::int / 2), \
                       to_char(date_trunc('hour', detected_at AT TIME ZONE 'UTC'), 'YYYY-MM-DD\"T\"HH24:00:00\"Z\"') \
                       FROM ontology_finding \
                       WHERE detected_at >= now() - interval '7 days'{finding_window} \
                       ORDER BY detected_at DESC \
                       LIMIT {}", SUPP_FINDING_ROWS.max(min_rows));

    let (ca_q, inv_q, camp_q, an_q, j_q, j_cnt_q, ont_q, ont_cnt_q, find_q) = tokio::join!(
        db.query_single_readonly(&console_audit_sql),
        db.query_single_readonly(&inv_status_sql),
        db.query_single_readonly(&campaign_sql),
        db.query_single_readonly(&analyzer_sql),
        db.query_single_readonly(&journal_sql),
        db.query_single_readonly(journal_cnt_sql),
        db.query_single_readonly(&ontology_sql),
        db.query_single_readonly(ontology_cnt_sql),
        db.query_single_readonly(&finding_sql),
    );

    let mut events: Vec<SupplementaryActivity> = Vec::new();
    let mut ca_count = 0_i64;
    let mut inv_status_count = 0_i64;
    let mut camp_count = 0_i64;
    let mut an_count = 0_i64;
    let mut find_count = 0_i64;

    if let Ok(ca_res) = ca_q {
        for row in &ca_res.rows {
            let kv_key = cell_str(row, 0);
            let raw = cell_str(row, 1);
            let created_at = cell_str(row, 2);
            let created_at_ms = cell_i64(row, 3).unwrap_or(0);
            let dow = cell_i64(row, 4).unwrap_or(0);
            let slot = cell_i64(row, 5).unwrap_or(-1);
            let hour_bucket_utc = cell_str(row, 6);
            let parsed = serde_json::from_str::<Value>(&raw).unwrap_or(Value::Null);
            let actor = first_json_str(&parsed, &[&["actor"]]);
            let actor = if actor.is_empty() {
                "console-v1-operator".to_string()
            } else {
                actor
            };
            let action_kind = first_json_str(&parsed, &[&["action_kind"]]);
            let action_kind = if action_kind.is_empty() {
                kv_key
                    .split(':')
                    .nth(1)
                    .unwrap_or("console.audit")
                    .to_string()
            } else {
                action_kind
            };
            let target_ref = first_json_str(&parsed, &[&["key"], &["target_ref"], &["target"]]);
            let target_name = extract_kv_target_name(&target_ref);
            let idem = first_json_str(&parsed, &[&["idempotency_key"]]);
            let canonical_agent = attribute_pantheon_agent(&actor, &action_kind).unwrap_or("Saga");
            let mode = console_audit_mode(&action_kind).to_string();
            let cid = derive_console_audit_correlation(&idem, &action_kind, &created_at);
            ca_count += 1;
            events.push(SupplementaryActivity {
                seq: created_at_ms / 1000,
                correlation_id: cid,
                actor,
                canonical_agent,
                action_kind,
                mode,
                entry_hash: idem,
                stage: "recorded".to_string(),
                reason: String::new(),
                source: "console-audit".to_string(),
                target: target_ref.clone(),
                target_resource_name: target_name,
                target_resource_ref: target_ref,
                resource_type: "console.operation".to_string(),
                rule_id: String::new(),
                severity: String::new(),
                summary: String::new(),
                created_at,
                created_at_ms,
                dow,
                slot,
                hour_bucket_utc,
            });
        }
    }

    let mut inv_telemetry = Value::Null;
    if let Ok(inv_res) = inv_q {
        if let Some(row) = inv_res.rows.first() {
            let raw = cell_str(row, 0);
            let created_at = cell_str(row, 1);
            let created_at_ms = cell_i64(row, 2).unwrap_or(0);
            let dow = cell_i64(row, 3).unwrap_or(0);
            let slot = cell_i64(row, 4).unwrap_or(-1);
            let hour_bucket_utc = cell_str(row, 5);
            let parsed = serde_json::from_str::<Value>(&raw).unwrap_or(Value::Null);
            let actor = first_json_str(&parsed, &[&["source"]]);
            let actor = if actor.is_empty() {
                "fdai.delivery.azure_inventory_observer".to_string()
            } else {
                actor
            };
            let lane = first_json_str(&parsed, &[&["lane"]]);
            let observed = parsed
                .get("observed_resources_count")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let total_res = parsed
                .get("db_azure_resources_total")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let inserted = parsed
                .get("inserted_count")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let updated = parsed
                .get("updated_count")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let deleted = parsed
                .get("deleted_count")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let delta_total = parsed
                .get("delta_total")
                .and_then(Value::as_i64)
                .unwrap_or_else(|| inserted.saturating_add(updated).saturating_add(deleted));
            let cycle_seq = parsed.get("cycle_seq").and_then(Value::as_u64).unwrap_or(0);
            let duration_ms = parsed
                .get("duration_ms")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let synced_at = {
                let s = first_json_str(&parsed, &[&["synced_at"]]);
                if s.is_empty() {
                    created_at.clone()
                } else {
                    s
                }
            };
            let synced_epoch_ms = parsed
                .get("synced_epoch_ms")
                .and_then(Value::as_i64)
                .filter(|&v| v > 0)
                .unwrap_or(created_at_ms);
            let fallback_cycle = json!({
                "seq": cycle_seq,
                "lane": if lane.is_empty() { "arm-fast" } else { lane.as_str() },
                "completed_at": synced_at,
                "completed_epoch_ms": synced_epoch_ms,
                "duration_ms": duration_ms,
                "subscriptions_observed": parsed.get("subscriptions_observed").and_then(Value::as_i64).unwrap_or(0),
                "observed_resources_count": observed,
                "observed_resource_groups_count": parsed.get("observed_resource_groups_count").and_then(Value::as_i64).unwrap_or(0),
                "inserted_count": inserted,
                "updated_count": updated,
                "deleted_count": deleted,
                "delta_total": delta_total,
                "db_azure_resources_total": total_res,
                "status": "ok"
            });
            let lanes_val = parsed
                .get("lanes")
                .filter(|v| v.is_object())
                .cloned()
                .unwrap_or_else(|| {
                    if lane == "arg-deep" {
                        json!({ "arm_fast": Value::Null, "arg_deep": fallback_cycle })
                    } else {
                        json!({ "arm_fast": fallback_cycle, "arg_deep": Value::Null })
                    }
                });
            let recent_cycles_val = parsed
                .get("recent_cycles")
                .filter(|v| v.is_array())
                .cloned()
                .unwrap_or_else(|| json!([fallback_cycle]));
            inv_telemetry = json!({
                "source": actor,
                "lane": lane,
                "cycle_seq": cycle_seq,
                "duration_ms": duration_ms,
                "fast_interval_secs": parsed.get("fast_interval_secs").and_then(Value::as_u64).unwrap_or(5),
                "interval_secs": parsed.get("interval_secs").and_then(Value::as_u64).unwrap_or(60),
                "synced_at": synced_at,
                "synced_epoch_ms": synced_epoch_ms,
                "subscriptions_observed": parsed.get("subscriptions_observed").and_then(Value::as_i64).unwrap_or(0),
                "observed_resources_count": observed,
                "observed_resource_groups_count": parsed.get("observed_resource_groups_count").and_then(Value::as_i64).unwrap_or(0),
                "db_azure_resources_total": total_res,
                "delta_total": delta_total,
                "lanes": lanes_val,
                "recent_cycles": recent_cycles_val
            });
            let summary = format!(
                "Azure 인벤토리 고속 동기화 완료 ({lane}, 관측 {observed}건 / 누적 {total_res}건)"
            );
            let day = created_at.get(..10).unwrap_or("latest");
            inv_status_count += 1;
            events.push(SupplementaryActivity {
                seq: created_at_ms / 1000,
                correlation_id: format!("inventory-observer:{day}"),
                actor,
                canonical_agent: "Huginn",
                action_kind: "inventory.observer.sync".to_string(),
                mode: "shadow".to_string(),
                entry_hash: String::new(),
                stage: "observed".to_string(),
                reason: String::new(),
                source: "inventory-observer".to_string(),
                target: format!("azure-inventory:{lane}"),
                target_resource_name: if lane.is_empty() {
                    "azure-inventory".to_string()
                } else {
                    format!("azure-inventory ({lane})")
                },
                target_resource_ref: format!("inventory-observer:{lane}"),
                resource_type: "inventory.sync".to_string(),
                rule_id: String::new(),
                severity: String::new(),
                summary,
                created_at,
                created_at_ms,
                dow,
                slot,
                hour_bucket_utc,
            });
        }
    }

    if let Ok(camp_res) = camp_q {
        for row in &camp_res.rows {
            let kv_key = cell_str(row, 0);
            let raw = cell_str(row, 1);
            let created_at = cell_str(row, 2);
            let created_at_ms = cell_i64(row, 3).unwrap_or(0);
            let dow = cell_i64(row, 4).unwrap_or(0);
            let slot = cell_i64(row, 5).unwrap_or(-1);
            let hour_bucket_utc = cell_str(row, 6);
            let parsed = serde_json::from_str::<Value>(&raw).unwrap_or(Value::Null);
            let domain = first_json_str(&parsed, &[&["domain"], &["source_id"]]);
            let domain = if domain.is_empty() {
                kv_key.rsplit(':').next().unwrap_or("unknown").to_string()
            } else {
                domain
            };
            let owner_raw = first_json_str(&parsed, &[&["owner_agent"]]);
            let canonical_agent =
                attribute_pantheon_agent(&owner_raw, "").unwrap_or(match domain.as_str() {
                    "rules" => "Forseti",
                    "inventory" | "activity-log" => "Huginn",
                    "cost" => "Njord",
                    "recovery" => "Vidar",
                    _ => "Heimdall",
                });
            let status = first_json_str(&parsed, &[&["status"]]);
            let coverage = first_json_str(&parsed, &[&["coverage"]]);
            let domain_ko = match domain.as_str() {
                "rules" => "정책 규칙",
                "metrics" => "성능 지표",
                "logs" => "운영 로그",
                "guest-logs" => "게스트 로그",
                "activity-log" => "활동 기록",
                "inventory" => "자산 목록",
                "cost" => "비용",
                "recovery" => "복구 검증",
                "network-config" => "네트워크 구성",
                "service-health" => "서비스 상태",
                "resource-health" => "리소스 상태",
                _ => domain.as_str(),
            };
            let status_ko = match status.to_ascii_lowercase().as_str() {
                "healthy" | "ok" | "pass" | "passed" | "ready" => "정상",
                "degraded" | "warn" | "warning" => "주의",
                "unhealthy" | "error" | "failed" => "이상",
                "" | "unmeasured" | "unknown" => "미측정",
                _ => status.as_str(),
            };
            let coverage_ko = match coverage.to_ascii_lowercase().as_str() {
                "ready" | "full" | "complete" => "준비됨",
                "partial" | "degraded" => "부분 수집",
                "" | "unmeasured" | "unknown" | "none" => "미측정",
                _ => coverage.as_str(),
            };
            let day = created_at.get(..10).unwrap_or("recent");
            let summary = match domain.as_str() {
                "rules" => {
                    let open = parsed
                        .get("open_findings")
                        .and_then(Value::as_i64)
                        .unwrap_or(0);
                    let scanned = parsed
                        .get("resources_scanned")
                        .and_then(Value::as_i64)
                        .unwrap_or(0);
                    // Written by a check of every resource. `partial` means it stopped at its limit.
                    if coverage.eq_ignore_ascii_case("partial") {
                        format!("정책 규칙 점검 일부 완료 (리소스 {scanned}건까지 확인 · 탐지 {open}건)")
                    } else {
                        format!("정책 규칙 전체 점검 완료 (리소스 {scanned}건 확인 · 탐지 {open}건)")
                    }
                }
                "metrics" => {
                    let probed = parsed
                        .get("targets_probed")
                        .and_then(Value::as_i64)
                        .unwrap_or(0);
                    let ok = parsed
                        .get("targets_succeeded")
                        .and_then(Value::as_i64)
                        .unwrap_or(0);
                    format!("성능 지표 정기 수집 완료 (대상 {ok}/{probed}건 응답)")
                }
                "activity-log" => {
                    let evs = parsed
                        .get("event_count")
                        .and_then(Value::as_i64)
                        .unwrap_or(0);
                    format!("활동 기록 정기 수집 완료 ({evs}건)")
                }
                "inventory" => {
                    let obs = parsed
                        .get("observed_resources_count")
                        .and_then(Value::as_i64)
                        .unwrap_or(0);
                    format!("자산 목록 정기 동기화 완료 ({obs}건)")
                }
                _ => format!("{domain_ko} 정기 점검 완료 (상태: {status_ko} · 수집: {coverage_ko})"),
            };
            camp_count += 1;
            events.push(SupplementaryActivity {
                seq: created_at_ms / 1000,
                correlation_id: format!("observation-campaign:{day}"),
                actor: format!("fdai.delivery.observation_campaign:{domain}"),
                canonical_agent,
                action_kind: format!("observation_campaign.{domain}"),
                mode: "shadow".to_string(),
                entry_hash: String::new(),
                stage: if status.is_empty() {
                    "observed".to_string()
                } else {
                    status
                },
                reason: String::new(),
                source: "observation-campaign".to_string(),
                target: format!("campaign:{domain}"),
                target_resource_name: format!("정기 점검 ({domain_ko})"),
                target_resource_ref: kv_key,
                resource_type: "observation.campaign".to_string(),
                rule_id: String::new(),
                severity: String::new(),
                summary,
                created_at,
                created_at_ms,
                dow,
                slot,
                hour_bucket_utc,
            });
        }
    }

    if let Ok(an_res) = an_q {
        for row in &an_res.rows {
            let kv_key = cell_str(row, 0);
            let raw = cell_str(row, 1);
            let created_at = cell_str(row, 2);
            let created_at_ms = cell_i64(row, 3).unwrap_or(0);
            let dow = cell_i64(row, 4).unwrap_or(0);
            let slot = cell_i64(row, 5).unwrap_or(-1);
            let hour_bucket_utc = cell_str(row, 6);
            let parsed = serde_json::from_str::<Value>(&raw).unwrap_or(Value::Null);
            let actor = first_json_str(&parsed, &[&["source"], &["assessed_by"]]);
            let actor = if actor.is_empty() {
                "fdai.pantheon.forseti.t0_opa".to_string()
            } else {
                actor
            };
            let rule_id = first_json_str(&parsed, &[&["rule_id"], &["signal"]]);
            let severity = first_json_str(&parsed, &[&["severity"]]);
            let res_ref = first_json_str(&parsed, &[&["resource_ref"]]);
            let target_name = extract_resource_name(&res_ref);
            let observation = first_json_str(&parsed, &[&["observation"]]);
            let digest = first_json_str(&parsed, &[&["observation_digest"], &["finding_id"]]);
            let canonical_agent = attribute_pantheon_agent(&actor, "analyzer.finding.detected")
                .or_else(|| {
                    let assessed = first_json_str(&parsed, &[&["assessed_by"]]);
                    attribute_pantheon_agent(&assessed, "")
                })
                .unwrap_or("Forseti");
            let day = created_at.get(..10).unwrap_or("recent");
            an_count += 1;
            events.push(SupplementaryActivity {
                seq: created_at_ms / 1000,
                correlation_id: format!("analyzer-t0:{day}"),
                actor,
                canonical_agent,
                action_kind: "analyzer.finding.detected".to_string(),
                mode: "shadow".to_string(),
                entry_hash: digest.trim_start_matches("sha256:").to_string(),
                stage: "evaluated".to_string(),
                reason: String::new(),
                source: "analyzer-finding".to_string(),
                target: if res_ref.is_empty() {
                    kv_key.clone()
                } else {
                    res_ref.clone()
                },
                target_resource_name: target_name,
                target_resource_ref: res_ref,
                resource_type: first_json_str(&parsed, &[&["resource_kind"]]),
                rule_id,
                severity,
                summary: observation,
                created_at,
                created_at_ms,
                dow,
                slot,
                hour_bucket_utc,
            });
        }
    }

    if let Ok(find_res) = find_q {
        for row in &find_res.rows {
            let fid = cell_str(row, 0);
            let rule_id = cell_str(row, 1);
            let res_ref = cell_str(row, 2);
            let severity = cell_str(row, 3);
            let state = cell_str(row, 4);
            let details_raw = cell_str(row, 5);
            let created_at = cell_str(row, 6);
            let created_at_ms = cell_i64(row, 7).unwrap_or(0);
            let dow = cell_i64(row, 8).unwrap_or(0);
            let slot = cell_i64(row, 9).unwrap_or(-1);
            let hour_bucket_utc = cell_str(row, 10);
            let details = serde_json::from_str::<Value>(&details_raw).unwrap_or(Value::Null);
            let evaluator = first_json_str(&details, &[&["evaluator"]]);
            let actor = if evaluator.is_empty() {
                "fdai.delivery.rule_evaluator".to_string()
            } else {
                evaluator
            };
            let canonical_agent =
                attribute_pantheon_agent(&actor, "ontology.finding.open").unwrap_or("Mimir");
            let reason = first_json_str(&details, &[&["reason"]]);
            let observation = first_json_str(&details, &[&["observation"]]);
            let day = created_at.get(..10).unwrap_or("recent");
            find_count += 1;
            events.push(SupplementaryActivity {
                seq: created_at_ms / 1000,
                correlation_id: format!("ontology-findings:{day}"),
                actor,
                canonical_agent,
                action_kind: "ontology.finding.open".to_string(),
                mode: "shadow".to_string(),
                entry_hash: fid,
                stage: state,
                reason,
                source: "ontology-finding".to_string(),
                target: res_ref.clone(),
                target_resource_name: extract_resource_name(&res_ref),
                target_resource_ref: res_ref,
                resource_type: first_json_str(&details, &[&["category"]]),
                rule_id,
                severity,
                summary: observation,
                created_at,
                created_at_ms,
                dow,
                slot,
                hour_bucket_utc,
            });
        }
    }

    let mut journal_loaded = 0_i64;
    if let Ok(j_res) = j_q {
        for row in &j_res.rows {
            let wm = cell_i64(row, 0).unwrap_or(0);
            let actor = cell_str(row, 1);
            let op = cell_str(row, 2);
            let subject_type = cell_str(row, 3);
            let subject_ref = cell_str(row, 4);
            let mode = cell_str(row, 5);
            let source_rev = cell_str(row, 6);
            let digest = cell_str(row, 7);
            let created_at = cell_str(row, 8);
            let created_at_ms = cell_i64(row, 9).unwrap_or(0);
            let dow = cell_i64(row, 10).unwrap_or(0);
            let slot = cell_i64(row, 11).unwrap_or(-1);
            let hour_bucket_utc = cell_str(row, 12);
            let canonical_agent = attribute_pantheon_agent(&actor, &op).unwrap_or("Huginn");
            let cid = if !source_rev.is_empty() {
                source_rev
            } else {
                format!(
                    "inventory-journal:{}",
                    created_at.get(..10).unwrap_or("recent")
                )
            };
            let target_name = extract_resource_name(&subject_ref);
            journal_loaded += 1;
            events.push(SupplementaryActivity {
                seq: wm,
                correlation_id: cid,
                actor,
                canonical_agent,
                action_kind: op,
                mode: if mode.is_empty() {
                    "shadow".to_string()
                } else {
                    mode
                },
                entry_hash: digest.trim_start_matches("sha256:").to_string(),
                stage: "observed".to_string(),
                reason: String::new(),
                source: "inventory-observation-journal".to_string(),
                target: subject_ref.clone(),
                target_resource_name: target_name,
                target_resource_ref: subject_ref,
                resource_type: subject_type,
                rule_id: String::new(),
                severity: String::new(),
                summary: String::new(),
                created_at,
                created_at_ms,
                dow,
                slot,
                hour_bucket_utc,
            });
        }
    }

    let mut ont_loaded = 0_i64;
    if let Ok(ont_res) = ont_q {
        for row in &ont_res.rows {
            let res_id = cell_str(row, 0);
            let obj_type = cell_str(row, 1);
            let rev = cell_i64(row, 2).unwrap_or(0);
            let explicit_name = cell_str(row, 3);
            let created_at = cell_str(row, 4);
            let created_at_ms = cell_i64(row, 5).unwrap_or(0);
            let dow = cell_i64(row, 6).unwrap_or(0);
            let slot = cell_i64(row, 7).unwrap_or(-1);
            let hour_bucket_utc = cell_str(row, 8);
            let target_name = if !explicit_name.is_empty() {
                explicit_name
            } else {
                extract_resource_name(&res_id)
            };
            let day = created_at.get(..10).unwrap_or("recent");
            ont_loaded += 1;
            events.push(SupplementaryActivity {
                seq: rev.max(created_at_ms / 1000),
                correlation_id: format!("ontology-sync:{day}"),
                actor: "fdai.delivery.ontology_projection".to_string(),
                canonical_agent: "Muninn",
                action_kind: "ontology.resource.projected".to_string(),
                mode: "shadow".to_string(),
                entry_hash: String::new(),
                stage: "indexed".to_string(),
                reason: String::new(),
                source: "ontology-resource".to_string(),
                target: res_id.clone(),
                target_resource_name: target_name,
                target_resource_ref: res_id,
                resource_type: obj_type,
                rule_id: String::new(),
                severity: String::new(),
                summary: String::new(),
                created_at,
                created_at_ms,
                dow,
                slot,
                hour_bucket_utc,
            });
        }
    }

    let exact_journal_7d = j_cnt_q
        .ok()
        .and_then(|r| r.rows.first().and_then(|row| cell_i64(row, 0)))
        .unwrap_or(journal_loaded);
    let exact_ont_7d = ont_cnt_q
        .ok()
        .and_then(|r| r.rows.first().and_then(|row| cell_i64(row, 0)))
        .unwrap_or(ont_loaded);
    let total_supplementary_7d = ca_count
        .saturating_add(inv_status_count)
        .saturating_add(camp_count)
        .saturating_add(an_count)
        .saturating_add(find_count)
        .saturating_add(exact_journal_7d)
        .saturating_add(exact_ont_7d);

    events.sort_by(|a, b| {
        b.created_at_ms
            .cmp(&a.created_at_ms)
            .then_with(|| b.seq.cmp(&a.seq))
    });

    (events, total_supplementary_7d, inv_telemetry)
}
