// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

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
use fdai_http_runtime::http_body_util::{BodyExt as _, Full};
use fdai_http_runtime::hyper::{body::Bytes, header, Method, Request};
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde_json::{self, json, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const DOWNSTREAM_TIMEOUT: Duration = Duration::from_secs(5);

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
    pg_cfg: Option<PgConnectionConfig>,
    enable_downstream_pipeline: bool,
}

impl DocumentIngestionState {
    #[must_use]
    pub fn new() -> Self {
        Self {
            store: Arc::new(Mutex::new(IngestionStore::default())),
            pg_cfg: None,
            enable_downstream_pipeline: false,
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
            store: Arc::new(Mutex::new(IngestionStore::default())),
            pg_cfg,
            enable_downstream_pipeline: true,
        }
    }
}

#[must_use]
pub fn build_upsert_doc_kv_sql(document_id: &str, doc_json: &Value) -> String {
    let key = format!("runtime:document-ingestion:doc:{document_id}");
    format!(
        "INSERT INTO state_kv (key, value, updated_at) VALUES ({}, {}::jsonb, NOW()) \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW();",
        pg_quote_literal(&key),
        pg_quote_literal(&doc_json.to_string()),
    )
}

async fn post_internal_json(url: &str, payload: &Value) -> Result<(u16, Value), String> {
    let bytes = serde_json::to_vec(payload).map_err(|e| e.to_string())?;
    let mut req_builder = Request::builder()
        .method(Method::POST)
        .uri(url)
        .header(header::CONTENT_TYPE, "application/json");
    if let Ok(tok) = std::env::var("FDAI_INTERNAL_SERVICE_TOKEN") {
        let t = tok.trim();
        if !t.is_empty() {
            req_builder = req_builder.header("x-fdai-internal-token", t);
        }
    }
    if let Ok(tok) = std::env::var("FDAI_OPERATOR_CONTROL_TOKEN") {
        let t = tok.trim();
        if !t.is_empty() {
            req_builder = req_builder.header("x-fdai-operator-token", t);
        }
    }
    let req = req_builder
        .body(Full::new(Bytes::from(bytes)))
        .map_err(|e| e.to_string())?;
    let client = fdai_http_runtime::build_service_http_client::<Full<Bytes>>(
        Duration::from_millis(1_500),
        16,
        Duration::from_secs(60),
    );
    let resp = tokio::time::timeout(DOWNSTREAM_TIMEOUT, client.request(req))
        .await
        .map_err(|_| String::from("downstream_timeout"))?
        .map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    let body_bytes = resp
        .into_body()
        .collect()
        .await
        .map_err(|e| e.to_string())?
        .to_bytes();
    let parsed = serde_json::from_slice::<Value>(&body_bytes).unwrap_or(Value::Null);
    Ok((status, parsed))
}

async fn extract_text_via_worker_if_base64(
    content_base64: &str,
    media_type: &str,
) -> Result<String, String> {
    let worker_base = std::env::var("FDAI_WORKER_URL")
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| String::from("http://127.0.0.1:8012"));
    let url = format!("{worker_base}/ocr/extract");
    let (status, resp) = post_internal_json(
        &url,
        &json!({
            "media_type": media_type,
            "content_base64": content_base64,
        }),
    )
    .await?;
    if !(200..300).contains(&status) {
        return Err(format!("ocr_worker_http_{status}"));
    }
    let lines = resp
        .get("lines")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default();
    Ok(lines)
}

