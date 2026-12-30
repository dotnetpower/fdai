// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part1_caller_role_rank` split from `live_infra`.

#[allow(unused_imports)]
use super::*;


#[must_use]
pub fn caller_role_rank<'a>(roles: impl IntoIterator<Item = &'a OperatorRole>) -> u8 {
    roles
        .into_iter()
        .map(|r| match r {
            OperatorRole::Owner => 4,
            OperatorRole::Approver => 3,
            OperatorRole::Contributor => 2,
            OperatorRole::Reader => 1,
            OperatorRole::BreakGlass => 1,
        })
        .max()
        .unwrap_or(0)
}

#[must_use]
pub fn access_scope_for_rank(rank: u8) -> &'static str {
    match rank {
        4.. => "owner",
        3 => "approver",
        2 => "contributor",
        _ => "reader",
    }
}

pub(super) const MAX_ONTOLOGY_FILTER_LEN: usize = 128;
pub(super) const MAX_CONCURRENT_LIVE_PG_QUERIES: usize = 16;
pub(super) const LIVE_PG_QUERY_TIMEOUT: Duration = Duration::from_secs(8);

pub(super) fn clamp_filter_query(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter(|ch| !ch.is_control())
        .take(MAX_ONTOLOGY_FILTER_LEN)
        .collect()
}

pub(super) fn effective_rule_enabled(
    catalog_origin: &str,
    severity: &str,
    override_rec: Option<&StoredRuleActivation>,
) -> bool {
    // A severe rule runs from the start, and any rule stays as a person last switched it.
    override_rec.map_or_else(
        || catalog_origin == "active" || is_mandatory_rule_severity(severity),
        |saved| saved.enabled,
    )
}

pub(super) fn quote_like_contains(raw: &str) -> String {
    let mut escaped = String::with_capacity(raw.len() + 4);
    escaped.push('%');
    for ch in raw.trim().chars().take(MAX_ONTOLOGY_FILTER_LEN) {
        match ch {
            '\\' | '%' | '_' => {
                escaped.push('\\');
                escaped.push(ch);
            }
            '\0' => {}
            other => escaped.push(other),
        }
    }
    escaped.push('%');
    pg_quote_literal(&escaped)
}
pub(super) const RULE_ACTIVATIONS_KV_KEY: &str = "operator-state:governance:rule-activations";
pub(super) const KAFKA_POLL_INTERVAL: Duration = Duration::from_millis(400);
pub(super) const KAFKA_MAX_FETCH_BYTES: i32 = 262_144;

#[derive(Clone, Debug)]
pub(super) struct RulesSummaryCache {
    pub(super) total: u64,
    pub(super) resource_type_count: u64,
    pub(super) by_origin: BTreeMap<String, u64>,
    pub(super) by_category: BTreeMap<String, u64>,
    pub(super) by_severity: BTreeMap<String, u64>,
    pub(super) by_source: BTreeMap<String, u64>,
}

#[derive(Clone, Debug)]
pub(super) struct RulesCatalogSnapshot {
    pub(super) version_key: String,
    pub(super) summary: RulesSummaryCache,
    pub(super) rules: Vec<Value>,
    pub(super) search_blobs_lower: Vec<String>,
    pub(super) severity_by_id: BTreeMap<String, String>,
}

pub(super) fn top_n_counts(counts: BTreeMap<String, u64>, max_entries: usize) -> BTreeMap<String, u64> {
    if counts.len() <= max_entries {
        return counts;
    }
    let mut ranked: Vec<(String, u64)> = counts.into_iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    ranked.truncate(max_entries);
    ranked.into_iter().collect()
}

