//! Pure-Rust Document Ingestion HTTP Gateway (`document-ingestion-api`, :8011).
//!
//! Accepts bounded document payloads (<= 16 MiB), computes deterministic content
//! digests, enforces duplicate/idempotency tracking, and exposes readiness and
//! retrieval routes under `fdai-http-runtime` authentication middleware.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_http_runtime::axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use fdai_http_runtime::serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_DOCUMENT_BYTES: usize = 16 * 1024 * 1024;
const MAX_STORED_DOCUMENTS: usize = 1024;

#[derive(Clone, Debug)]
struct IngestedDocument {
    document_id: String,
    title: String,
    media_type: String,
    byte_len: usize,
    content_digest: String,
    status: String,
    ingested_at_s: u64,
}

#[derive(Default)]
struct IngestionStore {
    seq: u64,
    docs: BTreeMap<String, IngestedDocument>,
    by_digest: BTreeMap<String, String>,
}

#[derive(Clone, Default)]
pub struct DocumentIngestionState {
    store: Arc<Mutex<IngestionStore>>,
}

impl DocumentIngestionState {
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

fn fnv1a64_hex(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

fn doc_to_json(doc: &IngestedDocument, deduplicated: bool) -> Value {
    json!({
        "document_id": doc.document_id,
        "title": doc.title,
        "media_type": doc.media_type,
        "byte_len": doc.byte_len,
        "content_digest": doc.content_digest,
        "status": doc.status,
        "ingested_at_s": doc.ingested_at_s,
        "deduplicated": deduplicated,
    })
}

async fn get_readiness(State(state): State<DocumentIngestionState>) -> (StatusCode, Json<Value>) {
    let guard = state.store.lock().unwrap_or_else(|e| e.into_inner());
    (
        StatusCode::OK,
        Json(json!({
            "service": "document-ingestion-api",
            "status": "ready",
            "max_document_bytes": MAX_DOCUMENT_BYTES,
            "ingested_count": guard.docs.len(),
        })),
    )
}

async fn post_ingest(
    State(state): State<DocumentIngestionState>,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    let title = body
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("untitled");
    let media_type = body
        .get("media_type")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("text/plain");
    let Some(content) = body.get("content").and_then(Value::as_str) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "missing_content", "message": "content field is required"})),
        );
    };
    let bytes = content.as_bytes();
    if bytes.is_empty() || bytes.len() > MAX_DOCUMENT_BYTES {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "payload_out_of_bounds", "message": "content must be 1 byte..=16 MiB"})),
        );
    }

    let digest = fnv1a64_hex(bytes);
    let mut guard = state.store.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(existing_id) = guard.by_digest.get(&digest).cloned() {
        if let Some(existing) = guard.docs.get(&existing_id) {
            return (StatusCode::OK, Json(doc_to_json(existing, true)));
        }
    }

    let now = unix_now_s();
    guard.seq = guard.seq.saturating_add(1);
    let doc_id = format!("doc-{now}-{}", guard.seq);
    if guard.docs.len() >= MAX_STORED_DOCUMENTS {
        if let Some(oldest) = guard.docs.keys().next().cloned() {
            if let Some(removed) = guard.docs.remove(&oldest) {
                guard.by_digest.remove(&removed.content_digest);
            }
        }
    }
    let rec = IngestedDocument {
        document_id: doc_id.clone(),
        title: String::from(title),
        media_type: String::from(media_type),
        byte_len: bytes.len(),
        content_digest: digest.clone(),
        status: String::from("accepted"),
        ingested_at_s: now,
    };
    let out = doc_to_json(&rec, false);
    guard.docs.insert(doc_id.clone(), rec);
    guard.by_digest.insert(digest, doc_id);
    (StatusCode::CREATED, Json(out))
}

async fn get_document(
    State(state): State<DocumentIngestionState>,
    Path(document_id): Path<String>,
) -> (StatusCode, Json<Value>) {
    let guard = state.store.lock().unwrap_or_else(|e| e.into_inner());
    match guard.docs.get(&document_id) {
        Some(doc) => (StatusCode::OK, Json(doc_to_json(doc, false))),
        None => (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "document_not_found", "document_id": document_id})),
        ),
    }
}

pub fn build_ingestion_routes(state: DocumentIngestionState) -> Router {
    Router::new()
        .route("/documents/readiness", get(get_readiness))
        .route("/documents/ingest", post(post_ingest))
        .route("/documents/{document_id}", get(get_document))
        .with_state(state)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn ingestion_gateway_accepts_deduplicates_and_retrieves_documents() {
        let state = DocumentIngestionState::new();
        let (st_bad, _) = post_ingest(State(state.clone()), Json(json!({"title": "empty", "content": ""}))).await;
        assert_eq!(st_bad, StatusCode::BAD_REQUEST);

        let payload = json!({"title": "runbook-aks", "media_type": "text/markdown", "content": "# AKS Failover"});
        let (st1, Json(d1)) = post_ingest(State(state.clone()), Json(payload.clone())).await;
        assert_eq!(st1, StatusCode::CREATED);
        assert_eq!(d1["deduplicated"], false);
        let id = d1["document_id"].as_str().expect("id").to_string();

        let (st2, Json(d2)) = post_ingest(State(state.clone()), Json(payload)).await;
        assert_eq!(st2, StatusCode::OK);
        assert_eq!(d2["deduplicated"], true);
        assert_eq!(d2["document_id"], id);

        let (st3, Json(d3)) = get_document(State(state), Path(id.clone())).await;
        assert_eq!(st3, StatusCode::OK);
        assert_eq!(d3["document_id"], id);
    }
}
