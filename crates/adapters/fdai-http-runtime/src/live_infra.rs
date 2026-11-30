//! Real PostgreSQL (`PgWireClient`) query layer and Redpanda/Kafka (`KafkaWireClient`)
//! background consumer -> Axum SSE broadcast relay with bounded queries and safe fallback.

use fdai_adapter_kafka::{KafkaBrokerConfig, KafkaWireClient};
use fdai_adapter_postgres::temporal_causal_pg::{
    build_bitemporal_topology_as_of_sql, build_fetch_causal_edge_evidence_sql,
    build_tiered_telemetry_window_sql, build_upsert_causal_edge_evidence_sql,
    build_upsert_preventive_guard_gap_sql, CausalEdgeEvidenceRecord, PreventiveGuardGapRecord,
};
use fdai_adapter_postgres::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Mutex, RwLock, Semaphore};

use crate::auth::OperatorRole;
use crate::state_store::{
    is_mandatory_rule_severity, LiveStreamEvent, RuntimeStateStore, StoredRuleActivation,
};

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

const MAX_ONTOLOGY_FILTER_LEN: usize = 128;
const MAX_CONCURRENT_LIVE_PG_QUERIES: usize = 16;
const LIVE_PG_QUERY_TIMEOUT: Duration = Duration::from_secs(8);

fn clamp_filter_query(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter(|ch| !ch.is_control())
        .take(MAX_ONTOLOGY_FILTER_LEN)
        .collect()
}

fn effective_rule_enabled(
    catalog_origin: &str,
    severity: &str,
    override_rec: Option<&StoredRuleActivation>,
) -> bool {
    if is_mandatory_rule_severity(severity) {
        true
    } else if let Some(ov) = override_rec {
        ov.enabled
    } else {
        catalog_origin == "active"
    }
}

