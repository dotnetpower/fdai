// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust System Knowledge Search & Index Gateway (`system-knowledge-service`, :8016).
//!
//! Provides bounded in-memory knowledge document indexing and token-overlap
//! ranked retrieval under `fdai-http-runtime` authentication middleware.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_http_runtime::axum::{
    extract::State,
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde_json::{self, json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_KNOWLEDGE_DOCS: usize = 2048;
const MAX_CONTENT_BYTES: usize = 512 * 1024;

#[derive(Clone, Debug)]
struct KnowledgeEntry {
    doc_id: String,
    title: String,
    scope: String,
    content: String,
    tokens: BTreeSet<String>,
    indexed_at_s: u64,
}

#[derive(Default)]
struct KnowledgeStore {
    entries: BTreeMap<String, KnowledgeEntry>,
}

#[derive(Clone, Default)]
pub struct SystemKnowledgeState {
    store: Arc<Mutex<KnowledgeStore>>,
    pg_cfg: Option<PgConnectionConfig>,
}

impl SystemKnowledgeState {
    #[must_use]
    pub fn new() -> Self {
        Self {
            store: Arc::new(Mutex::new(KnowledgeStore::default())),
            pg_cfg: None,
        }
    }

    #[must_use]
    pub fn from_env() -> Self {
        let pg_cfg = std::env::var("FDAI_DATABASE_URL")
            .or_else(|_| std::env::var("FDAI_STATE_STORE_DSN"))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .and_then(|dsn| PgConnectionConfig::from_dsn(&dsn).ok());
        Self {
            store: Arc::new(Mutex::new(KnowledgeStore::default())),
            pg_cfg,
        }
    }
}

#[must_use]
pub fn build_upsert_knowledge_chunk_sql(
    doc_id: &str,
    title: &str,
    scope: &str,
    content: &str,
    indexed_at_s: u64,
) -> String {
    let chunk_id = format!("sks:{doc_id}:chunk-0");
    let source_ref = format!("system-knowledge-service:{scope}:{doc_id}");
    let metadata = json!({
        "title": title,
        "scope": scope,
        "indexed_at_s": indexed_at_s,
        "source": "system-knowledge-service",
    });
    format!(
        "INSERT INTO knowledge_chunk (chunk_id, doc_id, text, source_ref, metadata, created_at) \
         VALUES ({}, {}, {}, {}, {}::jsonb, NOW()) \
         ON CONFLICT (chunk_id) DO UPDATE \
         SET doc_id = EXCLUDED.doc_id, text = EXCLUDED.text, source_ref = EXCLUDED.source_ref, \
             metadata = EXCLUDED.metadata, created_at = NOW();",
        pg_quote_literal(&chunk_id),
        pg_quote_literal(doc_id),
        pg_quote_literal(content),
        pg_quote_literal(&source_ref),
        pg_quote_literal(&metadata.to_string()),
    )
}

async fn load_knowledge_entries_from_pg(pg: &PgConnectionConfig, limit: usize) -> Vec<KnowledgeEntry> {
    let lim = limit.clamp(1, 512);
    let sql = format!(
        "SELECT doc_id, text, COALESCE(metadata::text, '{{}}') \
         FROM knowledge_chunk \
         WHERE chunk_id LIKE 'sks:%' \
         ORDER BY created_at DESC LIMIT {lim};"
    );
    let Ok(qr) = PgWireClient::query_once(pg, &sql).await else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(qr.rows.len());
    for row in &qr.rows {
        let doc_id = row.first().and_then(|c| c.as_deref()).unwrap_or("").trim();
        let text = row.get(1).and_then(|c| c.as_deref()).unwrap_or("");
        let meta_raw = row.get(2).and_then(|c| c.as_deref()).unwrap_or("{}");
        if doc_id.is_empty() || text.trim().is_empty() {
            continue;
        }
        let meta = serde_json::from_str::<Value>(meta_raw).unwrap_or_else(|_| json!({}));
        let title = meta
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or(doc_id)
            .to_string();
        let scope = meta
            .get("scope")
            .and_then(Value::as_str)
            .unwrap_or("global")
            .to_string();
        let indexed_at_s = meta
            .get("indexed_at_s")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let mut tokens = tokenize(&title);
        tokens.extend(tokenize(text));
        out.push(KnowledgeEntry {
            doc_id: String::from(doc_id),
            title,
            scope,
            content: String::from(text),
            tokens,
            indexed_at_s,
        });
    }
    out
}

fn unix_now_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn tokenize(text: &str) -> BTreeSet<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && c != '_' && c != '-')
        .filter(|tok| tok.chars().count() >= 2)
        .map(String::from)
        .collect()
}

async fn get_readiness(State(state): State<SystemKnowledgeState>) -> (StatusCode, Json<Value>) {
    let guard = state.store.lock().unwrap_or_else(|e| e.into_inner());
    (
        StatusCode::OK,
        Json(json!({
            "service": "system-knowledge-service",
            "status": "ready",
            "indexed_documents": guard.entries.len(),
            "max_documents": MAX_KNOWLEDGE_DOCS,
        })),
    )
}

