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
use fdai_http_runtime::serde_json::{json, Value};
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
}

impl SystemKnowledgeState {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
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
    (
        StatusCode::OK,
        Json(json!({
            "doc_id": doc_id,
            "title": title,
            "scope": scope,
            "token_count": token_count,
            "indexed_at_s": now,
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

    let guard = state.store.lock().unwrap_or_else(|e| e.into_inner());
    let mut scored: Vec<(usize, &KnowledgeEntry)> = guard
        .entries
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
    }
}