pub(super) fn build_rules_catalog_snapshot(
    version_key: String,
    raw_rules_json: &str,
) -> RulesCatalogSnapshot {
    let rules = serde_json::from_str::<Value>(raw_rules_json)
        .ok()
        .and_then(|v| match v {
            Value::Array(arr) => Some(arr),
            _ => None,
        })
        .unwrap_or_default();

    let total = rules.len() as u64;
    let mut resource_types: HashSet<String> = HashSet::new();
    let mut active = 0_u64;
    let mut collected = 0_u64;
    let mut by_category_all: BTreeMap<String, u64> = BTreeMap::new();
    let mut by_severity_all: BTreeMap<String, u64> = BTreeMap::new();
    let mut by_source_all: BTreeMap<String, u64> = BTreeMap::new();
    let mut severity_by_id: BTreeMap<String, String> = BTreeMap::new();
    let mut search_blobs_lower: Vec<String> = Vec::with_capacity(rules.len());

    for r in &rules {
        let id_raw = r.get("id").and_then(Value::as_str).unwrap_or("");
        let rt_raw = r.get("resource_type").and_then(Value::as_str).unwrap_or("");
        let title_raw = r.get("title").and_then(Value::as_str).unwrap_or("");
        search_blobs_lower.push(format!(
            "{}\n{}\n{}",
            id_raw.to_ascii_lowercase(),
            rt_raw.to_ascii_lowercase(),
            title_raw.to_ascii_lowercase()
        ));
        if !rt_raw.is_empty() {
            resource_types.insert(rt_raw.to_string());
        }
        let origin = r.get("origin").and_then(Value::as_str).unwrap_or("collected");
        if origin == "active" {
            active = active.saturating_add(1);
        } else {
            collected = collected.saturating_add(1);
        }
        let cat = r
            .get("category")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or("general");
        *by_category_all.entry(cat.to_string()).or_insert(0) += 1;

        let sev = r
            .get("severity")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or("medium");
        *by_severity_all.entry(sev.to_string()).or_insert(0) += 1;

        let src = r
            .get("source")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or("catalog");
        *by_source_all.entry(src.to_string()).or_insert(0) += 1;

        if let Some(id) = r
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            severity_by_id
                .entry(id.to_string())
                .or_insert_with(|| sev.trim().to_string());
        }
    }

    let mut by_origin = BTreeMap::new();
    by_origin.insert(String::from("active"), active);
    by_origin.insert(String::from("collected"), collected);

    let summary = RulesSummaryCache {
        total,
        resource_type_count: resource_types.len() as u64,
        by_origin,
        by_category: top_n_counts(by_category_all, 40),
        by_severity: top_n_counts(by_severity_all, 20),
        by_source: top_n_counts(by_source_all, 40),
    };

    RulesCatalogSnapshot {
        version_key,
        summary,
        rules,
        search_blobs_lower,
        severity_by_id,
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn rule_matches_query_filters(
    r: &Value,
    search_blob_lower: &str,
    origin_filter: Option<&str>,
    category_filter: Option<&str>,
    severity_filter: Option<&str>,
    source_filter: Option<&str>,
    activation_filter: Option<&str>,
    overrides: &BTreeMap<String, StoredRuleActivation>,
    search_lower: Option<&str>,
) -> bool {
    let id = r.get("id").and_then(Value::as_str).unwrap_or("");
    let origin = r.get("origin").and_then(Value::as_str).unwrap_or("collected");
    let severity = r.get("severity").and_then(Value::as_str).unwrap_or("medium");

    if let Some(v) = origin_filter {
        if v == "active" {
            if origin != "active" && !is_mandatory_rule_severity(severity) {
                return false;
            }
        } else if origin != v {
            return false;
        }
    }
    if let Some(v) = category_filter {
        let cat = r.get("category").and_then(Value::as_str).unwrap_or("");
        if cat != v {
            return false;
        }
    }
    if let Some(v) = severity_filter {
        if !severity.eq_ignore_ascii_case(v) {
            return false;
        }
    }
    if let Some(v) = source_filter {
        let src = r.get("source").and_then(Value::as_str).unwrap_or("");
        if src != v {
            return false;
        }
    }
    if let Some(af) = activation_filter {
        let mandatory = is_mandatory_rule_severity(severity);
        let enabled = effective_rule_enabled(origin, severity, overrides.get(id));
        match af {
            "mandatory" if !mandatory => return false,
            "enabled" if !enabled => return false,
            "disabled" if enabled => return false,
            _ => {}
        }
    }
    if let Some(q) = search_lower {
        if !search_blob_lower.contains(q) {
            return false;
        }
    }
    true
}

#[derive(Default)]
pub(super) struct InfraStatusState {
    pub(super) pg_reachable: Option<bool>,
    pub(super) pg_last_observed_at: Option<String>,
    pub(super) kafka_reachable: Option<bool>,
    pub(super) kafka_last_observed_at: Option<String>,
    pub(super) kafka_events_relayed: u64,
    pub(super) rules_catalog: Option<Arc<RulesCatalogSnapshot>>,
    pub(super) ontology_graph_cache: Option<(String, Arc<Value>)>,
    pub(super) rule_activations_cache: Option<(String, BTreeMap<String, StoredRuleActivation>)>,
}

#[derive(Clone)]
pub struct LiveInfraHandle {
    pub(super) pg_cfg: Option<PgConnectionConfig>,
    pub(super) kafka_cfg: Option<KafkaBrokerConfig>,
    pub(super) kafka_topics: Vec<String>,
    pub(super) kafka_consumer_enabled: bool,
    pub(super) pg_sem: Arc<Semaphore>,
    pub(super) rules_refresh_lock: Arc<Mutex<()>>,
    pub(super) status: Arc<RwLock<InfraStatusState>>,
}