async fn forward_to_knowledge_index(
    doc_id: &str,
    title: &str,
    scope: &str,
    content: &str,
) -> Value {
    let know_base = std::env::var("FDAI_KNOWLEDGE_URL")
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| String::from("http://127.0.0.1:8016"));
    let url = format!("{know_base}/knowledge/index");
    match post_internal_json(
        &url,
        &json!({
            "doc_id": doc_id,
            "title": title,
            "scope": scope,
            "content": content,
        }),
    )
    .await
    {
        Ok((status, body)) => json!({
            "indexed": (200..300).contains(&status),
            "http_status": status,
            "knowledge_url": url,
            "response": body,
        }),
        Err(err) => json!({
            "indexed": false,
            "knowledge_url": url,
            "reason": err,
        }),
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
    let scope = body
        .get("scope")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("global");
    let ocr_extracted;
    let resolved_content: String = if let Some(text) = body.get("content").and_then(Value::as_str) {
        ocr_extracted = false;
        String::from(text)
    } else if let Some(b64) = body.get("content_base64").and_then(Value::as_str) {
        if !state.enable_downstream_pipeline {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({"error": "ocr_pipeline_disabled", "message": "content_base64 requires downstream OCR pipeline"})),
            );
        }
        match extract_text_via_worker_if_base64(b64, media_type).await {
            Ok(extracted) if !extracted.trim().is_empty() => {
                ocr_extracted = true;
                extracted
            }
            Ok(_) => {
                return (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    Json(json!({"error": "ocr_empty_text", "message": "OCR worker extracted empty text"})),
                );
            }
            Err(err) => {
                return (
                    StatusCode::BAD_GATEWAY,
                    Json(json!({"error": "ocr_worker_failed", "detail": err})),
                );
            }
        }
    } else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "missing_content", "message": "content or content_base64 field is required"})),
        );
    };

    let bytes = resolved_content.as_bytes();
    if bytes.is_empty() || bytes.len() > MAX_DOCUMENT_BYTES {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "payload_out_of_bounds", "message": "content must be 1 byte..=16 MiB"})),
        );
    }

    let digest = fnv1a64_hex(bytes);
    let (doc_id, mut out) = {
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
        guard.by_digest.insert(digest, doc_id.clone());
        (doc_id, out)
    };

    let knowledge_index = if state.enable_downstream_pipeline {
        forward_to_knowledge_index(&doc_id, title, scope, &resolved_content).await
    } else {
        json!({"indexed": false, "reason": "test_mode_disabled"})
    };
    if let Some(obj) = out.as_object_mut() {
        obj.insert(String::from("ocr_extracted"), Value::Bool(ocr_extracted));
        obj.insert(String::from("knowledge_index"), knowledge_index);
    }
    let persisted_pg = if let Some(ref pg) = state.pg_cfg {
        let sql = build_upsert_doc_kv_sql(&doc_id, &out);
        PgWireClient::query_once(pg, &sql).await.is_ok()
    } else {
        false
    };
    if let Some(obj) = out.as_object_mut() {
        obj.insert(String::from("persisted_pg"), Value::Bool(persisted_pg));
    }
    (StatusCode::CREATED, Json(out))
}

async fn get_document(
    State(state): State<DocumentIngestionState>,
    Path(document_id): Path<String>,
) -> (StatusCode, Json<Value>) {
    {
        let guard = state.store.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(doc) = guard.docs.get(&document_id) {
            return (StatusCode::OK, Json(doc_to_json(doc, false)));
        }
    }
    if let Some(ref pg) = state.pg_cfg {
        let key = format!("runtime:document-ingestion:doc:{document_id}");
        let sql = format!(
            "SELECT value::text FROM state_kv WHERE key = {} LIMIT 1;",
            pg_quote_literal(&key)
        );
        if let Ok(qr) = PgWireClient::query_once(pg, &sql).await {
            if let Some(raw) = qr.rows.first().and_then(|r| r.first()).and_then(|c| c.as_deref()) {
                if let Ok(val) = serde_json::from_str::<Value>(raw) {
                    return (StatusCode::OK, Json(val));
                }
            }
        }
    }
    (
        StatusCode::NOT_FOUND,
        Json(json!({"error": "document_not_found", "document_id": document_id})),
    )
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

        let kv_sql = build_upsert_doc_kv_sql(&id, &d3);
        assert!(kv_sql.contains("INSERT INTO state_kv"));
        assert!(kv_sql.contains("runtime:document-ingestion:doc:"));
    }
}