async fn post_index(
    State(state): State<SystemKnowledgeState>,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    let Some(doc_id) = body
        .get("doc_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "missing_doc_id", "message": "doc_id is required"})),
        );
    };
    let Some(content) = body
        .get("content")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty() && s.len() <= MAX_CONTENT_BYTES)
    else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "invalid_content", "message": "content must be non-empty and <= 512 KiB"})),
        );
    };
    let title = body
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(doc_id);
    let scope = body
        .get("scope")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("global");

    let mut tokens = tokenize(title);
    tokens.extend(tokenize(content));
    let token_count = tokens.len();
    let now = unix_now_s();

    {
        let mut guard = state.store.lock().unwrap_or_else(|e| e.into_inner());
        if !guard.entries.contains_key(doc_id) && guard.entries.len() >= MAX_KNOWLEDGE_DOCS {
            if let Some(oldest) = guard.entries.keys().next().cloned() {
                guard.entries.remove(&oldest);
            }
        }
        guard.entries.insert(
            String::from(doc_id),
            KnowledgeEntry {
                doc_id: String::from(doc_id),
                title: String::from(title),
                scope: String::from(scope),
                content: String::from(content),
                tokens,
                indexed_at_s: now,
            },
        );
    }
    let persisted_pg = if let Some(ref pg) = state.pg_cfg {
        let sql = build_upsert_knowledge_chunk_sql(doc_id, title, scope, content, now);
        PgWireClient::query_once(pg, &sql).await.is_ok()
    } else {
        false
    };
    (
        StatusCode::OK,
        Json(json!({
            "doc_id": doc_id,
            "title": title,
            "scope": scope,
            "token_count": token_count,
            "indexed_at_s": now,
            "persisted_pg": persisted_pg,
        })),
    )
}

async fn post_search(
    State(state): State<SystemKnowledgeState>,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    let Some(query) = body
        .get("query")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "missing_query", "message": "query is required"})),
        );
    };
    let scope_filter = body
        .get("scope")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let limit = body
        .get("limit")
        .and_then(Value::as_u64)
        .map_or(10_usize, |v| usize::try_from(v).unwrap_or(10).clamp(1, 50));

    let q_tokens = tokenize(query);
    if q_tokens.is_empty() {
        return (
            StatusCode::OK,
            Json(json!({"query": query, "results": [], "total_hits": 0})),
        );
    }

    let mut candidates: BTreeMap<String, KnowledgeEntry> = {
        let guard = state.store.lock().unwrap_or_else(|e| e.into_inner());
        guard.entries.clone()
    };
    if let Some(ref pg) = state.pg_cfg {
        for entry in load_knowledge_entries_from_pg(pg, 256).await {
            candidates.entry(entry.doc_id.clone()).or_insert(entry);
        }
    }

    let mut scored: Vec<(usize, &KnowledgeEntry)> = candidates
        .values()
        .filter(|e| scope_filter.is_none_or(|sc| e.scope == sc))
        .filter_map(|e| {
            let overlap = q_tokens.iter().filter(|t| e.tokens.contains(*t)).count();
            (overlap > 0).then_some((overlap, e))
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.doc_id.cmp(&b.1.doc_id)));

    let total_hits = scored.len();
    let results: Vec<Value> = scored
        .into_iter()
        .take(limit)
        .map(|(overlap, e)| {
            let score = (overlap as f64 / q_tokens.len() as f64 * 1000.0).round() / 1000.0;
            let excerpt: String = e.content.chars().take(240).collect();
            json!({
                "doc_id": e.doc_id,
                "title": e.title,
                "scope": e.scope,
                "score": score,
                "matched_tokens": overlap,
                "excerpt": excerpt,
                "indexed_at_s": e.indexed_at_s,
            })
        })
        .collect();
    (
        StatusCode::OK,
        Json(json!({
            "query": query,
            "total_hits": total_hits,
            "results": results,
            "pg_backed": state.pg_cfg.is_some(),
        })),
    )
}

pub fn build_knowledge_routes(state: SystemKnowledgeState) -> Router {
    Router::new()
        .route("/knowledge/readiness", get(get_readiness))
        .route("/knowledge/index", post(post_index))
        .route("/knowledge/search", post(post_search))
        .with_state(state)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn knowledge_gateway_indexes_and_ranks_scoped_search_results() {
        let state = SystemKnowledgeState::new();
        let (st1, _) = post_index(
            State(state.clone()),
            Json(json!({
                "doc_id": "runbook-pg-pool",
                "title": "PostgreSQL Connection Pool Saturation",
                "scope": "database",
                "content": "Bound max_connections per service and use PgBouncer transaction pooling."
            })),
        )
        .await;
        assert_eq!(st1, StatusCode::OK);

        let (st2, _) = post_index(
            State(state.clone()),
            Json(json!({
                "doc_id": "runbook-aks-dns",
                "title": "AKS CoreDNS Timeout",
                "scope": "network",
                "content": "Inspect CoreDNS pod memory and upstream Azure DNS forwarders."
            })),
        )
        .await;
        assert_eq!(st2, StatusCode::OK);

        let (st_s, Json(body)) = post_search(
            State(state),
            Json(json!({"query": "PostgreSQL PgBouncer pooling", "scope": "database"})),
        )
        .await;
        assert_eq!(st_s, StatusCode::OK);
        assert_eq!(body["total_hits"], 1);
        assert_eq!(body["results"][0]["doc_id"], "runbook-pg-pool");

        let sql = build_upsert_knowledge_chunk_sql(
            "runbook-pg-pool",
            "PostgreSQL Pool",
            "database",
            "Bound connections",
            1700000000,
        );
        assert!(sql.contains("INSERT INTO knowledge_chunk"));
        assert!(sql.contains("sks:runbook-pg-pool:chunk-0"));
    }
}