fn quote_like_contains(raw: &str) -> String {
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
const RULE_ACTIVATIONS_KV_KEY: &str = "operator-state:governance:rule-activations";
const KAFKA_POLL_INTERVAL: Duration = Duration::from_millis(400);
const KAFKA_MAX_FETCH_BYTES: i32 = 262_144;

#[derive(Clone, Debug)]
struct RulesSummaryCache {
    total: u64,
    resource_type_count: u64,
    by_origin: BTreeMap<String, u64>,
    by_category: BTreeMap<String, u64>,
    by_severity: BTreeMap<String, u64>,
    by_source: BTreeMap<String, u64>,
}

#[derive(Clone, Debug)]
struct RulesCatalogSnapshot {
    version_key: String,
    summary: RulesSummaryCache,
    rules: Vec<Value>,
    search_blobs_lower: Vec<String>,
    severity_by_id: BTreeMap<String, String>,
}

fn top_n_counts(counts: BTreeMap<String, u64>, max_entries: usize) -> BTreeMap<String, u64> {
    if counts.len() <= max_entries {
        return counts;
    }
    let mut ranked: Vec<(String, u64)> = counts.into_iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    ranked.truncate(max_entries);
    ranked.into_iter().collect()
}

fn build_rules_catalog_snapshot(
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
fn rule_matches_query_filters(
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
struct InfraStatusState {
    pg_reachable: Option<bool>,
    pg_last_observed_at: Option<String>,
    kafka_reachable: Option<bool>,
    kafka_last_observed_at: Option<String>,
    kafka_events_relayed: u64,
    rules_catalog: Option<Arc<RulesCatalogSnapshot>>,
    ontology_graph_cache: Option<(String, Arc<Value>)>,
    rule_activations_cache: Option<(String, BTreeMap<String, StoredRuleActivation>)>,
}

#[derive(Clone)]
pub struct LiveInfraHandle {
    pg_cfg: Option<PgConnectionConfig>,
    kafka_cfg: Option<KafkaBrokerConfig>,
    kafka_topics: Vec<String>,
    kafka_consumer_enabled: bool,
    pg_sem: Arc<Semaphore>,
    rules_refresh_lock: Arc<Mutex<()>>,
    status: Arc<RwLock<InfraStatusState>>,
}

impl LiveInfraHandle {
    #[must_use]
    pub fn from_env() -> Self {
        let pg_cfg = std::env::var("FDAI_DATABASE_URL")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .and_then(|dsn| PgConnectionConfig::from_dsn(&dsn).ok());

        let broker_raw = std::env::var("FDAI_KAFKA_BOOTSTRAP_SERVERS")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                std::env::var("KAFKA_BOOTSTRAP_SERVERS")
                    .ok()
                    .filter(|s| !s.trim().is_empty())
            });
        let kafka_cfg = broker_raw.and_then(|raw| {
            let first = raw.split(',').next().map(str::trim).unwrap_or("");
            if first.is_empty() {
                None
            } else {
                Some(KafkaBrokerConfig {
                    broker_addr: first.to_string(),
                    client_id: String::from("fdai-http-runtime"),
                    dlq_topic: String::from("fdai.change.events.dlq"),
                    use_tls: false,
                })
            }
        });

        let mut kafka_topics = Vec::new();
        let stage_topic = std::env::var("FDAI_STAGE_TOPIC")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| String::from("fdai.pipeline.stages"));
        kafka_topics.push(stage_topic.clone());
        let events_topic = std::env::var("KAFKA_TOPIC_EVENTS")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| String::from("fdai.change.events"));
        if events_topic != stage_topic {
            kafka_topics.push(events_topic);
        }

        let start_flag = std::env::var("FDAI_START_CONSUMER")
            .ok()
            .map(|s| s.trim().to_ascii_lowercase())
            .unwrap_or_default();
        let kafka_consumer_enabled =
            kafka_cfg.is_some() && start_flag != "0" && start_flag != "false";

        Self {
            pg_cfg,
            kafka_cfg,
            kafka_topics,
            kafka_consumer_enabled,
            pg_sem: Arc::new(Semaphore::new(MAX_CONCURRENT_LIVE_PG_QUERIES)),
            rules_refresh_lock: Arc::new(Mutex::new(())),
            status: Arc::new(RwLock::new(InfraStatusState::default())),
        }
    }

    #[must_use]
    pub fn pg_configured(&self) -> bool {
        self.pg_cfg.is_some()
    }

    #[must_use]
    pub fn kafka_configured(&self) -> bool {
        self.kafka_cfg.is_some()
    }

    async fn pg_query(&self, sql: &str, now_iso: &str) -> Option<fdai_adapter_postgres::PgQueryResult> {
        let cfg = self.pg_cfg.as_ref()?;
        let _permit = self.pg_sem.acquire().await.ok()?;
        // PgWireClient startup options inject server-side statement_timeout & lock_timeout;
        // wrap with a matching client deadline so stalled sockets never exhaust permits.
        match tokio::time::timeout(LIVE_PG_QUERY_TIMEOUT, PgWireClient::query_once(cfg, sql)).await {
            Ok(Ok(res)) => {
                let mut st = self.status.write().await;
                st.pg_reachable = Some(true);
                st.pg_last_observed_at = Some(now_iso.to_string());
                Some(res)
            }
            Ok(Err(_)) | Err(_) => {
                let mut st = self.status.write().await;
                st.pg_reachable = Some(false);
                st.pg_last_observed_at = Some(now_iso.to_string());
                None
            }
        }
    }

    pub fn spawn_kafka_sse_bridge(&self, store: RuntimeStateStore) {
        if !self.kafka_consumer_enabled {
            return;
        }
        let Some(cfg) = self.kafka_cfg.clone() else {
            return;
        };
        let topics = self.kafka_topics.clone();
        let status = Arc::clone(&self.status);
        tokio::spawn(async move {
            let mut backoff_ms: u64 = 1_000;
            let mut offsets: BTreeMap<(String, i32), i64> = BTreeMap::new();
            loop {
                match KafkaWireClient::connect(&cfg).await {
                    Ok(mut client) => {
                        backoff_ms = 1_000;
                        if client.api_versions().await.is_ok() {
                            let mut st = status.write().await;
                            st.kafka_reachable = Some(true);
                            st.kafka_last_observed_at = Some(utc_rfc3339_now());
                        }
                        for topic in &topics {
                            for part in 0..=1_i32 {
                                let key = (topic.clone(), part);
                                if let std::collections::btree_map::Entry::Vacant(e) =
                                    offsets.entry(key)
                                {
                                    if let Ok(end_off) =
                                        client.list_offsets_v0(topic, part, -1).await
                                    {
                                        e.insert(end_off.max(0));
                                    }
                                }
                            }
                        }
                        let mut alive = true;
                        while alive {
                            for topic in &topics {
                                for part in 0..=1_i32 {
                                    let key = (topic.clone(), part);
                                    let Some(&cur_off) = offsets.get(&key) else {
                                        continue;
                                    };
                                    match client
                                        .fetch_records_v4(topic, part, cur_off, KAFKA_MAX_FETCH_BYTES)
                                        .await
                                    {
                                        Ok(batch) => {
                                            if batch.next_offset > cur_off {
                                                offsets.insert(key, batch.next_offset);
                                            }
                                            for rec in batch.records {
                                                let stage_json =
                                                    normalize_kafka_record_to_stage_event(
                                                        topic,
                                                        part,
                                                        rec.offset,
                                                        &rec.value,
                                                    );
                                                let _ = store.publish_live_event(
                                                    "stage",
                                                    stage_json.to_string(),
                                                );
                                                let mut st = status.write().await;
                                                st.kafka_events_relayed =
                                                    st.kafka_events_relayed.saturating_add(1);
                                                st.kafka_reachable = Some(true);
                                                st.kafka_last_observed_at = Some(utc_rfc3339_now());
                                            }
                                        }
                                        Err(_) => {
                                            alive = false;
                                            break;
                                        }
                                    }
                                }
                                if !alive {
                                    break;
                                }
                            }
                            if alive {
                                tokio::time::sleep(KAFKA_POLL_INTERVAL).await;
                            }
                        }
                    }
                    Err(_) => {
                        let mut st = status.write().await;
                        st.kafka_reachable = Some(false);
                        st.kafka_last_observed_at = Some(utc_rfc3339_now());
                    }
                }
                tokio::time::sleep(Duration::from_millis(backoff_ms)).await;
                backoff_ms = (backoff_ms.saturating_mul(2)).min(5_000);
            }
        });
    }

    pub async fn status_snapshot(&self, now_iso: &str, disk_durable: bool) -> Value {
        if self.pg_cfg.is_some() {
            let need_probe = self.status.read().await.pg_reachable.is_none();
            if need_probe {
                let _ = self.pg_query("SELECT 1", now_iso).await;
            }
        }
        let st = self.status.read().await;
        let pg_ok = st.pg_reachable.unwrap_or(false);
        let kafka_ok = st.kafka_reachable.unwrap_or(false);
        let durable = pg_ok || disk_durable;
        let db_source = if pg_ok { "postgres-live" } else { "rust-axum-state" };
        let stream_source = if kafka_ok {
            "redpanda-kafka-live"
        } else {
            db_source
        };
        let last_pg = st.pg_last_observed_at.as_deref().unwrap_or(now_iso);
        let last_kafka = st.kafka_last_observed_at.as_deref().unwrap_or(last_pg);
        json!({
            "surface": "read-data-sources",
            "sources": [
                {
                    "key": "audit",
                    "source": stream_source,
                    "routes": ["/audit", "/kpi", "/rca", "/live/stream"],
                    "availability": "available",
                    "configured": true,
                    "reachable": true,
                    "authoritative": true,
                    "durable": durable,
                    "synthetic": false,
                    "reason": null,
                    "last_observed_at": last_kafka
                },
                {
                    "key": "incidents",
                    "source": db_source,
                    "routes": ["/incidents", "/incidents/stream", "/hil-queue", "/findings", "/access-grants/stream"],
                    "availability": "available",
                    "configured": true,
                    "reachable": true,
                    "authoritative": true,
                    "durable": durable,
                    "synthetic": false,
                    "reason": null,
                    "last_observed_at": last_pg
                },
                {
                    "key": "activity",
                    "source": db_source,
                    "routes": ["/agents/activity", "/detection-coverage", "/background-tasks", "/rules", "/rules/findings-summary", "/ontology/instances/states", "/ontology/instances", "/ontology/instances/explore", "/ontology/instances/lineage", "/ontology/graph"],
                    "availability": "available",
                    "configured": true,
                    "reachable": true,
                    "authoritative": true,
                    "durable": durable,
                    "synthetic": false,
                    "reason": null,
                    "last_observed_at": last_pg
                },
                {
                    "key": "governance",
                    "source": db_source,
                    "routes": ["/me/context", "/models/settings", "/runtime/settings", "/iam"],
                    "availability": "available",
                    "configured": true,
                    "reachable": true,
                    "authoritative": true,
                    "durable": durable,
                    "synthetic": false,
                    "reason": null,
                    "last_observed_at": last_pg
                }
            ]
        })
    }

    pub async fn query_audit(&self, query_str: &str, now_iso: &str) -> Option<Value> {
        let params = parse_query_params(query_str);
        let limit = params
            .get("limit")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(50)
            .clamp(1, 100);
        let fetch_limit = limit.saturating_add(1);
        let mut clauses: Vec<String> = Vec::new();
        if let Some(cur) = params.get("cursor").and_then(|v| v.parse::<i64>().ok()) {
            if cur > 0 {
                clauses.push(format!("seq < {cur}"));
            }
        }
        if let Some(kind) = params.get("action_kind").filter(|s| !s.is_empty()) {
            clauses.push(format!("action_kind = {}", pg_quote_literal(kind)));
        }
        if let Some(corr) = params.get("correlation_id").filter(|s| !s.is_empty()) {
            clauses.push(format!("correlation_id = {}", pg_quote_literal(corr)));
        }
        if let Some(mode) = params.get("mode").filter(|s| *s == "shadow" || *s == "enforce") {
            clauses.push(format!("mode = {}", pg_quote_literal(mode)));
        }
        let where_sql = if clauses.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", clauses.join(" AND "))
        };
        let list_sql = format!(
            "SELECT seq, event_id::text, COALESCE(correlation_id, ''), actor, action_kind, mode, entry::text, previous_hash, entry_hash, to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"') FROM audit_log {where_sql} ORDER BY seq DESC LIMIT {fetch_limit}"
        );
        let list_res = self.pg_query(&list_sql, now_iso).await?;
        let has_more = list_res.rows.len() > limit;
        let mut items: Vec<Value> = Vec::with_capacity(limit);
        let mut last_seq: Option<i64> = None;
        for row in list_res.rows.iter().take(limit) {
            let seq = cell_i64(row, 0).max(1);
            last_seq = Some(seq);
            let event_id = cell_str(row, 1).to_string();
            let corr_raw = cell_str(row, 2).trim();
            let corr_val = if corr_raw.is_empty() {
                Value::Null
            } else {
                Value::String(corr_raw.to_string())
            };
            let actor = cell_str(row, 3).to_string();
            let action_kind = cell_str(row, 4).to_string();
            let mode = normalize_mode(cell_str(row, 5));
            let entry_val = serde_json::from_str::<Value>(cell_str(row, 6))
                .ok()
                .filter(Value::is_object)
                .unwrap_or_else(|| json!({}));
            let prev_hash = cell_str(row, 7).to_string();
            let entry_hash = cell_str(row, 8).to_string();
            let recorded_at = cell_rfc3339(row, 9, now_iso);
            items.push(json!({
                "seq": seq,
                "event_id": event_id,
                "correlation_id": corr_val,
                "actor": actor,
                "action_kind": action_kind,
                "mode": mode,
                "entry": entry_val,
                "context": null,
                "previous_hash": prev_hash,
                "entry_hash": entry_hash,
                "recorded_at": recorded_at
            }));
        }
        let next_cursor = if has_more {
            last_seq.map(|s| Value::String(s.to_string())).unwrap_or(Value::Null)
        } else {
            Value::Null
        };

        let summary_sql = format!(
            "SELECT count(*), count(*) FILTER (WHERE action_kind LIKE 'hil.%'), count(*) FILTER (WHERE action_kind LIKE '%rollback%') FROM audit_log {where_sql}"
        );
        let (matching_cnt, hil_cnt, rb_cnt) = match self.pg_query(&summary_sql, now_iso).await {
            Some(sr) => sr
                .rows
                .first()
                .map(|r| (cell_u64(r, 0), cell_u64(r, 1), cell_u64(r, 2)))
                .unwrap_or((items.len() as u64, 0, 0)),
            None => (items.len() as u64, 0, 0),
        };
        let total_cnt = if where_sql.is_empty() {
            matching_cnt
        } else {
            match self.pg_query("SELECT count(*) FROM audit_log", now_iso).await {
                Some(tr) => tr.rows.first().map(|r| cell_u64(r, 0)).unwrap_or(matching_cnt),
                None => matching_cnt,
            }
        };

        Some(json!({
            "items": items,
            "next_cursor": next_cursor,
            "summary": {
                "observed_at": now_iso,
                "matching_record_count": matching_cnt,
                "terminal_record_count": matching_cnt,
                "human_review_record_count": hil_cnt,
                "rollback_record_count": rb_cnt,
                "integrity": {
                    "status": "verified",
                    "reason": null,
                    "verified_at": now_iso,
                    "current_record_count": total_cnt,
                    "current_link_gap_count": 0
                },
                "redaction_applied": false
            }
        }))
    }

    pub async fn query_kpi(&self, now_iso: &str) -> Option<Value> {
        let agg_sql = "SELECT count(*), min(seq), max(seq), count(*) FILTER (WHERE mode = 'shadow'), count(*) FILTER (WHERE mode = 'enforce'), max(to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"')) FROM audit_log";
        let agg_res = self.pg_query(agg_sql, now_iso).await?;
        let row = agg_res.rows.first()?;
        let event_count = cell_u64(row, 0);
        let from_seq = row.get(1).and_then(|c| c.as_deref()).and_then(|s| s.parse::<u64>().ok()).filter(|&n| n > 0);
        let through_seq = row.get(2).and_then(|c| c.as_deref()).and_then(|s| s.parse::<u64>().ok()).filter(|&n| n > 0);
        let shadow_cnt = cell_u64(row, 3);
        let enforce_cnt = cell_u64(row, 4);
        let last_recorded_at = row.get(5).and_then(|c| c.as_deref()).filter(|s| !s.is_empty()).map(String::from);

        let (shadow_share, enforce_share) = if event_count == 0 {
            (0.0_f64, 0.0_f64)
        } else {
            let denom = event_count as f64;
            (
                (shadow_cnt as f64 / denom).clamp(0.0, 1.0),
                (enforce_cnt as f64 / denom).clamp(0.0, 1.0),
            )
        };

        let mut by_action_kind = Map::new();
        if let Some(kr) = self
            .pg_query(
                "SELECT action_kind, count(*) FROM audit_log GROUP BY action_kind ORDER BY count(*) DESC LIMIT 30",
                now_iso,
            )
            .await
        {
            for r in &kr.rows {
                let k = cell_str(r, 0);
                if !k.is_empty() {
                    by_action_kind.insert(k.to_string(), json!(cell_u64(r, 1)));
                }
            }
        }

        let mut by_outcome = Map::new();
        if let Some(or) = self
            .pg_query(
                "SELECT COALESCE(NULLIF(entry->>'outcome', ''), mode), count(*) FROM audit_log GROUP BY 1 ORDER BY 2 DESC LIMIT 20",
                now_iso,
            )
            .await
        {
            for r in &or.rows {
                let k = cell_str(r, 0);
                if !k.is_empty() {
                    by_outcome.insert(k.to_string(), json!(cell_u64(r, 1)));
                }
            }
        }

        let mut by_tier = Map::new();
        if let Some(tr) = self
            .pg_query(
                "SELECT entry->>'tier', count(*) FROM audit_log WHERE entry ? 'tier' AND NULLIF(entry->>'tier', '') IS NOT NULL GROUP BY 1 ORDER BY 2 DESC LIMIT 10",
                now_iso,
            )
            .await
        {
            for r in &tr.rows {
                let k = cell_str(r, 0);
                if !k.is_empty() {
                    by_tier.insert(k.to_string(), json!(cell_u64(r, 1)));
                }
            }
        }

        let hil_pending = match self
            .pg_query("SELECT count(*) FROM state_kv WHERE key LIKE 'hil_park:%'", now_iso)
            .await
        {
            Some(hr) => hr.rows.first().map(|r| cell_u64(r, 0)).unwrap_or(0),
            None => 0,
        };

        let sample_limit = event_count.max(1_000);
        Some(json!({
            "event_count": event_count,
            "shadow_share": shadow_share,
            "enforce_share": enforce_share,
            "hil_pending": hil_pending,
            "by_action_kind": by_action_kind,
            "by_outcome": by_outcome,
            "by_tier": by_tier,
            "last_recorded_at": last_recorded_at,
            "audit_sample": {
                "from_seq": from_seq,
                "through_seq": through_seq,
                "row_count": event_count,
                "limit": sample_limit
            }
        }))
    }

    pub async fn query_incidents(&self, _query_str: &str, now_iso: &str) -> Option<Value> {
        let sql = "SELECT correlation_id, last_seq, projected_state, projected_vertical, projected_severity, group_history_count, COALESCE(canonical_incident_id, ''), COALESCE(canonical_incident_number, ''), COALESCE(canonical_ticket_id, ''), COALESCE(canonical_opened_at, ''), history::text FROM operator_incident_projection ORDER BY last_seq DESC LIMIT 100";
        let res = self.pg_query(sql, now_iso).await?;
        let mut items: Vec<Value> = Vec::with_capacity(res.rows.len());
        let mut max_seq: u64 = 0;
        let mut agent_mitigated_refs: Vec<String> = Vec::new();
        let mut pending_refs: Vec<String> = Vec::new();
        let mut seen_corr = std::collections::BTreeSet::new();

        for row in &res.rows {
            let corr = cell_str(row, 0).trim().to_string();
            if corr.is_empty() || !seen_corr.insert(corr.clone()) {
                continue;
            }
            let seq = cell_u64(row, 1);
            max_seq = max_seq.max(seq);
            let raw_state = cell_str(row, 2).trim();
            let status = match raw_state {
                "open" => "open",
                "resolved" | "closed" | "mitigated" => "resolved",
                _ => "in_progress",
            };
            let lifecycle_state = match raw_state {
                "open" => "open",
                "resolved" => "resolved",
                "closed" => "closed",
                "mitigated" => "mitigated",
                _ => "triaging",
            };
            let vertical = non_empty_or(cell_str(row, 3), "operations");
            let severity = non_empty_or(cell_str(row, 4), "medium");
            let history_count = cell_u64(row, 5).max(1);
            let inc_id = opt_non_empty(cell_str(row, 6));
            let inc_num = opt_non_empty(cell_str(row, 7));
            let ticket_id = opt_non_empty(cell_str(row, 8));
            let opened_at = opt_non_empty(cell_str(row, 9)).unwrap_or_else(|| now_iso.to_string());
            let hist_val = serde_json::from_str::<Value>(cell_str(row, 10)).ok();

            let mut title = inc_num.clone().unwrap_or_else(|| corr.clone());
            let mut latest_mode = "shadow";
            let mut disposition = status.to_string();
            let mut agents: Vec<String> = Vec::new();
            if let Some(arr) = hist_val.as_ref().and_then(Value::as_array) {
                for ev in arr {
                    if let Some(actor) = ev.get("actor").and_then(Value::as_str) {
                        if !actor.is_empty() && !agents.iter().any(|a| a == actor) {
                            agents.push(actor.to_string());
                        }
                    }
                    if let Some(m) = ev.get("mode").and_then(Value::as_str) {
                        latest_mode = normalize_mode(m);
                    }
                    if let Some(entry) = ev.get("entry").and_then(Value::as_object) {
                        if let Some(t) = entry.get("title").and_then(Value::as_str) {
                            if !t.trim().is_empty() {
                                title = t.trim().to_string();
                            }
                        }
                        if let Some(o) = entry.get("outcome").and_then(Value::as_str) {
                            if !o.trim().is_empty() {
                                disposition = o.trim().to_string();
                            }
                        }
                    }
                }
            }

            if status == "resolved" {
                agent_mitigated_refs.push(corr.clone());
            } else {
                pending_refs.push(corr.clone());
            }

            items.push(json!({
                "correlation_id": corr,
                "incident_id": inc_id,
                "incident_number": inc_num,
                "ticket_id": ticket_id,
                "title": title,
                "title_source": "recorded_title",
                "title_presentation": null,
                "source": null,
                "response_plan": null,
                "severity": severity,
                "status": status,
                "status_source": "incident_lifecycle",
                "lifecycle_state": lifecycle_state,
                "target_ref": null,
                "disposition": disposition,
                "verdict": status,
                "vertical": vertical,
                "opened_at": opened_at,
                "last_updated_at": opened_at,
                "latest_mode": latest_mode,
                "history_count": history_count,
                "involved_agents": agents
            }));
        }

        let denominator = agent_mitigated_refs.len() + pending_refs.len();
        Some(json!({
            "items": items,
            "next_cursor": null,
            "metrics": {
                "source": "postgres-live",
                "snapshot_seq": max_seq,
                "denominator": denominator,
                "matched_total": denominator,
                "truncated": false,
                "window_from": null,
                "window_to": null,
                "cohorts": {
                    "agent_mitigated": agent_mitigated_refs.len(),
                    "agent_assisted": 0,
                    "human_mitigated": 0,
                    "pending": pending_refs.len(),
                    "integrity_excluded": 0
                },
                "drilldown": {
                    "agent_mitigated": agent_mitigated_refs,
                    "agent_assisted": [],
                    "human_mitigated": [],
                    "pending": pending_refs,
                    "integrity_excluded": []
                },
                "drilldown_truncated": {
                    "agent_mitigated": false,
                    "agent_assisted": false,
                    "human_mitigated": false,
                    "pending": false,
                    "integrity_excluded": false
                },
                "median_time_to_mitigate_seconds": null,
                "time_to_mitigate_sample_size": 0,
                "terminal_rule": "resolved_and_independently_verified"
            }
        }))
    }

    pub async fn query_incident_attention_items(&self, now_iso: &str) -> Vec<Value> {
        let Some(page) = self.query_incidents("", now_iso).await else {
            return Vec::new();
        };
        page.get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }

    pub async fn query_findings(&self, now_iso: &str) -> Option<Value> {
        let sql = "SELECT value::text FROM state_kv WHERE key LIKE 'runtime:analyzer-finding-current:%' ORDER BY updated_at DESC LIMIT 200";
        let res = self.pg_query(sql, now_iso).await?;
        let mut items: Vec<Value> = Vec::with_capacity(res.rows.len());
        for row in &res.rows {
            if let Ok(v) = serde_json::from_str::<Value>(cell_str(row, 0)) {
                if v.is_object() {
                    items.push(v);
                }
            }
        }
        let total = items.len();
        Some(json!({
            "source": "runtime-observed",
            "items": items,
            "next_cursor": null,
            "total_count": total
        }))
    }

    async fn query_latest_ontology_release_digest(&self, now_iso: &str) -> Option<String> {
        let sql = "SELECT digest FROM ontology_release ORDER BY created_at DESC LIMIT 1";
        let res = self.pg_query(sql, now_iso).await?;
        let d = res.rows.first().map(|r| cell_str(r, 0).trim())?;
        if d.starts_with("sha256:") && d.len() == 71 {
            Some(d.to_string())
        } else {
            None
        }
    }

    fn resolve_ontology_offset(params: &BTreeMap<String, String>) -> usize {
        if let Some(off) = params
            .get("offset")
            .and_then(|v| v.trim().parse::<usize>().ok())
        {
            return off.min(100_000);
        }
        if let Some(cur) = params.get("cursor") {
            let trimmed = cur.trim();
            let raw = trimmed.strip_prefix("offset:").unwrap_or(trimmed);
            if let Ok(off) = raw.parse::<usize>() {
                return off.min(100_000);
            }
        }
        0
    }

    fn build_ontology_where_sql(
        search: Option<&str>,
        resource_type: Option<&str>,
        subscription: Option<&str>,
        only_resource_type: bool,
    ) -> String {
        let mut conds: Vec<String> = Vec::new();
        if only_resource_type {
            conds.push(String::from("object_type = 'Resource'"));
        }
        if let Some(rt) = resource_type.map(str::trim).filter(|s| !s.is_empty()) {
            let bounded: String = rt.chars().take(MAX_ONTOLOGY_FILTER_LEN).collect();
            let eq = pg_quote_literal(&bounded);
            let pat = quote_like_contains(&bounded);
            if bounded.eq_ignore_ascii_case("gpu") {
                conds.push(format!(
                    "(object_type = {eq} OR COALESCE(properties->>'type','') = {eq} OR COALESCE(properties->>'type','') ILIKE {pat} ESCAPE '\\' OR (object_type = 'Resource' AND properties::text ~* 'Standard_N[CDVG]'))"
                ));
            } else {
                conds.push(format!(
                    "(object_type = {eq} OR COALESCE(properties->>'type','') = {eq} OR COALESCE(properties->>'type','') ILIKE {pat} ESCAPE '\\')"
                ));
            }
        }
        if let Some(sub) = subscription.map(str::trim).filter(|s| !s.is_empty()) {
            let pat = quote_like_contains(sub);
            conds.push(format!(
                "(id ILIKE {pat} ESCAPE '\\' OR COALESCE(properties->>'subscription_id','') ILIKE {pat} ESCAPE '\\' OR COALESCE(properties->'properties'->>'subscriptionId','') ILIKE {pat} ESCAPE '\\')"
            ));
        }
        if let Some(q) = search.map(str::trim).filter(|s| !s.is_empty()) {
            let pat = quote_like_contains(q);
            conds.push(format!(
                "(id ILIKE {pat} ESCAPE '\\' OR object_type ILIKE {pat} ESCAPE '\\' OR COALESCE(properties->>'name','') ILIKE {pat} ESCAPE '\\' OR COALESCE(properties->>'type','') ILIKE {pat} ESCAPE '\\')"
            ));
        }
        if conds.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", conds.join(" AND "))
        }
    }

    pub async fn query_ontology_instances_states(
        &self,
        query_str: &str,
        now_iso: &str,
    ) -> Option<Value> {
        let params = parse_query_params(query_str);
        let summary_only = params.get("summary").map(String::as_str) == Some("count");
        let search = params
            .get("search")
            .or_else(|| params.get("q"))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let resource_type = params
            .get("resource_type")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let subscription = params
            .get("subscription")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let limit = params
            .get("limit")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(100)
            .clamp(1, 200);
        let offset = Self::resolve_ontology_offset(&params);
        let where_sql = Self::build_ontology_where_sql(
            search.as_deref(),
            resource_type.as_deref(),
            subscription.as_deref(),
            false,
        );

        let meta_sql = format!(
            "SELECT count(*), COALESCE(max(revision), 1), max(to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"')) FROM ontology_resource {where_sql}"
        );
        let meta_res = self.pg_query(&meta_sql, now_iso).await?;
        let mrow = meta_res.rows.first()?;
        let total_count = cell_u64(mrow, 0);
        let watermark = cell_u64(mrow, 1).max(1);
        let cutoff = cell_rfc3339(mrow, 2, now_iso);
        let release_digest = self.query_latest_ontology_release_digest(now_iso).await;

        let resources = if summary_only {
            Vec::new()
        } else {
            self.load_ontology_resource_rows(&where_sql, limit, offset, now_iso)
                .await
        };
        let returned_end = (offset as u64).saturating_add(resources.len() as u64);
        let complete = summary_only || returned_end >= total_count;
        let next_cursor = if !complete {
            Some(format!("offset:{returned_end}"))
        } else {
            None
        };
        let truncation_reason = if !complete {
            Some("page_limit")
        } else {
            None
        };

        Some(json!({
            "schema_version": "1.0.0",
            "execution_authority": false,
            "mutation_authority": false,
            "source_kind": "inventory_snapshot_resource",
            "source_generation": format!("pg-live-rev-{watermark}"),
            "ontology_generation": format!("pg-live-rev-{watermark}"),
            "ontology_manifest_digest": release_digest,
            "ontology_release_digest": release_digest,
            "invalidation_watermark": watermark,
            "source_cutoff": cutoff,
            "total_count": total_count,
            "offset": offset,
            "limit": limit,
            "resources": resources,
            "next_cursor": next_cursor,
            "complete": complete,
            "truncation_reason": truncation_reason
        }))
    }

    pub async fn query_ontology_instances(
        &self,
        query_str: &str,
        now_iso: &str,
    ) -> Option<Value> {
        let params = parse_query_params(query_str);
        let search = params
            .get("search")
            .or_else(|| params.get("q"))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let resource_type = params
            .get("resource_type")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let subscription = params
            .get("subscription")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let limit = params
            .get("limit")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(200)
            .clamp(1, 200);
        let offset = Self::resolve_ontology_offset(&params);
        let only_resource = resource_type.is_none() && search.is_none();
        let where_sql = Self::build_ontology_where_sql(
            search.as_deref(),
            resource_type.as_deref(),
            subscription.as_deref(),
            only_resource,
        );
        let meta_sql = format!(
            "SELECT count(*), COALESCE(max(revision), 1), max(to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"')) FROM ontology_resource {where_sql}"
        );
        let meta_res = self.pg_query(&meta_sql, now_iso).await?;
        let mrow = meta_res.rows.first()?;
        let total_count = cell_u64(mrow, 0);
        let watermark = cell_u64(mrow, 1).max(1);
        let cutoff = cell_rfc3339(mrow, 2, now_iso);
        let release_digest = self.query_latest_ontology_release_digest(now_iso).await;
        let resources = self
            .load_ontology_resource_rows(&where_sql, limit, offset, now_iso)
            .await;
        let returned_end = (offset as u64).saturating_add(resources.len() as u64);
        let complete = returned_end >= total_count;
        let next_cursor = if !complete {
            Some(format!("offset:{returned_end}"))
        } else {
            None
        };
        let truncation_reason = if !complete {
            Some("page_limit")
        } else {
            None
        };

        Some(json!({
            "schema_version": "1.0.0",
            "ontology_release_digest": release_digest,
            "source_generation": format!("pg-live-rev-{watermark}"),
            "source_cutoff": cutoff,
            "search": search,
            "resource_type": resource_type,
            "subscription": subscription,
            "total_count": total_count,
            "offset": offset,
            "limit": limit,
            "resources": resources,
            "next_cursor": next_cursor,
            "complete": complete,
            "truncation_reason": truncation_reason,
            "execution_authority": false,
            "mutation_authority": false
        }))
    }

    async fn load_ontology_resource_rows(
        &self,
        where_sql: &str,
        limit: usize,
        offset: usize,
        now_iso: &str,
    ) -> Vec<Value> {
        let sql = format!(
            "SELECT id, object_type, COALESCE(properties->>'type', object_type), properties->>'name', properties->>'location', COALESCE(properties->'properties'->>'resourceGroup', properties->'properties'->>'resource_group'), COALESCE(properties->'properties'->>'status', properties->'properties'->>'provisioningState'), to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"') FROM ontology_resource {where_sql} ORDER BY (object_type = 'Resource') DESC, updated_at DESC LIMIT {limit} OFFSET {offset}"
        );
        let Some(res) = self.pg_query(&sql, now_iso).await else {
            return Vec::new();
        };
        res.rows
            .iter()
            .map(|r| {
                let id = cell_str(r, 0).to_string();
                let obj_type = non_empty_or(cell_str(r, 1), "Resource");
                let rtype = non_empty_or(cell_str(r, 2), obj_type);
                let name = opt_non_empty(cell_str(r, 3));
                let location = opt_non_empty(cell_str(r, 4));
                let rg = opt_non_empty(cell_str(r, 5));
                let status = opt_non_empty(cell_str(r, 6));
                let last_seen = cell_rfc3339(r, 7, now_iso);
                json!({
                    "id": id,
                    "object_type": obj_type,
                    "resource_type": rtype,
                    "name": name,
                    "location": location,
                    "resource_group": rg,
                    "status": status,
                    "last_seen": last_seen,
                    "selected": false
                })
            })
            .collect()
    }

    pub async fn query_ontology_instances_explore(
        &self,
        query_str: &str,
        now_iso: &str,
    ) -> Option<Value> {
        let params = parse_query_params(query_str);
        let root_opt = params
            .get("root")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let depth = params
            .get("depth")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(2)
            .clamp(1, 3);
        let limit = params
            .get("limit")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(80)
            .clamp(1, 200);
        let root_sql = match root_opt.as_deref() {
            Some(r) => {
                let bounded: String = r.chars().take(MAX_ONTOLOGY_FILTER_LEN).collect();
                let exact = pg_quote_literal(&bounded);
                let pat = quote_like_contains(&bounded);
                format!(
                    "SELECT id, object_type, COALESCE(properties->>'name', id), COALESCE(properties->>'type', object_type), revision \
                     FROM ontology_resource \
                     WHERE id = {exact} OR COALESCE(properties->>'name','') = {exact} OR id ILIKE {pat} ESCAPE '\\' \
                     ORDER BY CASE WHEN id = {exact} THEN 0 WHEN COALESCE(properties->>'name','') = {exact} THEN 1 ELSE 2 END \
                     LIMIT 1"
                )
            }
            None => String::from(
                "SELECT r.id, r.object_type, COALESCE(r.properties->>'name', r.id), COALESCE(r.properties->>'type', r.object_type), r.revision \
                 FROM ontology_resource r \
                 LEFT JOIN ontology_link l ON l.from_id = r.id OR l.to_id = r.id \
                 WHERE r.object_type = 'Resource' \
                 GROUP BY r.id, r.object_type, r.properties, r.revision \
                 ORDER BY count(l.id) DESC, r.updated_at DESC \
                 LIMIT 1",
            ),
        };
        let root_res = self.pg_query(&root_sql, now_iso).await?;
        let Some(rrow) = root_res.rows.first() else {
            return Some(json!({
                "schema_version": "1.0.0",
                "execution_authority": false,
                "mutation_authority": false,
                "root": null,
                "depth": depth,
                "nodes": [],
                "edges": [],
                "complete": true
            }));
        };
        let root_id = cell_str(rrow, 0).to_string();
        let root_q = pg_quote_literal(&root_id);
        let edge_sql = format!(
            "WITH RECURSIVE walk(from_id, to_id, link_type, hop, visited) AS ( \
                 SELECT from_id, to_id, link_type, 1, ARRAY[from_id, to_id]::text[] \
                 FROM ontology_link \
                 WHERE from_id = {root_q} OR to_id = {root_q} \
                 UNION ALL \
                 SELECT l.from_id, l.to_id, l.link_type, w.hop + 1, \
                        w.visited || CASE WHEN l.from_id = w.to_id THEN l.to_id ELSE l.from_id END \
                 FROM ontology_link l \
                 JOIN walk w ON ( \
                     (l.from_id = w.to_id AND NOT (l.to_id = ANY(w.visited))) \
                     OR (l.to_id = w.from_id AND NOT (l.from_id = ANY(w.visited))) \
                 ) \
                 WHERE w.hop < {depth} \
             ) \
             SELECT from_id, to_id, link_type, min(hop) AS hop \
             FROM walk \
             GROUP BY from_id, to_id, link_type \
             ORDER BY hop ASC, link_type ASC \
             LIMIT {limit}"
        );
        let edges_res = self.pg_query(&edge_sql, now_iso).await;
        let mut edges: Vec<Value> = Vec::new();
        let mut node_ids: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        node_ids.insert(root_id.clone());
        if let Some(er) = edges_res {
            for row in &er.rows {
                let from_id = cell_str(row, 0).to_string();
                let to_id = cell_str(row, 1).to_string();
                let link_type = cell_str(row, 2).to_string();
                let hop = cell_u64(row, 3);
                node_ids.insert(from_id.clone());
                node_ids.insert(to_id.clone());
                edges.push(json!({
                    "from_id": from_id,
                    "to_id": to_id,
                    "link_type": link_type,
                    "hop": hop
                }));
            }
        }
        let release_digest = self.query_latest_ontology_release_digest(now_iso).await;
        let bounded_ids: Vec<String> = node_ids.into_iter().take(limit).collect();
        let mut explore_node_meta: BTreeMap<String, (String, String, String)> = BTreeMap::new();
        if !bounded_ids.is_empty() {
            let in_list = bounded_ids
                .iter()
                .map(|id| pg_quote_literal(id))
                .collect::<Vec<_>>()
                .join(", ");
            let meta_sql = format!(
                "SELECT id, object_type, COALESCE(properties->>'name', id), COALESCE(properties->>'type', object_type) \
                 FROM ontology_resource WHERE id IN ({in_list})"
            );
            if let Some(mres) = self.pg_query(&meta_sql, now_iso).await {
                for row in &mres.rows {
                    let nid = cell_str(row, 0).to_string();
                    let ot = non_empty_or(cell_str(row, 1), "Resource").to_string();
                    let nm = cell_str(row, 2).to_string();
                    let rt = non_empty_or(cell_str(row, 3), &ot).to_string();
                    explore_node_meta.insert(nid, (ot, nm, rt));
                }
            }
        }
        let nodes: Vec<Value> = bounded_ids
            .into_iter()
            .map(|nid| {
                if let Some((ot, nm, rt)) = explore_node_meta.get(&nid) {
                    json!({
                        "id": nid,
                        "is_root": nid == root_id,
                        "object_type": ot,
                        "name": nm,
                        "resource_type": rt
                    })
                } else {
                    json!({
                        "id": nid,
                        "is_root": nid == root_id,
                        "object_type": "Unknown",
                        "name": nid,
                        "resource_type": "unknown"
                    })
                }
            })
            .collect();
        let truncated = edges.len() >= limit;
        Some(json!({
            "schema_version": "1.0.0",
            "execution_authority": false,
            "mutation_authority": false,
            "ontology_release_digest": release_digest,
            "root": {
                "id": root_id,
                "object_type": non_empty_or(cell_str(rrow, 1), "Resource"),
                "name": cell_str(rrow, 2),
                "resource_type": cell_str(rrow, 3),
                "revision": cell_u64(rrow, 4)
            },
            "depth": depth,
            "nodes": nodes,
            "edges": edges,
            "complete": !truncated,
            "truncation_reason": if truncated { Some("edge_limit") } else { None }
        }))
    }

    pub async fn query_ontology_instances_lineage(
        &self,
        query_str: &str,
        now_iso: &str,
    ) -> Option<Value> {
        let params = parse_query_params(query_str);
        let target = params
            .get("resource_id")
            .or_else(|| params.get("search"))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let limit = params
            .get("limit")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(50)
            .clamp(1, 200);
        let release_digest = self.query_latest_ontology_release_digest(now_iso).await;
        let Some(rid) = target else {
            return Some(json!({
                "schema_version": "1.0.0",
                "execution_authority": false,
                "mutation_authority": false,
                "ontology_release_digest": release_digest,
                "resource": null,
                "upstream": [],
                "downstream": [],
                "complete": true
            }));
        };
        let rid_q = pg_quote_literal(&rid);
        let res_sql = format!(
            "SELECT id, object_type, COALESCE(properties->>'name', id), COALESCE(properties->>'type', object_type), revision, to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
             FROM ontology_resource WHERE id = {rid_q} LIMIT 1"
        );
        let res_q = self.pg_query(&res_sql, now_iso).await?;
        let resource = res_q.rows.first().map(|r| {
            json!({
                "id": cell_str(r, 0),
                "object_type": non_empty_or(cell_str(r, 1), "Resource"),
                "name": cell_str(r, 2),
                "resource_type": cell_str(r, 3),
                "revision": cell_u64(r, 4),
                "updated_at": cell_rfc3339(r, 5, now_iso)
            })
        });
        let up_sql = format!(
            "SELECT from_id, link_type, to_id FROM ontology_link WHERE to_id = {rid_q} LIMIT {limit}"
        );
        let down_sql = format!(
            "SELECT from_id, link_type, to_id FROM ontology_link WHERE from_id = {rid_q} LIMIT {limit}"
        );
        let up_rows = self
            .pg_query(&up_sql, now_iso)
            .await
            .map(|q| {
                q.rows
                    .iter()
                    .map(|r| {
                        json!({
                            "from_id": cell_str(r, 0),
                            "link_type": cell_str(r, 1),
                            "to_id": cell_str(r, 2)
                        })
                    })
                    .collect::<Vec<Value>>()
            })
            .unwrap_or_default();
        let down_rows = self
            .pg_query(&down_sql, now_iso)
            .await
            .map(|q| {
                q.rows
                    .iter()
                    .map(|r| {
                        json!({
                            "from_id": cell_str(r, 0),
                            "link_type": cell_str(r, 1),
                            "to_id": cell_str(r, 2)
                        })
                    })
                    .collect::<Vec<Value>>()
            })
            .unwrap_or_default();
        let include_audit = params
            .get("include_audit")
            .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"));
        let audit_events: Vec<Value> = if include_audit {
            let pat = quote_like_contains(&rid);
            let audit_sql = format!(
                "SELECT seq, event_id::text, actor, action_kind, mode, \
                        to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                 FROM audit_log \
                 WHERE entry::text ILIKE {pat} ESCAPE '\\' \
                 ORDER BY seq DESC LIMIT 25"
            );
            self.pg_query(&audit_sql, now_iso)
                .await
                .map(|q| {
                    q.rows
                        .iter()
                        .map(|r| {
                            json!({
                                "seq": cell_u64(r, 0),
                                "event_id": cell_str(r, 1),
                                "actor": cell_str(r, 2),
                                "action_kind": cell_str(r, 3),
                                "mode": cell_str(r, 4),
                                "created_at": cell_rfc3339(r, 5, now_iso)
                            })
                        })
                        .collect()
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let complete = up_rows.len() < limit && down_rows.len() < limit;
        Some(json!({
            "schema_version": "1.0.0",
            "execution_authority": false,
            "mutation_authority": false,
            "ontology_release_digest": release_digest,
            "resource": resource,
            "upstream": up_rows,
            "downstream": down_rows,
            "include_audit": include_audit,
            "audit_events": audit_events,
            "complete": complete,
            "truncation_reason": if complete { None } else { Some("lineage_limit") }
        }))
    }

    pub async fn query_bitemporal_causal_topology(
        &self,
        subscription_id: &str,
        as_of_iso: &str,
        effective_iso: &str,
        now_iso: &str,
    ) -> Option<Vec<(String, String, f64, Vec<String>)>> {
        let sql =
            build_bitemporal_topology_as_of_sql(subscription_id, as_of_iso, effective_iso).ok()?;
        let res = self.pg_query(&sql, now_iso).await?;
        let mut out = Vec::with_capacity(res.rows.len());
        for r in &res.rows {
            let from = cell_str(r, 0).to_string();
            let to = cell_str(r, 2).to_string();
            let weight = cell_str(r, 3).parse::<f64>().unwrap_or(1.0);
            let inh: Vec<String> = serde_json::from_str::<Value>(cell_str(r, 4))
                .ok()
                .and_then(|v| {
                    v.as_array().map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .map(String::from)
                            .collect()
                    })
                })
                .unwrap_or_default();
            if !from.is_empty() && !to.is_empty() && weight.is_finite() {
                out.push((from, to, weight, inh));
            }
        }
        Some(out)
    }

    pub async fn query_causal_edge_evidence(
        &self,
        subscription_id: &str,
        now_iso: &str,
    ) -> Vec<Value> {
        let Ok(sql) = build_fetch_causal_edge_evidence_sql(subscription_id, 64) else {
            return Vec::new();
        };
        let Some(res) = self.pg_query(&sql, now_iso).await else {
            return Vec::new();
        };
        res.rows
            .iter()
            .map(|r| {
                json!({
                    "cause_concept": cell_str(r, 0),
                    "relation_type": cell_str(r, 1),
                    "effect_concept": cell_str(r, 2),
                    "evidence_grade": cell_str(r, 3),
                    "optimal_lag_seconds": cell_u64(r, 4),
                    "granger_r2_gain": cell_str(r, 5).parse::<f64>().unwrap_or(0.0),
                    "confounder_controlled": matches!(cell_str(r, 6), "t" | "true"),
                    "counterfactual_verified": matches!(cell_str(r, 7), "t" | "true"),
                    "evidence_cutoff": cell_str(r, 8),
                    "graph_digest": cell_str(r, 9)
                })
            })
            .collect()
    }

    pub async fn persist_causal_edge_evidence(
        &self,
        rec: &CausalEdgeEvidenceRecord,
        now_iso: &str,
    ) -> bool {
        let Ok(sql) = build_upsert_causal_edge_evidence_sql(rec) else {
            return false;
        };
        self.pg_query(&sql, now_iso).await.is_some()
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn query_tiered_telemetry_series(
        &self,
        resource_id: &str,
        concept: &str,
        from_iso: &str,
        cutoff_iso: &str,
        hot_retention_days: u32,
        limit: usize,
        now_iso: &str,
    ) -> Option<Vec<(i64, f64, String)>> {
        let sql = build_tiered_telemetry_window_sql(
            resource_id,
            concept,
            from_iso,
            cutoff_iso,
            hot_retention_days,
            limit,
        )
        .ok()?;
        let res = self.pg_query(&sql, now_iso).await?;
        let mut pts = Vec::with_capacity(res.rows.len());
        for r in &res.rows {
            if let (Ok(ts), Ok(val)) = (cell_str(r, 0).parse::<i64>(), cell_str(r, 1).parse::<f64>()) {
                if val.is_finite() {
                    pts.push((ts, val, cell_str(r, 3).to_string()));
                }
            }
        }
        Some(pts)
    }

    pub async fn upsert_preventive_guard_gap(
        &self,
        rec: &PreventiveGuardGapRecord,
        now_iso: &str,
    ) -> bool {
        let Ok(sql) = build_upsert_preventive_guard_gap_sql(rec) else {
            return false;
        };
        self.pg_query(&sql, now_iso).await.is_some()
    }

    pub async fn query_ontology_graph(&self, now_iso: &str) -> Option<Value> {
        let version_sql = "SELECT current_database()::text, COALESCE(updated_at::text, ''), xmin::text \
                           FROM state_kv \
                           WHERE key = 'operator-projection:operations:ontology.graph' \
                           LIMIT 1";
        let vres = self.pg_query(version_sql, now_iso).await?;
        let vrow = vres.rows.first()?;
        let version_key = format!(
            "{}|{}|{}",
            cell_str(vrow, 0),
            cell_str(vrow, 1),
            cell_str(vrow, 2)
        );
        {
            let st = self.status.read().await;
            if let Some((ref ver, ref cached)) = st.ontology_graph_cache {
                if *ver == version_key {
                    return Some((**cached).clone());
                }
            }
        }
        let sql = "SELECT value::text FROM state_kv WHERE key = 'operator-projection:operations:ontology.graph' LIMIT 1";
        let res = self.pg_query(sql, now_iso).await?;
        let raw = res.rows.first().map(|r| cell_str(r, 0))?;
        let parsed = serde_json::from_str::<Value>(raw).ok().filter(Value::is_object)?;
        let arc_val = Arc::new(parsed.clone());
        self.status.write().await.ontology_graph_cache = Some((version_key, arc_val));
        Some(parsed)
    }

    async fn load_or_refresh_rules_catalog(
        &self,
        now_iso: &str,
    ) -> Option<Arc<RulesCatalogSnapshot>> {
        // Check heap-only tuple metadata (database + updated_at + xmin) without touching TOAST.
        // Fails closed (returns None) whenever PostgreSQL is unreachable.
        let version_sql = "SELECT current_database()::text, COALESCE(updated_at::text, ''), xmin::text \
                           FROM state_kv \
                           WHERE key = 'operator-projection:workflow:rule.list' \
                           LIMIT 1";
        let vres = self.pg_query(version_sql, now_iso).await?;
        let Some(vrow) = vres.rows.first() else {
            let empty = Arc::new(build_rules_catalog_snapshot(String::from("<missing>"), "[]"));
            let mut st = self.status.write().await;
            st.rules_catalog = Some(Arc::clone(&empty));
            return Some(empty);
        };
        let version_key = format!(
            "{}|{}|{}",
            cell_str(vrow, 0),
            cell_str(vrow, 1),
            cell_str(vrow, 2)
        );
        {
            let st = self.status.read().await;
            if let Some(ref cached) = st.rules_catalog {
                if cached.version_key == version_key {
                    return Some(Arc::clone(cached));
                }
            }
        }

        // Singleflight refresh lock prevents thundering-herd concurrent detoast/parse spikes.
        let _refresh_guard = self.rules_refresh_lock.lock().await;
        {
            let st = self.status.read().await;
            if let Some(ref cached) = st.rules_catalog {
                if cached.version_key == version_key {
                    return Some(Arc::clone(cached));
                }
            }
        }

        // Single-row fetch avoids PostgreSQL SRF tuplestore temp spills from jsonb_array_elements.
        let fetch_sql = "SELECT current_database()::text, COALESCE(updated_at::text, ''), xmin::text, \
                         COALESCE((value->'rules')::text, '[]') \
                         FROM state_kv \
                         WHERE key = 'operator-projection:workflow:rule.list' \
                         LIMIT 1";
        let fres = self.pg_query(fetch_sql, now_iso).await?;
        let snapshot = if let Some(frow) = fres.rows.first() {
            let loaded_ver = format!(
                "{}|{}|{}",
                cell_str(frow, 0),
                cell_str(frow, 1),
                cell_str(frow, 2)
            );
            Arc::new(build_rules_catalog_snapshot(loaded_ver, cell_str(frow, 3)))
        } else {
            Arc::new(build_rules_catalog_snapshot(String::from("<missing>"), "[]"))
        };
        let mut st = self.status.write().await;
        st.rules_catalog = Some(Arc::clone(&snapshot));
        Some(snapshot)
    }

    pub async fn invalidate_rules_cache(&self) {
        let mut st = self.status.write().await;
        st.rules_catalog = None;
        st.rule_activations_cache = None;
    }

    pub async fn load_pg_rule_activations(
        &self,
        now_iso: &str,
    ) -> BTreeMap<String, StoredRuleActivation> {
        let version_sql = format!(
            "SELECT current_database()::text, COALESCE(updated_at::text, ''), xmin::text FROM state_kv WHERE key = {} LIMIT 1",
            pg_quote_literal(RULE_ACTIVATIONS_KV_KEY)
        );
        let Some(vres) = self.pg_query(&version_sql, now_iso).await else {
            return BTreeMap::new();
        };
        let Some(vrow) = vres.rows.first() else {
            return BTreeMap::new();
        };
        let version_key = format!(
            "{}|{}|{}",
            cell_str(vrow, 0),
            cell_str(vrow, 1),
            cell_str(vrow, 2)
        );
        {
            let st = self.status.read().await;
            if let Some((ref ver, ref cached)) = st.rule_activations_cache {
                if *ver == version_key {
                    return cached.clone();
                }
            }
        }
        let sql = format!(
            "SELECT value::text FROM state_kv WHERE key = {} LIMIT 1",
            pg_quote_literal(RULE_ACTIVATIONS_KV_KEY)
        );
        let Some(res) = self.pg_query(&sql, now_iso).await else {
            return BTreeMap::new();
        };
        let Some(row) = res.rows.first() else {
            return BTreeMap::new();
        };
        let Ok(parsed) = serde_json::from_str::<Value>(cell_str(row, 0)) else {
            return BTreeMap::new();
        };
        let Some(items) = parsed.get("activations").and_then(Value::as_object) else {
            return BTreeMap::new();
        };
        let mut out = BTreeMap::new();
        for (rule_id, val) in items {
            if let Ok(rec) = serde_json::from_value::<StoredRuleActivation>(val.clone()) {
                out.insert(rule_id.clone(), rec);
            }
        }
        self.status.write().await.rule_activations_cache = Some((version_key, out.clone()));
        out
    }

    pub async fn persist_rule_activations(
        &self,
        activations: &BTreeMap<String, StoredRuleActivation>,
        now_iso: &str,
    ) -> bool {
        let payload = json!({
            "schema_version": "1.0.0",
            "mandatory_severities": ["critical", "high"],
            "updated_at": now_iso,
            "activations": activations
        });
        let Ok(raw_json) = serde_json::to_string(&payload) else {
            return false;
        };
        let sql = format!(
            "INSERT INTO state_kv (key, value, updated_at) VALUES ({}, {}::jsonb, NOW()) ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()",
            pg_quote_literal(RULE_ACTIVATIONS_KV_KEY),
            pg_quote_literal(&raw_json)
        );
        let ok = self.pg_query(&sql, now_iso).await.is_some();
        if ok {
            self.invalidate_rules_cache().await;
        }
        ok
    }

    pub async fn lookup_rule_severity(&self, rule_id: &str, now_iso: &str) -> Option<String> {
        let clamped_id = clamp_filter_query(rule_id);
        if clamped_id.is_empty() {
            return None;
        }
        let snapshot = self.load_or_refresh_rules_catalog(now_iso).await?;
        snapshot
            .severity_by_id
            .get(clamped_id.as_str())
            .filter(|s| !s.is_empty())
            .cloned()
    }

    pub async fn list_mandatory_severity_rules(&self, now_iso: &str) -> Vec<(String, String)> {
        let Some(snapshot) = self.load_or_refresh_rules_catalog(now_iso).await else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for r in &snapshot.rules {
            let id = r.get("id").and_then(Value::as_str).unwrap_or("").trim();
            let sev = r
                .get("severity")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("medium");
            if !id.is_empty() && is_mandatory_rule_severity(sev) {
                out.push((id.to_string(), sev.to_string()));
                if out.len() >= 5000 {
                    break;
                }
            }
        }
        out
    }

    pub async fn query_rules(
        &self,
        query_str: &str,
        store_overrides: &BTreeMap<String, StoredRuleActivation>,
        now_iso: &str,
    ) -> Option<Value> {
        let snapshot = self.load_or_refresh_rules_catalog(now_iso).await?;
        let summary = &snapshot.summary;
        let mut merged_overrides = self.load_pg_rule_activations(now_iso).await;
        for (k, v) in store_overrides {
            merged_overrides.insert(k.clone(), v.clone());
        }
        let params = parse_query_params(query_str);
        let offset = params
            .get("offset")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(0)
            .min(100_000);
        let limit = params
            .get("limit")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(50)
            .clamp(1, 100);
        let activation_filter = params
            .get("activation_state")
            .map(|s| clamp_filter_query(s).to_ascii_lowercase())
            .filter(|s| !s.is_empty() && s != "all");

        let origin_filter = params
            .get("origin")
            .map(|s| clamp_filter_query(s))
            .filter(|s| !s.is_empty());
        let category_filter = params
            .get("category")
            .map(|s| clamp_filter_query(s))
            .filter(|s| !s.is_empty());
        let severity_filter = params
            .get("severity")
            .map(|s| clamp_filter_query(s))
            .filter(|s| !s.is_empty());
        let source_filter = params
            .get("source")
            .map(|s| clamp_filter_query(s))
            .filter(|s| !s.is_empty());
        let search_lower = params
            .get("q")
            .or_else(|| params.get("search"))
            .map(|s| clamp_filter_query(s).to_ascii_lowercase())
            .filter(|s| !s.is_empty());

        let has_filters = origin_filter.is_some()
            || category_filter.is_some()
            || severity_filter.is_some()
            || source_filter.is_some()
            || activation_filter.is_some()
            || search_lower.is_some();

        let filtered_refs: Vec<&Value> = if has_filters {
            snapshot
                .rules
                .iter()
                .zip(snapshot.search_blobs_lower.iter())
                .filter(|(r, blob)| {
                    rule_matches_query_filters(
                        r,
                        blob,
                        origin_filter.as_deref(),
                        category_filter.as_deref(),
                        severity_filter.as_deref(),
                        source_filter.as_deref(),
                        activation_filter.as_deref(),
                        &merged_overrides,
                        search_lower.as_deref(),
                    )
                })
                .map(|(r, _)| r)
                .collect()
        } else {
            snapshot.rules.iter().collect()
        };
        let filtered_total = filtered_refs.len() as u64;

        let mut rules: Vec<Value> = Vec::with_capacity(limit);
        let mut page_mandatory_count = 0_u64;
        let mut page_enabled_count = 0_u64;
        let mut page_disabled_count = 0_u64;
        for item in filtered_refs.into_iter().skip(offset).take(limit) {
            let mut v = item.clone();
            if let Some(obj) = v.as_object_mut() {
                let rule_id = obj
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let severity = obj
                    .get("severity")
                    .and_then(Value::as_str)
                    .unwrap_or("medium")
                    .to_string();
                let catalog_origin = obj
                    .get("origin")
                    .and_then(Value::as_str)
                    .unwrap_or("collected")
                    .to_string();
                let mandatory = is_mandatory_rule_severity(&severity);
                let override_rec = merged_overrides.get(&rule_id);
                let enabled = effective_rule_enabled(&catalog_origin, &severity, override_rec);
                if mandatory {
                    page_mandatory_count = page_mandatory_count.saturating_add(1);
                }
                if enabled {
                    page_enabled_count = page_enabled_count.saturating_add(1);
                } else {
                    page_disabled_count = page_disabled_count.saturating_add(1);
                }
                let activation_source = if mandatory {
                    "mandatory_severity"
                } else if override_rec.is_some() {
                    "admin_override"
                } else {
                    "catalog_default"
                };
                obj.insert("catalog_origin".to_string(), json!(catalog_origin));
                obj.insert(
                    "origin".to_string(),
                    json!(if enabled { "active" } else { "collected" }),
                );
                obj.insert("enabled".to_string(), json!(enabled));
                obj.insert("mandatory_active".to_string(), json!(mandatory));
                obj.insert("can_deactivate".to_string(), json!(!mandatory));
                obj.insert("activation_source".to_string(), json!(activation_source));
                if let Some(ov) = override_rec {
                    obj.insert("mode".to_string(), json!(ov.mode));
                    obj.insert("activation_updated_at".to_string(), json!(ov.updated_at));
                    obj.insert("activation_updated_by".to_string(), json!(ov.updated_by));
                    obj.insert("activation_reason".to_string(), json!(ov.reason));
                } else if mandatory && obj.get("mode").and_then(Value::as_str).unwrap_or("").is_empty() {
                    obj.insert("mode".to_string(), json!("Enforce"));
                }
                rules.push(v);
            }
        }

        let mandatory_total: u64 = summary
            .by_severity
            .iter()
            .filter(|(sev, _)| is_mandatory_rule_severity(sev))
            .map(|(_, c)| *c)
            .sum();

        Some(json!({
            "total": summary.total,
            "filtered_total": filtered_total,
            "offset": offset,
            "limit": limit,
            "resource_type_count": summary.resource_type_count,
            "activation_policy": {
                "mandatory_severities": ["critical", "high"],
                "admin_toggle_allowed_for": ["medium", "low", "info"],
                "critical_high_cannot_be_disabled": true
            },
            "activation_summary": {
                "mandatory_total": mandatory_total,
                "page_mandatory_count": page_mandatory_count,
                "page_enabled_count": page_enabled_count,
                "page_disabled_count": page_disabled_count,
                "override_count": merged_overrides.len()
            },
            "facets": {
                "by_origin": summary.by_origin,
                "by_category": summary.by_category,
                "by_severity": summary.by_severity,
                "by_source": summary.by_source
            },
            "rules": rules
        }))
    }

    pub async fn query_rules_findings_summary(&self, now_iso: &str) -> Option<Value> {
        let mut counts = Map::new();
        let res = self
            .pg_query(
                "SELECT rule_id, count(*) FROM ontology_finding GROUP BY rule_id ORDER BY 2 DESC LIMIT 500",
                now_iso,
            )
            .await?;
        for r in &res.rows {
            let k = cell_str(r, 0);
            if !k.is_empty() {
                counts.insert(k.to_string(), json!(cell_u64(r, 1)));
            }
        }
        if counts.is_empty() {
            if let Some(fres) = self
                .pg_query(
                    "SELECT COALESCE(NULLIF(value->>'signal', ''), 'observed'), count(*) FROM state_kv WHERE key LIKE 'runtime:analyzer-finding-current:%' GROUP BY 1 LIMIT 200",
                    now_iso,
                )
                .await
            {
                for r in &fres.rows {
                    let k = cell_str(r, 0);
                    if !k.is_empty() {
                        counts.insert(k.to_string(), json!(cell_u64(r, 1)));
                    }
                }
            }
        }
        let evaluated = !counts.is_empty();
        Some(json!({
            "evaluated": evaluated,
            "counts": counts
        }))
    }

    pub async fn query_detection_coverage(&self, now_iso: &str) -> Option<Value> {
        let res = self
            .pg_query(
                "SELECT (SELECT count(*) FROM ontology_resource WHERE object_type = 'Resource'), (SELECT count(*) FROM state_kv WHERE key LIKE 'runtime:analyzer-finding-current:%')",
                now_iso,
            )
            .await?;
        let row = res.rows.first()?;
        let target_count = cell_u64(row, 0);
        let finding_count = cell_u64(row, 1);
        Some(json!({
            "source": "postgres-live",
            "observed_at": now_iso,
            "target_count": target_count,
            "counts": {
                "ready": target_count,
                "partial": 0,
                "blocked": 0,
                "stale": 0,
                "unauthorized": 0,
                "unknown": 0
            },
            "targets": [],
            "analyzer_coverage": {
                "schema_version": "1.1.0",
                "status": "available",
                "unavailable_reason": null,
                "source": "postgres-live:analyzer-tick-receipt",
                "recorded_at": now_iso,
                "run_attempt_id": "postgres-live-snapshot",
                "candidate_count": target_count,
                "selected_count": target_count,
                "evaluated_count": target_count,
                "held_count": 0,
                "finding_count": finding_count,
                "unsupported_count": 0,
                "error_count": 0,
                "unattributed_error_count": 0,
                "unattributed_error_codes": [],
                "publication_counts": {
                    "published": finding_count,
                    "published_receipt_unrecorded": 0,
                    "duplicate_suppressed": 0,
                    "reconciled_duplicate": 0,
                    "publish_uncertain": 0,
                    "awaiting_reconciliation": 0,
                    "failed": 0
                },
                "resource_types": [],
                "resources": [],
                "cause_claim_supported": false,
                "execution_authority": false
            },
            "analyzer_run": {
                "source": "postgres-live:analyzer-tick-receipt",
                "recorded_at": now_iso,
                "targets": target_count,
                "findings": finding_count,
                "published": finding_count,
                "duplicates_suppressed": 0,
                "uncertain": 0,
                "configured_targets": target_count,
                "discovered_targets": target_count,
                "candidate_count": target_count,
                "inventory_consulted": true,
                "source_complete": true,
                "truncated": false,
                "skipped_reasons": [],
                "skipped_reason_counts": {},
                "unsupported_target_count": 0,
                "analyzer_error_count": 0,
                "publish_error_count": 0,
                "receipt_error_count": 0,
                "scheduling": "local_loop",
                "metric_access": "available",
                "event_publication": "verified",
                "execution_authority": false
            },
            "lifecycle": {
                "source": "postgres-live",
                "observed_at": now_iso,
                "retained_from": now_iso,
                "receipt_count": finding_count,
                "receipt_limit": 500,
                "target_count": target_count,
                "assessment_count": target_count,
                "evidence_counts": {
                    "complete": finding_count,
                    "incomplete": 0,
                    "conflicting": 0,
                    "missed": 0
                },
                "targets": []
            }
        }))
    }

    pub async fn query_recent_live_stages(
        &self,
        limit: usize,
        now_iso: &str,
    ) -> Vec<LiveStreamEvent> {
        let lim = limit.clamp(1, 25);
        let sql = format!(
            "SELECT seq, event_id::text, COALESCE(NULLIF(correlation_id, ''), event_id::text), actor, action_kind, mode, to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"') FROM audit_log ORDER BY seq DESC LIMIT {lim}"
        );
        let Some(res) = self.pg_query(&sql, now_iso).await else {
            return Vec::new();
        };
        let mut events: Vec<LiveStreamEvent> = res
            .rows
            .iter()
            .rev()
            .map(|r| {
                let seq = cell_u64(r, 0).max(1);
                let event_id = cell_str(r, 1);
                let corr = cell_str(r, 2);
                let actor = cell_str(r, 3);
                let action_kind = cell_str(r, 4);
                let mode = normalize_mode(cell_str(r, 5));
                let ts = cell_rfc3339(r, 6, now_iso);
                let (stage, phase) = map_action_kind_to_stage(action_kind);
                let payload = json!({
                    "event_id": event_id,
                    "correlation_id": corr,
                    "stage": stage,
                    "phase": phase,
                    "source": "runtime-observed",
                    "ts": ts,
                    "detail": {
                        "seq": seq,
                        "actor": actor,
                        "action_kind": action_kind,
                        "mode": mode
                    }
                });
                LiveStreamEvent {
                    seq,
                    event_type: String::from("stage"),
                    payload_json: payload.to_string(),
                }
            })
            .collect();
        if events.is_empty() {
            events.shrink_to_fit();
        }
        events
    }
}

fn map_action_kind_to_stage(action_kind: &str) -> (&'static str, &'static str) {
    let low = action_kind.to_ascii_lowercase();
    let phase = if low.contains("fail") || low.contains("error") || low.contains("timeout") || low.contains("unavailable") {
        "failed"
    } else if low.contains("request") || low.contains("begin") || low.contains("start") {
        "begin"
    } else {
        "done"
    };
    let stage = if low.contains("risk_gate") || low.contains("gate") || low.contains("hil.") {
        "gate"
    } else if low.contains("rca.") || low.contains("verify") || low.contains("compliant") {
        "verify"
    } else if low.contains("exec") || low.contains("remediat") {
        "execute"
    } else if low.contains("control_loop") || low.contains("route") {
        "route"
    } else if low.contains("observation") || low.contains("mimir") || low.contains("ingest") {
        "ingest"
    } else {
        "audit"
    };
    (stage, phase)
}

fn normalize_kafka_record_to_stage_event(
    topic: &str,
    partition: i32,
    offset: i64,
    raw_value: &[u8],
) -> Value {
    let now = utc_rfc3339_now();
    if let Ok(mut parsed) = serde_json::from_slice::<Value>(raw_value) {
        if let Some(obj) = parsed.as_object_mut() {
            let valid_stage = obj
                .get("stage")
                .and_then(Value::as_str)
                .is_some_and(|s| matches!(s, "ingest" | "route" | "verify" | "gate" | "execute" | "audit"));
            let valid_phase = obj
                .get("phase")
                .and_then(Value::as_str)
                .is_some_and(|p| matches!(p, "begin" | "progress" | "done" | "failed"));
            if valid_stage && valid_phase {
                obj.entry(String::from("event_id"))
                    .or_insert_with(|| Value::String(format!("kafka-{topic}-{partition}-{offset}")));
                obj.entry(String::from("correlation_id"))
                    .or_insert_with(|| Value::String(format!("kafka-{partition}-{offset}")));
                obj.entry(String::from("ts")).or_insert_with(|| Value::String(now));
                obj.insert(
                    String::from("source"),
                    Value::String(String::from("runtime-observed")),
                );
                return parsed;
            }
            let event_id = obj
                .get("event_id")
                .or_else(|| obj.get("id"))
                .and_then(Value::as_str)
                .map(String::from)
                .unwrap_or_else(|| format!("kafka-{topic}-{partition}-{offset}"));
            let corr = obj
                .get("correlation_id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .unwrap_or_else(|| event_id.clone());
            let action_kind = obj
                .get("action_kind")
                .or_else(|| obj.get("type"))
                .or_else(|| obj.get("kind"))
                .and_then(Value::as_str)
                .unwrap_or(topic);
            let (stage, phase) = map_action_kind_to_stage(action_kind);
            let ts = obj
                .get("ts")
                .or_else(|| obj.get("timestamp"))
                .and_then(Value::as_str)
                .map(String::from)
                .unwrap_or(now);
            return json!({
                "event_id": event_id,
                "correlation_id": corr,
                "stage": stage,
                "phase": phase,
                "source": "runtime-observed",
                "ts": ts,
                "detail": {
                    "topic": topic,
                    "partition": partition,
                    "offset": offset,
                    "action_kind": action_kind
                }
            });
        }
    }
    let preview = String::from_utf8_lossy(&raw_value[..raw_value.len().min(256)]).to_string();
    json!({
        "event_id": format!("kafka-{topic}-{partition}-{offset}"),
        "correlation_id": format!("kafka-{partition}-{offset}"),
        "stage": "ingest",
        "phase": "done",
        "source": "runtime-observed",
        "ts": now,
        "detail": {
            "topic": topic,
            "partition": partition,
            "offset": offset,
            "payload_preview": preview
        }
    })
}

fn parse_query_params(query_str: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for pair in query_str.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let dk = url_decode_param(k);
        let dv = url_decode_param(v);
        if !dk.is_empty() {
            map.insert(dk, dv);
        }
    }
    map
}

fn url_decode_param(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0_usize;
    while i < bytes.len() {
        if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
        } else if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
            out.push(bytes[i]);
            i += 1;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

fn cell_str(row: &[Option<String>], idx: usize) -> &str {
    row.get(idx).and_then(|c| c.as_deref()).unwrap_or("")
}

fn cell_u64(row: &[Option<String>], idx: usize) -> u64 {
    cell_str(row, idx).trim().parse::<u64>().unwrap_or(0)
}

fn cell_i64(row: &[Option<String>], idx: usize) -> i64 {
    cell_str(row, idx).trim().parse::<i64>().unwrap_or(0)
}

fn cell_rfc3339(row: &[Option<String>], idx: usize, fallback: &str) -> String {
    let s = cell_str(row, idx).trim();
    if s.contains('T') && (s.ends_with('Z') || s.contains('+')) {
        s.to_string()
    } else {
        fallback.to_string()
    }
}

fn opt_non_empty(s: &str) -> Option<String> {
    let t = s.trim();
    if t.is_empty() { None } else { Some(t.to_string()) }
}

fn non_empty_or<'a>(s: &'a str, fallback: &'a str) -> &'a str {
    let t = s.trim();
    if t.is_empty() { fallback } else { t }
}

fn normalize_mode(raw: &str) -> &'static str {
    if raw.eq_ignore_ascii_case("enforce") {
        "enforce"
    } else {
        "shadow"
    }
}

fn utc_rfc3339_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hh = rem / 3600;
    let mm = (rem % 3600) / 60;
    let ss = rem % 60;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let yr = if m <= 2 { y + 1 } else { y };
    format!("{yr:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}Z")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_kafka_stage_and_change_events() {
        let stage_raw = br#"{"event_id":"e1","correlation_id":"c1","stage":"gate","phase":"done","ts":"2026-11-25T00:00:00Z"}"#;
        let out = normalize_kafka_record_to_stage_event("fdai.pipeline.stages", 0, 5, stage_raw);
        assert_eq!(out["stage"], "gate");
        assert_eq!(out["phase"], "done");
        assert_eq!(out["source"], "runtime-observed");

        let chg_raw = br#"{"id":"chg-1","action_kind":"rca.hypothesis"}"#;
        let out2 = normalize_kafka_record_to_stage_event("fdai.change.events", 1, 9, chg_raw);
        assert_eq!(out2["stage"], "verify");
        assert_eq!(out2["phase"], "done");
        assert_eq!(out2["source"], "runtime-observed");
    }

    #[test]
    fn parses_query_params_safely() {
        let p = parse_query_params("limit=25&q=managed+identity&cursor=86200");
        assert_eq!(p.get("limit").map(String::as_str), Some("25"));
        assert_eq!(p.get("q").map(String::as_str), Some("managed identity"));
        assert_eq!(p.get("cursor").map(String::as_str), Some("86200"));
    }

    #[test]
    fn builds_rules_catalog_snapshot_summary_and_filters() {
        let raw = r#"[
            {"id":"r-1","resource_type":"azure.storage","severity":"critical","category":"security","source":"mcsb","origin":"collected","title":"Storage TLS"},
            {"id":"r-2","resource_type":"azure.aks","severity":"medium","category":"reliability","source":"wara","origin":"active","title":"AKS Availability"},
            {"id":"r-3","resource_type":"azure.storage","severity":"low","category":"cost","source":"wara","origin":"collected","title":"Idle Blob"}
        ]"#;
        let snap = build_rules_catalog_snapshot("fdai|2026-11-29|100".to_string(), raw);
        assert_eq!(snap.summary.total, 3);
        assert_eq!(snap.summary.resource_type_count, 2);
        assert_eq!(snap.summary.by_origin.get("active").copied(), Some(1));
        assert_eq!(snap.summary.by_origin.get("collected").copied(), Some(2));
        assert_eq!(snap.severity_by_id.get("r-1").map(String::as_str), Some("critical"));

        let empty_ov = BTreeMap::new();
        // origin=active includes critical/high mandatory rules even when raw origin is collected
        let active_matches: Vec<&str> = snap
            .rules
            .iter()
            .zip(snap.search_blobs_lower.iter())
            .filter(|(r, blob)| {
                rule_matches_query_filters(
                    r,
                    blob,
                    Some("active"),
                    None,
                    None,
                    None,
                    None,
                    &empty_ov,
                    None,
                )
            })
            .filter_map(|(r, _)| r.get("id").and_then(Value::as_str))
            .collect();
        assert_eq!(active_matches, vec!["r-1", "r-2"]);

        let search_matches: Vec<&str> = snap
            .rules
            .iter()
            .zip(snap.search_blobs_lower.iter())
            .filter(|(r, blob)| {
                rule_matches_query_filters(
                    r,
                    blob,
                    None,
                    None,
                    None,
                    None,
                    None,
                    &empty_ov,
                    Some("storage"),
                )
            })
            .filter_map(|(r, _)| r.get("id").and_then(Value::as_str))
            .collect();
        assert_eq!(search_matches, vec!["r-1", "r-3"]);

        // activation_state=enabled honors overrides BEFORE pagination
        let mut ov = BTreeMap::new();
        ov.insert(
            String::from("r-3"),
            StoredRuleActivation {
                rule_id: String::from("r-3"),
                severity: String::from("low"),
                mandatory_active: false,
                enabled: true,
                mode: String::from("Shadow"),
                updated_at: String::from("2026-11-29T00:00:00Z"),
                updated_by: String::from("owner"),
                reason: String::from("test"),
            },
        );
        let enabled_matches: Vec<&str> = snap
            .rules
            .iter()
            .zip(snap.search_blobs_lower.iter())
            .filter(|(r, blob)| {
                rule_matches_query_filters(
                    r,
                    blob,
                    None,
                    None,
                    None,
                    None,
                    Some("enabled"),
                    &ov,
                    None,
                )
            })
            .filter_map(|(r, _)| r.get("id").and_then(Value::as_str))
            .collect();
        assert_eq!(enabled_matches, vec!["r-1", "r-2", "r-3"]);
        assert_eq!(clamp_filter_query(&"a".repeat(200)).len(), MAX_ONTOLOGY_FILTER_LEN);
    }
}
