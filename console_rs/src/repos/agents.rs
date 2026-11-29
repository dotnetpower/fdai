//! Domain 3 (`agents`, 6 panels) PostgreSQL repository.
//! Queries `audit_log`, `state_kv` projections (`stewardship.coverage`,
//! `capabilities`, `workflow.action-type-list`), and `workflow_definition`
//! with `pg_quote_literal` parameter escaping and honest `not-measured` fallbacks.

use crate::db::{cell_i64, cell_str, clamp_limit, DbHandle};
use fdai_adapter_postgres::pg_quote_literal;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const RECENT_ACTIVE_WINDOW_MS: i64 = 24 * 3600 * 1000;

fn now_epoch_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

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
        "fdai.delivery.azure_inventory_observer" | "fdai.delivery.inventory_delta" => {
            Some("Huginn")
        }
        "fdai.delivery.ontology_projection" | "fdai.ontology.writer" => Some("Muninn"),
        "fdai.core.rca" => Some("Norns"),
        "fdai.core.hil_resume" | "fdai.core.hil_resume.load_control" => Some("Var"),
        "handover-readiness-observer" | "runtime.startup" => Some("Odin"),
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
        "console-v4-operator" => {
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
                Some("Odin")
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
    let pantheon_exact = pg_quote_literal(&format!("fdai.pantheon.{}", agent_name.to_ascii_lowercase()));
    let pantheon_prefix = pg_quote_literal(&format!("fdai.pantheon.{}.%", agent_name.to_ascii_lowercase()));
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
            "({base} OR actor IN ({}, {}) OR (actor = {} AND action_kind LIKE {}))",
            pg_quote_literal("fdai.delivery.observation_campaign:inventory"),
            pg_quote_literal("fdai.delivery.observation_campaign:activity-log"),
            pg_quote_literal("fdai.system"),
            pg_quote_literal("observer.%")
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

/// Classify an agent's live runtime status honestly using both activity count and recency:
/// - `idle`: zero observed events in the window
/// - `working`: real observed activity within the last 24 hours
/// - `watching`: observed within the 7-day window, currently quiet (> 24 hours ago)
#[must_use]
pub fn classify_agent_status_with_recency(
    total_count: i64,
    last_seen_epoch_ms: i64,
    now_ms: i64,
) -> &'static str {
    if total_count <= 0 {
        "idle"
    } else if last_seen_epoch_ms > 0
        && now_ms.saturating_sub(last_seen_epoch_ms) <= RECENT_ACTIVE_WINDOW_MS
    {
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

#[derive(Debug, Clone)]
struct SupplementaryActivity {
    seq: i64,
    correlation_id: String,
    actor: String,
    canonical_agent: &'static str,
    action_kind: String,
    mode: String,
    entry_hash: String,
    stage: String,
    reason: String,
    source: String,
    target: String,
    target_resource_name: String,
    target_resource_ref: String,
    resource_type: String,
    rule_id: String,
    severity: String,
    summary: String,
    created_at: String,
    created_at_ms: i64,
    dow: i64,
    slot: i64,
    hour_bucket_utc: String,
}

fn extract_kv_target_name(raw_key: &str) -> String {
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

fn derive_console_audit_correlation(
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
    fn to_activity_json(&self) -> Value {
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

/// Fetch real operational activity recorded outside `audit_log` during the last 7 days:
/// - `state_kv` (`console-audit:%`, `inventory-observer:latest-status`,
///   `observation-campaign:source:%`, `runtime:analyzer-finding-current:%`)
/// - `inventory_observation_journal` (Azure Resource Graph / Log / Metrics / Rule evaluator events)
/// - `ontology_resource` (recent ontology graph projections)
/// - `ontology_finding` (recent open rule detections)
/// Each query degrades gracefully when a table/row is absent in minimal test databases.
async fn fetch_supplementary_activities(
    db: &DbHandle,
) -> (Vec<SupplementaryActivity>, i64, Value) {
    let console_audit_sql = "SELECT key, \
                             COALESCE(value::text, '{}'), \
                             to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                             (EXTRACT(EPOCH FROM updated_at) * 1000)::bigint, \
                             EXTRACT(ISODOW FROM updated_at AT TIME ZONE 'UTC')::int, \
                             (EXTRACT(HOUR FROM updated_at AT TIME ZONE 'UTC')::int / 2), \
                             to_char(date_trunc('hour', updated_at AT TIME ZONE 'UTC'), 'YYYY-MM-DD\"T\"HH24:00:00\"Z\"') \
                             FROM state_kv \
                             WHERE key LIKE 'console-audit:%' \
                               AND updated_at >= now() - interval '7 days' \
                             ORDER BY updated_at DESC \
                             LIMIT 120";
    let inv_status_sql = "SELECT COALESCE(value::text, '{}'), \
                          to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                          (EXTRACT(EPOCH FROM updated_at) * 1000)::bigint, \
                          EXTRACT(ISODOW FROM updated_at AT TIME ZONE 'UTC')::int, \
                          (EXTRACT(HOUR FROM updated_at AT TIME ZONE 'UTC')::int / 2), \
                          to_char(date_trunc('hour', updated_at AT TIME ZONE 'UTC'), 'YYYY-MM-DD\"T\"HH24:00:00\"Z\"') \
                          FROM state_kv \
                          WHERE key = 'inventory-observer:latest-status' \
                            AND updated_at >= now() - interval '7 days' \
                          LIMIT 1";
    let campaign_sql = "SELECT key, \
                        COALESCE(value::text, '{}'), \
                        to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                        (EXTRACT(EPOCH FROM updated_at) * 1000)::bigint, \
                        EXTRACT(ISODOW FROM updated_at AT TIME ZONE 'UTC')::int, \
                        (EXTRACT(HOUR FROM updated_at AT TIME ZONE 'UTC')::int / 2), \
                        to_char(date_trunc('hour', updated_at AT TIME ZONE 'UTC'), 'YYYY-MM-DD\"T\"HH24:00:00\"Z\"') \
                        FROM state_kv \
                        WHERE key LIKE 'observation-campaign:source:%' \
                          AND updated_at >= now() - interval '7 days' \
                        ORDER BY updated_at DESC \
                        LIMIT 20";
    let analyzer_sql = "SELECT key, \
                        COALESCE(value::text, '{}'), \
                        to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                        (EXTRACT(EPOCH FROM updated_at) * 1000)::bigint, \
                        EXTRACT(ISODOW FROM updated_at AT TIME ZONE 'UTC')::int, \
                        (EXTRACT(HOUR FROM updated_at AT TIME ZONE 'UTC')::int / 2), \
                        to_char(date_trunc('hour', updated_at AT TIME ZONE 'UTC'), 'YYYY-MM-DD\"T\"HH24:00:00\"Z\"') \
                        FROM state_kv \
                        WHERE key LIKE 'runtime:analyzer-finding-current:%' \
                          AND updated_at >= now() - interval '7 days' \
                        ORDER BY updated_at DESC \
                        LIMIT 60";
    let journal_sql = "SELECT watermark, \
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
                       WHERE effective_at >= now() - interval '7 days' \
                       ORDER BY effective_at DESC, watermark DESC \
                       LIMIT 250";
    let journal_cnt_sql = "SELECT count(*) FROM inventory_observation_journal \
                           WHERE effective_at >= now() - interval '7 days'";
    let ontology_sql = "SELECT id, \
                        COALESCE(object_type, 'Resource'), \
                        COALESCE(revision, 0), \
                        COALESCE(properties->>'name', ''), \
                        to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                        (EXTRACT(EPOCH FROM updated_at) * 1000)::bigint, \
                        EXTRACT(ISODOW FROM updated_at AT TIME ZONE 'UTC')::int, \
                        (EXTRACT(HOUR FROM updated_at AT TIME ZONE 'UTC')::int / 2), \
                        to_char(date_trunc('hour', updated_at AT TIME ZONE 'UTC'), 'YYYY-MM-DD\"T\"HH24:00:00\"Z\"') \
                        FROM ontology_resource \
                        WHERE updated_at >= now() - interval '7 days' \
                        ORDER BY updated_at DESC \
                        LIMIT 200";
    let ontology_cnt_sql = "SELECT count(*) FROM ontology_resource \
                            WHERE updated_at >= now() - interval '7 days'";
    let finding_sql = "SELECT id::text, \
                       COALESCE(rule_id, ''), \
                       COALESCE(resource_ref, ''), \
                       COALESCE(severity, ''), \
                       COALESCE(state, 'open'), \
                       COALESCE(details::text, '{}'), \
                       to_char(detected_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                       (EXTRACT(EPOCH FROM detected_at) * 1000)::bigint, \
                       EXTRACT(ISODOW FROM detected_at AT TIME ZONE 'UTC')::int, \
                       (EXTRACT(HOUR FROM detected_at AT TIME ZONE 'UTC')::int / 2), \
                       to_char(date_trunc('hour', detected_at AT TIME ZONE 'UTC'), 'YYYY-MM-DD\"T\"HH24:00:00\"Z\"') \
                       FROM ontology_finding \
                       WHERE detected_at >= now() - interval '7 days' \
                       ORDER BY detected_at DESC \
                       LIMIT 80";

    let (ca_q, inv_q, camp_q, an_q, j_q, j_cnt_q, ont_q, ont_cnt_q, find_q) = tokio::join!(
        db.query_single_readonly(console_audit_sql),
        db.query_single_readonly(inv_status_sql),
        db.query_single_readonly(campaign_sql),
        db.query_single_readonly(analyzer_sql),
        db.query_single_readonly(journal_sql),
        db.query_single_readonly(journal_cnt_sql),
        db.query_single_readonly(ontology_sql),
        db.query_single_readonly(ontology_cnt_sql),
        db.query_single_readonly(finding_sql),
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
                "console-v4-operator".to_string()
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
            let canonical_agent =
                attribute_pantheon_agent(&actor, &action_kind).unwrap_or("Saga");
            let mode = if action_kind.starts_with("settings.")
                || action_kind.starts_with("hil.")
                || action_kind.contains("execute")
            {
                "enforce".to_string()
            } else {
                "shadow".to_string()
            };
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
            let cycle_seq = parsed
                .get("cycle_seq")
                .and_then(Value::as_u64)
                .unwrap_or(0);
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
            let lanes_val = parsed.get("lanes").filter(|v| v.is_object()).cloned().unwrap_or_else(|| {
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
            let canonical_agent = attribute_pantheon_agent(&owner_raw, "").unwrap_or(
                match domain.as_str() {
                    "rules" => "Forseti",
                    "inventory" | "activity-log" => "Huginn",
                    "cost" => "Njord",
                    "recovery" => "Vidar",
                    _ => "Heimdall",
                },
            );
            let status = first_json_str(&parsed, &[&["status"]]);
            let coverage = first_json_str(&parsed, &[&["coverage"]]);
            let day = created_at.get(..10).unwrap_or("recent");
            let summary = match domain.as_str() {
                "rules" => {
                    let open = parsed.get("open_findings").and_then(Value::as_i64).unwrap_or(0);
                    let scanned = parsed.get("resources_scanned").and_then(Value::as_i64).unwrap_or(0);
                    format!("OPA 규칙 전수 평가 완료 (리소스 {scanned}건 스캔 · 탐지 {open}건)")
                }
                "metrics" => {
                    let probed = parsed.get("targets_probed").and_then(Value::as_i64).unwrap_or(0);
                    let ok = parsed.get("targets_succeeded").and_then(Value::as_i64).unwrap_or(0);
                    format!("Azure Monitor 메트릭 관측 완료 (대상 {ok}/{probed}건 응답)")
                }
                "activity-log" => {
                    let evs = parsed.get("event_count").and_then(Value::as_i64).unwrap_or(0);
                    format!("Azure 활동 로그 수집 완료 ({evs}건)")
                }
                "inventory" => {
                    let obs = parsed.get("observed_resources_count").and_then(Value::as_i64).unwrap_or(0);
                    format!("인벤토리 관측 캠페인 동기화 완료 ({obs}건)")
                }
                _ => format!("{domain} 관측 캠페인 완료 (상태: {status}, 커버리지: {coverage})"),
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
                stage: if status.is_empty() { "observed".to_string() } else { status },
                reason: String::new(),
                source: "observation-campaign".to_string(),
                target: format!("campaign:{domain}"),
                target_resource_name: format!("관측 캠페인 ({domain})"),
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
                target: if res_ref.is_empty() { kv_key.clone() } else { res_ref.clone() },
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
                format!("inventory-journal:{}", created_at.get(..10).unwrap_or("recent"))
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
                             COALESCE(entry::text, '{}'), \
                             COALESCE((EXTRACT(EPOCH FROM created_at) * 1000)::bigint, 0) \
                             FROM audit_log \
                             ORDER BY seq DESC LIMIT 40";

    let (totals_q, actors_q, latest_q, (supp_events, supp_total_7d, inv_telemetry)) = tokio::join!(
        db.query_single_readonly(totals_sql),
        db.query_single_readonly(actors_sql),
        db.query_single_readonly(latest_events_sql),
        fetch_supplementary_activities(db),
    );
    let (Ok(totals_res), Ok(actors_res)) = (totals_q, actors_q) else {
        return db.not_measured("agents", "/api/v4/agents/summary", "postgres_unreachable");
    };

    let tr = totals_res.rows.first().map(Vec::as_slice).unwrap_or(&[]);
    let mut total_events = cell_i64(tr, 0).unwrap_or(0);
    let mut shadow_events = cell_i64(tr, 1).unwrap_or(0);
    let mut enforce_events = cell_i64(tr, 2).unwrap_or(0);
    let latest_seq = cell_i64(tr, 3).unwrap_or(0);
    let mut latest_audit_at = cell_str(tr, 4);
    let mut audit_7d_total = cell_i64(tr, 5).unwrap_or(0);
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

    // Merge real operational activity from console-audit, inventory observer, and ontology projections.
    let mut supp_top_counts: BTreeMap<(&'static str, String), i64> = BTreeMap::new();
    for ev in &supp_events {
        if ev.mode == "enforce" {
            enforce_events = enforce_events.saturating_add(1);
        } else {
            shadow_events = shadow_events.saturating_add(1);
        }
        if ev.created_at > latest_audit_at {
            latest_audit_at = ev.created_at.clone();
        }
        let raw_entry = raw_actor_totals
            .entry(ev.actor.clone())
            .or_insert_with(|| (0_i64, String::new(), BTreeSet::new()));
        raw_entry.0 = raw_entry.0.saturating_add(1);
        if ev.created_at > raw_entry.1 {
            raw_entry.1 = ev.created_at.clone();
        }
        if !ev.mode.is_empty() {
            raw_entry.2.insert(ev.mode.clone());
        }
        if let Some(agg) = pantheon_map.get_mut(ev.canonical_agent) {
            agg.attributed_count = agg.attributed_count.saturating_add(1);
            if ev.created_at > agg.last_seen_at || ev.created_at_ms > agg.last_seen_epoch_ms {
                agg.last_seen_at = ev.created_at.clone();
                agg.last_seen_epoch_ms = ev.created_at_ms;
                agg.latest_action_kind = ev.action_kind.clone();
                agg.latest_target_name = ev.target_resource_name.clone();
                agg.latest_rule_id = ev.rule_id.clone();
                agg.latest_severity = ev.severity.clone();
                agg.latest_remediation_action.clear();
            }
            if !ev.mode.is_empty() {
                agg.modes.insert(ev.mode.clone());
            }
            *supp_top_counts
                .entry((ev.canonical_agent, ev.action_kind.clone()))
                .or_insert(0) += 1;
        }
    }
    for ((canon, kind), cnt) in supp_top_counts {
        if let Some(agg) = pantheon_map.get_mut(canon) {
            if let Some(existing) = agg.top_actions.iter_mut().find(|(k, _)| k == &kind) {
                existing.1 = existing.1.saturating_add(cnt);
            } else if agg.top_actions.len() < 8 {
                agg.top_actions.push((kind, cnt));
            }
        }
    }
    let extra_total = supp_total_7d.max(i64::try_from(supp_events.len()).unwrap_or(0));
    total_events = total_events.saturating_add(extra_total);
    audit_7d_total = audit_7d_total.saturating_add(extra_total);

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
            let row_ms = cell_i64(row, 4).unwrap_or(0);
            if let Some(canon) = attribute_pantheon_agent(&actor, &action_kind) {
                if let Some(agg) = pantheon_map.get_mut(canon) {
                    // Never back-fill an agent's newer supplementary event with stale audit_log rule/action metadata
                    if agg.last_seen_epoch_ms > 0 && row_ms + 60_000 < agg.last_seen_epoch_ms {
                        continue;
                    }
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
    let now_ms = now_epoch_ms();

    for name in PANTHEON_NAMES {
        if let Some(agg) = pantheon_map.get(name) {
            let total = agg.direct_count.saturating_add(agg.attributed_count);
            let status =
                classify_agent_status_with_recency(total, agg.last_seen_epoch_ms, now_ms);
            let recent_24h = agg.last_seen_epoch_ms > 0
                && now_ms.saturating_sub(agg.last_seen_epoch_ms) <= RECENT_ACTIVE_WINDOW_MS;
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
                    "recent_24h": recent_24h,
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
        "actors": actors,
        "inventory_telemetry": inv_telemetry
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

    let (cnt_q, list_q, (supp_events, _, _)) = tokio::join!(
        db.query_single_readonly(&count_sql),
        db.query_single_readonly(&list_sql),
        fetch_supplementary_activities(db),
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
    let mut event_count = cell_i64(cr, 0).unwrap_or(0);
    let mut last_seen_at = cell_str(cr, 1);
    let modes_csv = cell_str(cr, 2);
    let mut last_seen_epoch_ms = cell_i64(cr, 3).unwrap_or(0);
    let mut modes_set: BTreeSet<String> = modes_csv
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();

    let mut items: Vec<Value> = list_res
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

    for ev in supp_events
        .iter()
        .filter(|e| e.canonical_agent.eq_ignore_ascii_case(agent_name))
    {
        event_count = event_count.saturating_add(1);
        if ev.created_at > last_seen_at || ev.created_at_ms > last_seen_epoch_ms {
            last_seen_at = ev.created_at.clone();
            last_seen_epoch_ms = ev.created_at_ms;
        }
        if !ev.mode.is_empty() {
            modes_set.insert(ev.mode.clone());
        }
        items.push(ev.to_activity_json());
    }
    items.sort_by(|a, b| {
        let ta = a["created_at_ms"].as_i64().unwrap_or(0);
        let tb = b["created_at_ms"].as_i64().unwrap_or(0);
        tb.cmp(&ta)
    });
    items.truncate(lim);
    let modes: Vec<String> = modes_set.into_iter().collect();
    let now_ms = now_epoch_ms();

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "window_days": 7,
        "agent": agent_name,
        "observed": true,
        "active_7d": event_count > 0,
        "recent_24h": last_seen_epoch_ms > 0 && now_ms.saturating_sub(last_seen_epoch_ms) <= RECENT_ACTIVE_WINDOW_MS,
        "status": classify_agent_status_with_recency(event_count, last_seen_epoch_ms, now_ms),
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

    let (list_q, total_q, corr_q, hm_q, hm_buckets_q, (supp_events, _, inv_telemetry)) = tokio::join!(
        db.query_single_readonly(&list_sql),
        db.query_single_readonly(&total_sql),
        db.query_single_readonly(corr_sql),
        db.query_single_readonly(&heatmap_sql),
        db.query_single_readonly(&heatmap_buckets_sql),
        fetch_supplementary_activities(db),
    );
    let (Ok(list_res), Ok(total_res)) = (list_q, total_q) else {
        return db.not_measured("agents", "/api/v4/agents/activity", "postgres_unreachable");
    };

    let mut total_matching = total_res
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
    let mut items: Vec<Value> = list_res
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

    let agent_filter_norm = agent.map(str::trim).filter(|s| !s.is_empty());
    let corr_filter_norm = correlation_id.map(str::trim).filter(|s| !s.is_empty());

    let mut corr_map: BTreeMap<String, (i64, String, i64)> = BTreeMap::new();
    if let Ok(res) = corr_q {
        for row in &res.rows {
            let cid = cell_str(row, 0);
            if cid.is_empty() {
                continue;
            }
            corr_map.insert(
                cid,
                (
                    cell_i64(row, 1).unwrap_or(0),
                    cell_str(row, 2),
                    cell_i64(row, 3).unwrap_or(0),
                ),
            );
        }
    }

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
    let mut bucket_map: BTreeMap<String, i64> = BTreeMap::new();
    if let Ok(res) = hm_buckets_q {
        for row in &res.rows {
            let b = cell_str(row, 0);
            let c = cell_i64(row, 1).unwrap_or(0);
            if !b.is_empty() {
                *bucket_map.entry(b).or_insert(0) += c;
            }
        }
    }

    for ev in &supp_events {
        if !ev.correlation_id.is_empty() {
            let entry = corr_map
                .entry(ev.correlation_id.clone())
                .or_insert_with(|| (0_i64, String::new(), 0_i64));
            entry.0 = entry.0.saturating_add(1);
            if ev.created_at > entry.1 {
                entry.1 = ev.created_at.clone();
            }
            if ev.seq > entry.2 {
                entry.2 = ev.seq;
            }
        }
        if let Some(ag) = agent_filter_norm {
            if !ev.canonical_agent.eq_ignore_ascii_case(ag) {
                continue;
            }
        }
        if let Some(cid) = corr_filter_norm {
            if ev.correlation_id != cid {
                continue;
            }
        }
        total_matching = total_matching.saturating_add(1);
        if ev.correlation_id.is_empty() {
            uncorrelated_count += 1;
        }
        if (1..=7).contains(&ev.dow) && (0..12).contains(&ev.slot) {
            if let (Ok(di), Ok(si)) = (usize::try_from(ev.dow - 1), usize::try_from(ev.slot)) {
                grid[di][si] = grid[di][si].saturating_add(1);
            }
        }
        if !ev.hour_bucket_utc.is_empty() {
            *bucket_map.entry(ev.hour_bucket_utc.clone()).or_insert(0) += 1;
        }
        items.push(ev.to_activity_json());
    }

    items.sort_by(|a, b| {
        let ta = a["created_at_ms"].as_i64().unwrap_or(0);
        let tb = b["created_at_ms"].as_i64().unwrap_or(0);
        tb.cmp(&ta)
            .then_with(|| b["seq"].as_i64().unwrap_or(0).cmp(&a["seq"].as_i64().unwrap_or(0)))
    });
    items.truncate(lim);

    let mut corr_rows: Vec<(String, i64, String, i64)> = corr_map
        .into_iter()
        .map(|(cid, (cnt, last_seen, seq))| (cid, cnt, last_seen, seq))
        .collect();
    corr_rows.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| b.3.cmp(&a.3)));
    corr_rows.truncate(24);
    let correlations: Vec<Value> = corr_rows
        .into_iter()
        .map(|(cid, cnt, last_seen, seq)| {
            json!({
                "correlation_id": cid,
                "event_count": cnt,
                "last_seen_at": last_seen,
                "latest_seq": seq
            })
        })
        .collect();

    let heatmap_buckets: Vec<Value> = bucket_map
        .into_iter()
        .map(|(bucket_utc, count)| {
            json!({
                "bucket_utc": bucket_utc,
                "count": count
            })
        })
        .collect();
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
        "heatmap_buckets": heatmap_buckets,
        "inventory_telemetry": inv_telemetry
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

    let (sum_q, rec_q, (supp_events, supp_total_7d, inv_telemetry)) = tokio::join!(
        db.query_single_readonly(summary_sql),
        db.query_single_readonly(recent_sql),
        fetch_supplementary_activities(db),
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
    let extra_total = supp_total_7d.max(i64::try_from(supp_events.len()).unwrap_or(0));
    let total_events = cell_i64(sr, 0).unwrap_or(0).saturating_add(extra_total);
    let mut latest_seq = cell_i64(sr, 1).unwrap_or(0);
    let mut latest_audit_at = cell_str(sr, 2);

    let mut recent: Vec<Value> = rec_res
        .rows
        .iter()
        .map(|row| {
            let cid = cell_str(row, 1);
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

    for ev in supp_events.iter().take(16) {
        if ev.created_at > latest_audit_at {
            latest_audit_at = ev.created_at.clone();
        }
        if ev.seq > latest_seq {
            latest_seq = ev.seq;
        }
        recent.push(ev.to_activity_json());
    }
    recent.sort_by(|a, b| {
        let ta = a["created_at_ms"].as_i64().unwrap_or(0);
        let tb = b["created_at_ms"].as_i64().unwrap_or(0);
        tb.cmp(&ta)
    });
    recent.truncate(16);

    // Only mark agents observed within the last 24h as currently live-active so stale days-old
    // audit bursts never mechanically lock the constellation focus rings.
    let now_ms = now_epoch_ms();
    let mut active_agents: BTreeSet<String> = BTreeSet::new();
    for item in &recent {
        let ts_ms = item["created_at_ms"].as_i64().unwrap_or(0);
        if ts_ms > 0 && now_ms.saturating_sub(ts_ms) <= RECENT_ACTIVE_WINDOW_MS {
            if let Some(nm) = item["canonical_agent"].as_str() {
                if !nm.is_empty() {
                    active_agents.insert(nm.to_string());
                }
            }
        }
    }
    let active_list: Vec<String> = active_agents.into_iter().collect();

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "db_latency_ms": db_latency_ms,
        "audit_total": total_events,
        "latest_seq": latest_seq,
        "latest_audit_at": latest_audit_at,
        "active_agents_recent": active_list,
        "recent": recent,
        "inventory_telemetry": inv_telemetry
    })
}

