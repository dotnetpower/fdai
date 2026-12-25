//! Submodule `document_causal_distiller` split from `repos::governance` for SRP compliance.

#[allow(unused_imports)]
use super::shield_live_evaluator::{
    apply_observed_properties, is_evidence_store_name, is_identity_binding, is_runner_name,
};
use super::*;

pub(super) async fn load_operational_documents_map(db: &DbHandle) -> Map<String, Value> {
    if !db.is_configured() {
        return Map::new();
    }
    let sql = format!(
        "SELECT value::text FROM state_kv WHERE key = {} LIMIT 1",
        pg_quote_literal(OPERATIONAL_DOCS_KV_KEY)
    );
    let Ok(qr) = db.query_single_readonly(&sql).await else {
        return Map::new();
    };
    let Some(raw) = qr
        .rows
        .first()
        .map(|row| cell_str(row, 0))
        .filter(|s| !s.is_empty())
    else {
        return Map::new();
    };
    serde_json::from_str::<Value>(&raw)
        .ok()
        .and_then(|v| v.get("documents").and_then(Value::as_object).cloned())
        .unwrap_or_default()
}

pub(super) async fn persist_operational_documents_map(
    db: &DbHandle,
    docs: &Map<String, Value>,
    actor: &str,
    action: &str,
    idempotency_key: &str,
) -> Result<(), (u16, Value)> {
    if !db.is_configured() {
        return Err((
            503,
            json!({ "code": "postgres_unconfigured", "message": "PostgreSQL ledger is not configured." }),
        ));
    }
    if !db.mutations_allowed() {
        return Err((
            403,
            json!({ "code": "db_writes_disabled", "message": "Cannot save operational documents in read-only mode." }),
        ));
    }
    let payload = json!({
        "schema_version": "1.0.0",
        "updated_at": format_utc_now_iso(),
        "document_count": docs.len(),
        "execution_authority": false,
        "documents": docs
    });
    db.execute_audited_kv_mutation(
        OPERATIONAL_DOCS_KV_KEY,
        &payload.to_string(),
        actor,
        action,
        idempotency_key,
    )
    .await
    .map(|_| ())
    .map_err(|_| {
        (
            500,
            json!({ "code": "document_persist_failed", "message": "Failed to persist operational document to the ledger." }),
        )
    })
}

pub(super) const MAX_DOC_MARKDOWN_BYTES: usize = 512 * 1024;
pub(super) const MAX_DOC_BLOCK_TEXT_CHARS: usize = 16_000;

pub(super) fn sanitize_doc_collection(raw: &str) -> &'static str {
    match raw.trim() {
        "arch-guides" => "arch-guides",
        "handover" => "handover",
        _ => "sre-runbooks",
    }
}

pub(super) fn is_valid_user_doc_id(raw: &str) -> bool {
    let s = raw.trim();
    !s.is_empty()
        && s.len() <= 96
        && !s.contains("..")
        && !s.starts_with('.')
        && !s.ends_with('.')
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':' | '.'))
}

pub(super) fn sanitize_doc_blocks(raw_blocks: &[Value]) -> Vec<Value> {
    raw_blocks
        .iter()
        .take(400)
        .enumerate()
        .map(|(idx, b)| {
            let raw_kind = b.get("type").and_then(Value::as_str).unwrap_or("paragraph");
            let kind = match raw_kind {
                "heading1" | "heading2" | "heading3" | "paragraph" | "bullet" | "todo"
                | "callout" | "quote" | "code" | "causal_rule" | "divider" => raw_kind,
                _ => "paragraph",
            };
            let raw_text = b.get("text").and_then(Value::as_str).unwrap_or("");
            let clean_text: String = utf8_truncate(raw_text, MAX_DOC_BLOCK_TEXT_CHARS)
                .chars()
                .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
                .collect();
            let id = b
                .get("id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty() && s.len() <= 64 && !s.chars().any(char::is_control))
                .map(String::from)
                .unwrap_or_else(|| format!("blk-{}", idx + 1));
            let mut obj = Map::new();
            obj.insert("id".to_string(), json!(id));
            obj.insert("type".to_string(), json!(kind));
            obj.insert("text".to_string(), json!(clean_text));
            if kind == "todo" {
                let checked = b.get("checked").and_then(Value::as_bool).unwrap_or(false);
                obj.insert("checked".to_string(), json!(checked));
            }
            if kind == "code" {
                let lang = b
                    .get("lang")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| {
                        !s.is_empty()
                            && s.len() <= 24
                            && s.chars()
                                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '+'))
                    })
                    .unwrap_or("yaml");
                obj.insert("lang".to_string(), json!(lang));
            }
            Value::Object(obj)
        })
        .collect()
}

pub(super) fn format_user_doc_for_console(doc: &Value) -> Value {
    let doc_id = doc.get("doc_id").and_then(Value::as_str).unwrap_or("");
    let title = doc
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("무제 운영 문서");
    let collection = sanitize_doc_collection(
        doc.get("collection")
            .and_then(Value::as_str)
            .unwrap_or("sre-runbooks"),
    );
    let active = doc.get("active").and_then(Value::as_bool).unwrap_or(true);
    let cur_ver = doc
        .get("current_version")
        .and_then(Value::as_u64)
        .unwrap_or(1);
    let versions = doc
        .get("versions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let latest = versions
        .iter()
        .find(|v| v.get("version").and_then(Value::as_u64) == Some(cur_ver))
        .or_else(|| versions.last())
        .cloned()
        .unwrap_or_else(|| json!({}));
    let chunks = latest
        .get("chunks")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let blocks = latest
        .get("blocks")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let markdown = latest.get("markdown").and_then(Value::as_str).unwrap_or("");
    let content_sha = latest
        .get("content_sha256")
        .and_then(Value::as_str)
        .unwrap_or("");
    let distillation = latest.get("distillation").cloned().unwrap_or_else(
        || json!({ "entities": [], "causal_edges": [], "entity_count": 0, "causal_edge_count": 0 }),
    );
    let onto_refs = distillation
        .get("ontology_refs")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    json!({
        "id": doc_id,
        "doc_id": doc_id,
        "origin": "user",
        "editable": true,
        "title": title,
        "raw_title": title,
        "collection": collection,
        "collection_label": collection_label_ko(collection),
        "document_kind": doc.get("source_kind").and_then(Value::as_str).unwrap_or("editor"),
        "source_format": doc.get("source_format").and_then(Value::as_str).unwrap_or("blocks"),
        "original_filename": doc.get("original_filename").and_then(Value::as_str).unwrap_or(""),
        "normalized_stem": doc.get("normalized_stem").and_then(Value::as_str).unwrap_or(""),
        "active": active,
        "status": if active { "active" } else { "inactive" },
        "current_version": cur_ver,
        "version_label": format!("v{cur_ver}"),
        "version_count": versions.len(),
        "versions": versions,
        "blocks": blocks,
        "markdown": markdown,
        "excerpt": utf8_truncate(markdown, 600),
        "chunks": chunks,
        "chunk_count": chunks.len().max(1),
        "content_hash": content_sha,
        "scan_status": "clean",
        "forked_from": doc.get("forked_from").cloned().unwrap_or(Value::Null),
        "updated_at": doc.get("updated_at").and_then(Value::as_str).unwrap_or(""),
        "updated_by": doc.get("updated_by").and_then(Value::as_str).unwrap_or(""),
        "ontology_refs": onto_refs,
        "distillation": distillation
    })
}

pub async fn fetch_operational_documents_unified(
    db: &DbHandle,
    collection: Option<&str>,
    search: Option<&str>,
    limit: Option<usize>,
) -> Value {
    let (catalog_val, user_map) = tokio::join!(
        fetch_catalog_documents_filtered(db, collection, search, limit),
        load_operational_documents_map(db),
    );
    let q_low = search
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_default();
    let col_filter = collection
        .map(str::trim)
        .filter(|c| !c.is_empty() && *c != "all");

    let mut user_docs = Vec::new();
    let mut active_user_docs = 0usize;
    let mut total_distilled_entities = 0usize;
    let mut total_distilled_edges = 0usize;

    for doc in user_map.values() {
        let formatted = format_user_doc_for_console(doc);
        let is_active = formatted
            .get("active")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        if is_active {
            active_user_docs += 1;
            if let Some(d) = formatted.get("distillation") {
                total_distilled_entities +=
                    d.get("entity_count").and_then(Value::as_u64).unwrap_or(0) as usize;
                total_distilled_edges += d
                    .get("causal_edge_count")
                    .and_then(Value::as_u64)
                    .unwrap_or(0) as usize;
            }
        }
        if let Some(cf) = col_filter {
            if formatted.get("collection").and_then(Value::as_str) != Some(cf) {
                continue;
            }
        }
        if !q_low.is_empty() {
            let hay = format!(
                "{} {} {}",
                formatted.get("title").and_then(Value::as_str).unwrap_or(""),
                formatted
                    .get("markdown")
                    .and_then(Value::as_str)
                    .unwrap_or(""),
                formatted
                    .get("original_filename")
                    .and_then(Value::as_str)
                    .unwrap_or("")
            )
            .to_lowercase();
            if !hay.contains(&q_low) {
                continue;
            }
        }
        user_docs.push(formatted);
    }
    user_docs.sort_by(|a, b| {
        let ua = a.get("updated_at").and_then(Value::as_str).unwrap_or("");
        let ub = b.get("updated_at").and_then(Value::as_str).unwrap_or("");
        ub.cmp(ua)
    });

    let mut combined = user_docs.clone();
    let mut catalog_total = 0i64;
    let mut status = "measured";
    if let Some(arr) = catalog_val.get("documents").and_then(Value::as_array) {
        catalog_total = catalog_val
            .get("total")
            .and_then(Value::as_i64)
            .unwrap_or(arr.len() as i64);
        for item in arr {
            let mut m = item.clone();
            if let Some(obj) = m.as_object_mut() {
                obj.entry("origin").or_insert_with(|| json!("catalog"));
                obj.entry("editable").or_insert_with(|| json!(false));
                obj.entry("active").or_insert_with(|| json!(true));
            }
            combined.push(m);
        }
    } else if user_docs.is_empty() {
        status = catalog_val
            .get("measurement_status")
            .and_then(Value::as_str)
            .unwrap_or("not-measured");
    }

    json!({
        "measurement_status": status,
        "source": "postgres-direct",
        "total": catalog_total + user_map.len() as i64,
        "user_documents_count": user_map.len(),
        "active_user_documents_count": active_user_docs,
        "catalog_documents_count": catalog_total,
        "distilled_ontology_summary": {
            "active_entity_count": total_distilled_entities,
            "active_causal_edge_count": total_distilled_edges,
            "execution_authority": false
        },
        "documents": combined,
        "items": combined
    })
}

#[allow(clippy::too_many_arguments)]
pub async fn save_operational_document(
    db: &DbHandle,
    doc_id_opt: Option<&str>,
    title: &str,
    collection: &str,
    blocks_opt: Option<&[Value]>,
    markdown_opt: Option<&str>,
    commit_message: &str,
    active_opt: Option<bool>,
    forked_from: Option<&str>,
    actor: &str,
    idempotency_key: &str,
) -> Result<Value, (u16, Value)> {
    save_operational_document_with_upload_meta(
        db,
        doc_id_opt,
        title,
        collection,
        blocks_opt,
        markdown_opt,
        commit_message,
        active_opt,
        forked_from,
        None,
        actor,
        idempotency_key,
    )
    .await
}

pub(super) fn is_valid_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

pub(super) fn sanitize_optional_ref_id(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim();
    if trimmed.is_empty() || trimmed.len() > 160 {
        return None;
    }
    if trimmed.chars().any(char::is_control) {
        return None;
    }
    if trimmed.contains("..") {
        return None;
    }
    Some(trimmed.to_string())
}

/// Upload metadata tuple: `(filename, format, artifact_sha256)`.
#[allow(clippy::too_many_arguments)]
pub(super) async fn save_operational_document_with_upload_meta(
    db: &DbHandle,
    doc_id_opt: Option<&str>,
    title: &str,
    collection: &str,
    blocks_opt: Option<&[Value]>,
    markdown_opt: Option<&str>,
    commit_message: &str,
    active_opt: Option<bool>,
    forked_from: Option<&str>,
    upload_meta: Option<(&str, &str, &str)>,
    actor: &str,
    idempotency_key: &str,
) -> Result<Value, (u16, Value)> {
    let clean_title: String = utf8_truncate(title.trim(), 160)
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    if clean_title.trim().is_empty() {
        return Err((
            400,
            json!({ "code": "missing_title", "message": "Document title is required." }),
        ));
    }
    if let Some(md) = markdown_opt {
        if md.len() > MAX_DOC_MARKDOWN_BYTES {
            return Err((
                413,
                json!({ "code": "markdown_too_large", "message": "Document body exceeds the maximum allowed size (512KB)." }),
            ));
        }
    }
    let canon_col = sanitize_doc_collection(collection);
    let raw_blocks: Vec<Value> = if let Some(blks) = blocks_opt {
        if !blks.is_empty() {
            sanitize_doc_blocks(blks)
        } else {
            markdown_to_blocks(markdown_opt.unwrap_or(""))
        }
    } else {
        markdown_to_blocks(markdown_opt.unwrap_or(""))
    };
    let raw_md = if let Some(md) = markdown_opt.filter(|m| !m.trim().is_empty()) {
        md.to_string()
    } else {
        blocks_to_markdown(&raw_blocks)
    };
    if raw_md.len() > MAX_DOC_MARKDOWN_BYTES {
        return Err((
            413,
            json!({ "code": "markdown_too_large", "message": "Document body exceeds the maximum allowed size (512KB)." }),
        ));
    }
    let (masked_md, masked_cnt) = mask_sensitive_text(&raw_md);
    let final_blocks = if masked_cnt > 0 || raw_blocks.is_empty() {
        markdown_to_blocks(&masked_md)
    } else {
        raw_blocks
    };
    let content_sha = sha256_hex_bytes(masked_md.as_bytes());
    let now_iso = format_utc_now_iso();
    let norm_stem = normalize_document_stem(&clean_title);

    let _guard = operational_docs_write_lock().lock().await;
    let mut docs = load_operational_documents_map(db).await;

    let doc_id = if let Some(existing_id) = doc_id_opt.map(str::trim).filter(|s| !s.is_empty()) {
        if !is_valid_user_doc_id(existing_id) {
            return Err((
                400,
                json!({ "code": "invalid_doc_id", "message": "Invalid document ID format." }),
            ));
        }
        let is_new_doc = !docs.contains_key(existing_id);
        if is_new_doc && docs.len() >= MAX_OPERATIONAL_DOCS {
            return Err((
                400,
                json!({ "code": "document_limit_reached", "message": "Maximum user operational document limit (256) reached." }),
            ));
        }
        existing_id.to_string()
    } else {
        if docs.len() >= MAX_OPERATIONAL_DOCS {
            return Err((
                400,
                json!({ "code": "document_limit_reached", "message": "Maximum user operational document limit (256) reached." }),
            ));
        }
        let short_id = &content_sha[..10];
        let base_slug = if norm_stem.is_empty() {
            "doc"
        } else {
            norm_stem.as_str()
        };
        let ascii_slug: String = base_slug
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
            .take(28)
            .collect();
        if ascii_slug.is_empty() {
            format!("udoc-{short_id}")
        } else {
            format!("udoc-{ascii_slug}-{short_id}")
        }
    };

    let existing_doc = docs.get(&doc_id).cloned();
    let mut versions: Vec<Value> = existing_doc
        .as_ref()
        .and_then(|d| d.get("versions").and_then(Value::as_array).cloned())
        .unwrap_or_default();
    let prev_ver = existing_doc
        .as_ref()
        .and_then(|d| d.get("current_version").and_then(Value::as_u64))
        .unwrap_or(0);
    let next_ver = prev_ver + 1;
    let prev_md = versions
        .last()
        .and_then(|v| v.get("markdown").and_then(Value::as_str))
        .unwrap_or("");
    let diff_summary = compute_line_diff_summary(prev_md, &masked_md);
    let chunks = build_document_chunks(&final_blocks, &masked_md);
    let distillation = distill_document_to_causal_ontology(
        &doc_id,
        next_ver,
        &content_sha,
        &final_blocks,
        &masked_md,
    );

    let msg = if commit_message.trim().is_empty() {
        if prev_ver == 0 {
            "초기 운영 문서 작성".to_string()
        } else {
            format!("v{next_ver} 편집 및 온톨로지 증류 갱신")
        }
    } else {
        utf8_truncate(commit_message.trim(), 200)
    };
    let upload_filename_val = upload_meta
        .map(|(fname, _, _)| json!(utf8_truncate(fname.trim(), 200)))
        .unwrap_or_else(|| {
            existing_doc
                .as_ref()
                .and_then(|d| d.get("original_filename"))
                .cloned()
                .unwrap_or(json!(""))
        });
    let upload_artifact_sha = upload_meta
        .map(|(_, _, sha)| sha.trim())
        .filter(|s| is_valid_sha256_hex(s))
        .unwrap_or(content_sha.as_str())
        .to_string();
    let clean_forked_from = sanitize_optional_ref_id(forked_from);
    let ver_entry = json!({
        "version": next_ver,
        "version_id": format!("v{next_ver}-{}", &content_sha[..8]),
        "parent_version": if prev_ver == 0 { Value::Null } else { json!(prev_ver) },
        "commit_message": msg,
        "author": utf8_truncate(actor.trim(), 96),
        "created_at": now_iso,
        "content_sha256": content_sha,
        "source_artifact_sha256": utf8_truncate(&upload_artifact_sha, 64),
        "source_filename": upload_filename_val,
        "masked_secret_count": masked_cnt,
        "blocks": final_blocks,
        "markdown": masked_md,
        "chunks": chunks,
        "diff_summary": diff_summary,
        "distillation": distillation
    });
    versions.push(ver_entry);
    if versions.len() > MAX_VERSIONS_PER_DOC {
        let drop_cnt = versions.len() - MAX_VERSIONS_PER_DOC;
        versions.drain(0..drop_cnt);
    }

    let is_active = active_opt
        .or_else(|| {
            existing_doc
                .as_ref()
                .and_then(|d| d.get("active").and_then(Value::as_bool))
        })
        .unwrap_or(true);
    let created_at = existing_doc
        .as_ref()
        .and_then(|d| d.get("created_at").and_then(Value::as_str))
        .unwrap_or(&now_iso)
        .to_string();
    let created_by = existing_doc
        .as_ref()
        .and_then(|d| d.get("created_by").and_then(Value::as_str))
        .unwrap_or(actor)
        .to_string();
    let (source_kind, source_format, effective_stem, action_kind) =
        if let Some((fname, fmt, _)) = upload_meta {
            (
                "upload".to_string(),
                utf8_truncate(fmt.trim(), 16),
                normalize_document_stem(fname),
                "governance.documents.commit_upload",
            )
        } else {
            (
                existing_doc
                    .as_ref()
                    .and_then(|d| d.get("source_kind").and_then(Value::as_str))
                    .unwrap_or(if forked_from.is_some() {
                        "forked-catalog"
                    } else {
                        "editor"
                    })
                    .to_string(),
                existing_doc
                    .as_ref()
                    .and_then(|d| d.get("source_format").and_then(Value::as_str))
                    .unwrap_or("blocks")
                    .to_string(),
                norm_stem,
                "governance.documents.save",
            )
        };
    let record = json!({
        "doc_id": doc_id,
        "title": clean_title,
        "collection": canon_col,
        "active": is_active,
        "source_kind": source_kind,
        "source_format": source_format,
        "original_filename": upload_filename_val,
        "normalized_stem": effective_stem,
        "current_version": next_ver,
        "created_at": created_at,
        "updated_at": now_iso,
        "created_by": created_by,
        "updated_by": utf8_truncate(actor.trim(), 96),
        "forked_from": clean_forked_from.map(Value::from).or_else(|| existing_doc.as_ref().and_then(|d| d.get("forked_from").cloned())).unwrap_or(Value::Null),
        "versions": versions
    });
    docs.insert(doc_id.clone(), record.clone());
    persist_operational_documents_map(db, &docs, actor, action_kind, idempotency_key).await?;
    let projection_sync = sync_document_projection_atomic(db, &record).await;
    Ok(json!({
        "persisted": true,
        "execution_authority": false,
        "masked_secret_count": masked_cnt,
        "projection_sync": projection_sync,
        "document": format_user_doc_for_console(&record)
    }))
}

pub async fn toggle_operational_document_active(
    db: &DbHandle,
    doc_id: &str,
    active: bool,
    reason: &str,
    actor: &str,
    idempotency_key: &str,
) -> Result<Value, (u16, Value)> {
    if !is_valid_user_doc_id(doc_id) {
        return Err((
            400,
            json!({ "code": "invalid_doc_id", "message": "Invalid document ID format." }),
        ));
    }
    let _guard = operational_docs_write_lock().lock().await;
    let mut docs = load_operational_documents_map(db).await;
    let Some(mut doc) = docs.get(doc_id).cloned() else {
        return Err((
            404,
            json!({ "code": "document_not_found", "message": "Target operational document not found." }),
        ));
    };
    let now_iso = format_utc_now_iso();
    if let Some(obj) = doc.as_object_mut() {
        obj.insert("active".to_string(), json!(active));
        obj.insert("updated_at".to_string(), json!(now_iso));
        obj.insert(
            "updated_by".to_string(),
            json!(utf8_truncate(actor.trim(), 96)),
        );
        obj.insert(
            "last_toggle_reason".to_string(),
            json!(utf8_truncate(reason.trim(), 200)),
        );
    }
    docs.insert(doc_id.to_string(), doc.clone());
    persist_operational_documents_map(
        db,
        &docs,
        actor,
        if active {
            "governance.documents.activate"
        } else {
            "governance.documents.deactivate"
        },
        idempotency_key,
    )
    .await?;
    let projection_sync = sync_document_projection_atomic(db, &doc).await;
    Ok(json!({
        "persisted": true,
        "active": active,
        "execution_authority": false,
        "projection_sync": projection_sync,
        "document": format_user_doc_for_console(&doc)
    }))
}

pub async fn revert_operational_document(
    db: &DbHandle,
    doc_id: &str,
    target_version: u64,
    actor: &str,
    idempotency_key: &str,
) -> Result<Value, (u16, Value)> {
    if !is_valid_user_doc_id(doc_id) {
        return Err((
            400,
            json!({ "code": "invalid_doc_id", "message": "Invalid document ID format." }),
        ));
    }
    if target_version == 0 {
        return Err((
            400,
            json!({ "code": "invalid_target_version", "message": "Target revert version must be 1 or greater." }),
        ));
    }
    let _guard = operational_docs_write_lock().lock().await;
    let mut docs = load_operational_documents_map(db).await;
    let Some(mut doc) = docs.get(doc_id).cloned() else {
        return Err((
            404,
            json!({ "code": "document_not_found", "message": "Target operational document not found." }),
        ));
    };
    let versions = doc
        .get("versions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let Some(target) = versions
        .iter()
        .find(|v| v.get("version").and_then(Value::as_u64) == Some(target_version))
        .cloned()
    else {
        return Err((
            404,
            json!({ "code": "version_not_found", "message": "Target version to revert was not found." }),
        ));
    };
    let cur_ver = doc
        .get("current_version")
        .and_then(Value::as_u64)
        .unwrap_or(1);
    let next_ver = cur_ver + 1;
    let now_iso = format_utc_now_iso();
    let blocks = target
        .get("blocks")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let md = target
        .get("markdown")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let sha = target
        .get("content_sha256")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let chunks = build_document_chunks(&blocks, &md);
    let distillation = distill_document_to_causal_ontology(doc_id, next_ver, &sha, &blocks, &md);

    let mut next_versions = versions;
    next_versions.push(json!({
        "version": next_ver,
        "version_id": format!("v{next_ver}-{}", sha.chars().take(8).collect::<String>()),
        "parent_version": cur_ver,
        "reverted_from_version": target_version,
        "commit_message": format!("v{target_version} 버전으로 복원 (GitHub식 Revert)"),
        "author": utf8_truncate(actor.trim(), 96),
        "created_at": now_iso,
        "content_sha256": sha,
        "source_artifact_sha256": sha,
        "source_filename": target.get("source_filename").cloned().unwrap_or(json!("")),
        "blocks": blocks,
        "markdown": md,
        "chunks": chunks,
        "distillation": distillation
    }));
    if next_versions.len() > MAX_VERSIONS_PER_DOC {
        let drop_cnt = next_versions.len() - MAX_VERSIONS_PER_DOC;
        next_versions.drain(0..drop_cnt);
    }
    if let Some(obj) = doc.as_object_mut() {
        obj.insert("current_version".to_string(), json!(next_ver));
        obj.insert("updated_at".to_string(), json!(now_iso));
        obj.insert(
            "updated_by".to_string(),
            json!(utf8_truncate(actor.trim(), 96)),
        );
        obj.insert("versions".to_string(), Value::Array(next_versions));
    }
    docs.insert(doc_id.to_string(), doc.clone());
    persist_operational_documents_map(
        db,
        &docs,
        actor,
        "governance.documents.revert",
        idempotency_key,
    )
    .await?;
    let projection_sync = sync_document_projection_atomic(db, &doc).await;
    Ok(json!({
        "persisted": true,
        "reverted_to": target_version,
        "new_version": next_ver,
        "execution_authority": false,
        "projection_sync": projection_sync,
        "document": format_user_doc_for_console(&doc)
    }))
}

pub async fn distill_operational_document_now(
    db: &DbHandle,
    doc_id: &str,
    actor: &str,
    idempotency_key: &str,
) -> Result<Value, (u16, Value)> {
    if !is_valid_user_doc_id(doc_id) {
        return Err((
            400,
            json!({ "code": "invalid_doc_id", "message": "Invalid document ID format." }),
        ));
    }
    let _guard = operational_docs_write_lock().lock().await;
    let mut docs = load_operational_documents_map(db).await;
    let Some(mut doc) = docs.get(doc_id).cloned() else {
        return Err((
            404,
            json!({ "code": "document_not_found", "message": "Operational document to distill was not found." }),
        ));
    };
    let cur_ver = doc
        .get("current_version")
        .and_then(Value::as_u64)
        .unwrap_or(1);
    let mut updated_distill = json!({});
    if let Some(versions) = doc.get_mut("versions").and_then(Value::as_array_mut) {
        if let Some(v) = versions
            .iter_mut()
            .find(|v| v.get("version").and_then(Value::as_u64) == Some(cur_ver))
        {
            let blocks = v
                .get("blocks")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let md = v
                .get("markdown")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let sha = v
                .get("content_sha256")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            updated_distill =
                distill_document_to_causal_ontology(doc_id, cur_ver, &sha, &blocks, &md);
            if let Some(vo) = v.as_object_mut() {
                vo.insert("distillation".to_string(), updated_distill.clone());
            }
        }
    }
    docs.insert(doc_id.to_string(), doc.clone());
    persist_operational_documents_map(
        db,
        &docs,
        actor,
        "governance.documents.distill",
        idempotency_key,
    )
    .await?;
    let projection_sync = sync_document_projection_atomic(db, &doc).await;
    Ok(json!({
        "persisted": true,
        "execution_authority": false,
        "projection_sync": projection_sync,
        "distillation": updated_distill,
        "document": format_user_doc_for_console(&doc)
    }))
}

/// Pure-Rust extraction + security scan + 3-stage deterministic lineage detection
/// for uploaded PDF / PPTX / DOCX / Markdown files.
pub async fn analyze_document_upload(
    db: &DbHandle,
    filename: &str,
    collection: &str,
    content_base64: &str,
) -> Result<Value, (u16, Value)> {
    let clean_name = filename
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(filename)
        .trim();
    if clean_name.is_empty()
        || clean_name.len() > 200
        || clean_name.contains("..")
        || clean_name.chars().any(char::is_control)
    {
        return Err((
            400,
            json!({ "code": "invalid_filename", "message": "Valid filename is required." }),
        ));
    }
    let ext = clean_name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    if !matches!(
        ext.as_str(),
        "pdf" | "pptx" | "docx" | "md" | "markdown" | "txt"
    ) {
        return Err((
            400,
            json!({ "code": "unsupported_format", "message": "Supported formats are PDF, PPTX, DOCX, Markdown (.md), and TXT." }),
        ));
    }
    let raw = decode_base64_bounded(content_base64, MAX_UPLOAD_RAW_BYTES)
        .map_err(|msg| (400, json!({ "code": "invalid_payload", "message": msg })))?;
    let scan_verdict = scan_upload_security(&raw, &ext).map_err(|msg| {
        (
            422,
            json!({ "code": "security_quarantined", "message": msg }),
        )
    })?;
    let artifact_sha = sha256_hex_bytes(&raw);

    let (meta_title, raw_md, raw_blocks) = match ext.as_str() {
        "pptx" => extract_pptx_content(&raw)
            .map_err(|msg| (422, json!({ "code": "extract_failed", "message": msg })))?,
        "docx" => extract_docx_content(&raw)
            .map_err(|msg| (422, json!({ "code": "extract_failed", "message": msg })))?,
        "pdf" => extract_pdf_content(&raw)
            .map_err(|msg| (422, json!({ "code": "extract_failed", "message": msg })))?,
        _ => {
            let txt = String::from_utf8_lossy(&raw).to_string();
            let blks = markdown_to_blocks(&txt);
            (None, txt, blks)
        }
    };
    let (masked_md, masked_cnt) = mask_sensitive_text(&raw_md);
    let final_blocks = if masked_cnt > 0 {
        markdown_to_blocks(&masked_md)
    } else {
        raw_blocks
    };
    let content_sha = sha256_hex_bytes(masked_md.as_bytes());
    let norm_stem = normalize_document_stem(clean_name);
    let suggested_title = meta_title
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| {
            clean_name
                .rsplit_once('.')
                .map_or(clean_name, |(s, _)| s)
                .replace(['_', '-'], " ")
        });
    let canon_col = sanitize_doc_collection(collection);
    let new_tokens = tokenize_for_similarity(&masked_md);
    let stem_tokens = tokenize_for_similarity(&norm_stem);

    // 3-Stage Lineage Detection against existing user documents
    let existing = load_operational_documents_map(db).await;
    let mut exact_duplicate: Option<Value> = None;
    let mut candidates: Vec<(f64, Value)> = Vec::new();

    for (eid, doc) in &existing {
        let cur_ver = doc
            .get("current_version")
            .and_then(Value::as_u64)
            .unwrap_or(1);
        let versions = doc.get("versions").and_then(Value::as_array);
        let latest = versions.and_then(|vs| vs.last());
        let prev_art_sha = latest
            .and_then(|v| v.get("source_artifact_sha256").and_then(Value::as_str))
            .unwrap_or("");
        let prev_content_sha = latest
            .and_then(|v| v.get("content_sha256").and_then(Value::as_str))
            .unwrap_or("");
        if prev_art_sha == artifact_sha || prev_content_sha == content_sha {
            exact_duplicate = Some(json!({
                "doc_id": eid,
                "title": doc.get("title").and_then(Value::as_str).unwrap_or(""),
                "version": cur_ver,
                "reason": "Matching SHA-256 digest (duplicate file)"
            }));
        }
        let doc_stem = doc
            .get("normalized_stem")
            .and_then(Value::as_str)
            .unwrap_or("");
        let doc_title = doc.get("title").and_then(Value::as_str).unwrap_or("");
        let doc_col = doc.get("collection").and_then(Value::as_str).unwrap_or("");
        let prev_md = latest
            .and_then(|v| v.get("markdown").and_then(Value::as_str))
            .unwrap_or("");

        let stem_exact = !norm_stem.is_empty() && doc_stem == norm_stem;
        let doc_stem_tokens = tokenize_for_similarity(&format!("{doc_stem} {doc_title}"));
        let name_sim = if stem_exact {
            1.0
        } else {
            jaccard_similarity(&stem_tokens, &doc_stem_tokens)
        };
        let body_sim = jaccard_similarity(&new_tokens, &tokenize_for_similarity(prev_md));
        let col_bonus = if doc_col == canon_col { 0.08 } else { 0.0 };
        let combined_score = (name_sim * 0.48 + body_sim * 0.44 + col_bonus).min(1.0);

        if combined_score >= 0.30 || stem_exact {
            let mut reasons = Vec::new();
            if stem_exact {
                reasons.push("파일명 계통 스템 일치".to_string());
            } else if name_sim >= 0.45 {
                reasons.push(format!("제목/파일명 유사도 {:.0}%", name_sim * 100.0));
            }
            if body_sim >= 0.25 {
                reasons.push(format!("추출 본문 유사도 {:.0}%", body_sim * 100.0));
            }
            if doc_col == canon_col {
                reasons.push("동일 컬렉션".to_string());
            }
            let diff = compute_line_diff_summary(prev_md, &masked_md);
            candidates.push((
                combined_score,
                json!({
                    "doc_id": eid,
                    "title": doc_title,
                    "current_version": cur_ver,
                    "next_version": cur_ver + 1,
                    "similarity_pct": (combined_score * 100.0).round() as u64,
                    "stem_exact": stem_exact,
                    "reasons": reasons,
                    "diff_summary": diff
                }),
            ));
        }
    }
    candidates.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let top_candidates: Vec<Value> = candidates.into_iter().take(5).map(|(_, v)| v).collect();

    let preview_distillation = distill_document_to_causal_ontology(
        "upload-preview",
        1,
        &content_sha,
        &final_blocks,
        &masked_md,
    );
    let chunks = build_document_chunks(&final_blocks, &masked_md);

    Ok(json!({
        "filename": clean_name,
        "format": ext,
        "size_bytes": raw.len(),
        "scan_verdict": scan_verdict,
        "artifact_sha256": artifact_sha,
        "content_sha256": content_sha,
        "masked_secret_count": masked_cnt,
        "normalized_stem": norm_stem,
        "suggested_title": suggested_title,
        "collection": canon_col,
        "exact_duplicate": exact_duplicate,
        "lineage_candidates": top_candidates,
        "blocks": final_blocks,
        "markdown": masked_md,
        "chunks": chunks,
        "distillation_preview": preview_distillation,
        "execution_authority": false
    }))
}

#[allow(clippy::too_many_arguments)]
pub async fn commit_document_upload(
    db: &DbHandle,
    filename: &str,
    format: &str,
    title: &str,
    collection: &str,
    target_doc_id: Option<&str>,
    blocks: &[Value],
    markdown: &str,
    artifact_sha256: &str,
    commit_message: &str,
    actor: &str,
    idempotency_key: &str,
) -> Result<Value, (u16, Value)> {
    let fallback_msg = format!("파일 업로드 추출 ({filename})");
    let effective_msg = if commit_message.trim().is_empty() {
        fallback_msg.as_str()
    } else {
        commit_message
    };
    save_operational_document_with_upload_meta(
        db,
        target_doc_id,
        title,
        collection,
        Some(blocks),
        Some(markdown),
        effective_msg,
        Some(true),
        None,
        Some((filename, format, artifact_sha256)),
        actor,
        idempotency_key,
    )
    .await
}

pub(super) const MAX_CAUSAL_INFER_NODES: usize = 128;
pub(super) const MAX_CAUSAL_INFER_EDGES: usize = 256;
pub(super) const MAX_CAUSAL_DFS_VISITS: usize = 2048;

/// Runs Pearl Rung 1 (causal paths), Rung 2 (`do(X)` graph surgery + backdoor adjustment),
/// and Rung 3 (Abduction-Action-Prediction Counterfactual & ITE) using
/// `fdai_domain_core::causal_ontology::CausalGraph` over distilled operational documents.
#[allow(clippy::too_many_arguments)]
pub async fn infer_document_causal_ontology(
    db: &DbHandle,
    scope: &str,
    doc_id: Option<&str>,
    treatment: &str,
    outcome: &str,
    do_value: f64,
    observed_map: &BTreeMap<String, f64>,
    inhibitors_map: &BTreeMap<String, Option<bool>>,
    inline_distillation: Option<&Value>,
) -> Result<Value, (u16, Value)> {
    if !do_value.is_finite() {
        return Err((
            400,
            json!({ "code": "invalid_do_value", "message": "A finite intervention value (do_value) is required." }),
        ));
    }
    let mut graph = fdai_domain_core::causal_ontology::CausalGraph::default();
    let mut node_labels: BTreeMap<String, String> = BTreeMap::new();
    let mut node_kinds: BTreeMap<String, String> = BTreeMap::new();
    let mut edge_evidence: Vec<Value> = Vec::new();
    let mut source_docs_used: Vec<Value> = Vec::new();

    let mut ingest_distillation = |distill: &Value,
                                   src_doc_id: &str,
                                   src_title: &str,
                                   src_ver: u64| {
        if let Some(ents) = distill.get("entities").and_then(Value::as_array) {
            for e in ents.iter().take(MAX_CAUSAL_INFER_NODES) {
                if node_labels.len() >= MAX_CAUSAL_INFER_NODES {
                    break;
                }
                let id = e.get("id").and_then(Value::as_str).unwrap_or("");
                if id.is_empty() || id.len() > 96 {
                    continue;
                }
                let lbl = e.get("label").and_then(Value::as_str).unwrap_or(id);
                let kind = e.get("kind").and_then(Value::as_str).unwrap_or("Concept");
                node_labels
                    .entry(id.to_string())
                    .or_insert_with(|| utf8_truncate(lbl, 96));
                node_kinds
                    .entry(id.to_string())
                    .or_insert_with(|| utf8_truncate(kind, 32));
            }
        }
        if let Some(eds) = distill.get("causal_edges").and_then(Value::as_array) {
            for e in eds.iter().take(MAX_CAUSAL_INFER_EDGES) {
                if graph.edges.len() >= MAX_CAUSAL_INFER_EDGES
                    || graph.nodes.len() >= MAX_CAUSAL_INFER_NODES
                {
                    break;
                }
                let from = e.get("from").and_then(Value::as_str).unwrap_or("");
                let to = e.get("to").and_then(Value::as_str).unwrap_or("");
                let weight = e.get("weight").and_then(Value::as_f64).unwrap_or(0.5);
                if from.is_empty()
                    || to.is_empty()
                    || from == to
                    || from.len() > 96
                    || to.len() > 96
                    || !weight.is_finite()
                {
                    continue;
                }
                let inhs: Vec<String> = e
                    .get("unless_inhibitors")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .take(16)
                            .map(|s| utf8_truncate(s, 64))
                            .collect()
                    })
                    .unwrap_or_default();
                let inh_refs: Vec<&str> = inhs.iter().map(String::as_str).collect();
                let mut trial = graph.clone();
                trial.add_edge(from, to, weight.clamp(-10.0, 10.0), &inh_refs);
                if trial.nodes.len() <= MAX_CAUSAL_INFER_NODES && trial.topological_order().is_ok()
                {
                    graph = trial;
                    edge_evidence.push(json!({
                        "from": from,
                        "to": to,
                        "relation": e.get("relation").and_then(Value::as_str).unwrap_or("causes"),
                        "weight": weight.clamp(-10.0, 10.0),
                        "unless_inhibitors": inhs,
                        "evidence_quote": utf8_truncate(e.get("evidence_quote").and_then(Value::as_str).unwrap_or(""), 220),
                        "evidence_loc": utf8_truncate(e.get("evidence_loc").and_then(Value::as_str).unwrap_or(""), 80),
                        "source_doc_id": src_doc_id,
                        "source_doc_title": src_title,
                        "source_version": src_ver
                    }));
                }
            }
        }
    };

    if let Some(inline) = inline_distillation {
        ingest_distillation(inline, doc_id.unwrap_or("inline"), "편집 중 문서", 1);
        source_docs_used.push(
            json!({ "doc_id": doc_id.unwrap_or("inline"), "title": "편집 중 문서", "version": 1 }),
        );
    } else {
        let user_docs = load_operational_documents_map(db).await;
        if scope == "doc" {
            if let Some(target_id) = doc_id {
                if let Some(target_doc) = user_docs.get(target_id) {
                    let is_active = target_doc
                        .get("active")
                        .and_then(Value::as_bool)
                        .unwrap_or(true);
                    if !is_active {
                        return Err((
                            409,
                            json!({
                                "code": "inactive_document_causal_infer_forbidden",
                                "message": "Inactive operational documents are excluded from causal inference. Activate the document and retry."
                            }),
                        ));
                    }
                }
            }
        }
        for (id, doc) in &user_docs {
            let active = doc.get("active").and_then(Value::as_bool).unwrap_or(true);
            if !active {
                continue;
            }
            if scope == "doc" && Some(id.as_str()) != doc_id {
                continue;
            }
            let title = doc.get("title").and_then(Value::as_str).unwrap_or(id);
            let cur_ver = doc
                .get("current_version")
                .and_then(Value::as_u64)
                .unwrap_or(1);
            if let Some(latest) = doc
                .get("versions")
                .and_then(Value::as_array)
                .and_then(|vs| {
                    vs.iter()
                        .find(|v| v.get("version").and_then(Value::as_u64) == Some(cur_ver))
                        .or_else(|| vs.last())
                })
            {
                if let Some(distill) = latest.get("distillation") {
                    ingest_distillation(distill, id, title, cur_ver);
                    source_docs_used
                        .push(json!({ "doc_id": id, "title": title, "version": cur_ver }));
                }
            }
        }
    }
    drop(ingest_distillation);

    if graph.nodes.is_empty() {
        return Err((
            422,
            json!({
                "code": "empty_causal_graph",
                "message": "No causal relationships have been distilled from active documents yet. Add 'cause -> effect' statements or causal rule blocks and run distillation."
            }),
        ));
    }

    let t_id = if graph.nodes.contains(treatment) {
        treatment.to_string()
    } else {
        canonicalize_concept_id(treatment)
    };
    let y_id = if graph.nodes.contains(outcome) {
        outcome.to_string()
    } else {
        canonicalize_concept_id(outcome)
    };
    if !graph.nodes.contains(&t_id) || !graph.nodes.contains(&y_id) {
        return Err((
            400,
            json!({
                "code": "unknown_causal_node",
                "message": "Selected treatment or outcome node does not exist in the distilled causal graph.",
                "available_nodes": graph.nodes.iter().collect::<Vec<_>>()
            }),
        ));
    }

    // Rung 1: Find directed causal paths from t_id -> y_id (bounded DFS)
    let mut paths: Vec<Vec<String>> = Vec::new();
    let mut stack: Vec<(String, Vec<String>)> = vec![(t_id.clone(), vec![t_id.clone()])];
    let mut dfs_visits: usize = 0;
    while let Some((curr, path)) = stack.pop() {
        dfs_visits += 1;
        if paths.len() >= 12 || dfs_visits > MAX_CAUSAL_DFS_VISITS {
            break;
        }
        if curr == y_id && path.len() >= 2 {
            paths.push(path);
            continue;
        }
        if path.len() >= 7 {
            continue;
        }
        for e in &graph.edges {
            if e.from == curr && !path.contains(&e.to) {
                let mut next = path.clone();
                next.push(e.to.clone());
                stack.push((e.to.clone(), next));
            }
        }
    }

    // Rung 2: do(X = do_value) intervention with Graph Surgery + Backdoor discovery
    let zero_exog = BTreeMap::new();
    let inter = graph
        .do_intervention(&t_id, do_value, Some(&y_id), &zero_exog, inhibitors_map)
        .map_err(|msg| {
            (
                422,
                json!({ "code": "intervention_failed", "message": msg }),
            )
        })?;

    // Rung 3: Counterfactual (Abduction -> Action -> Prediction)
    let cf = graph
        .evaluate_counterfactual(observed_map, &t_id, do_value, &y_id, inhibitors_map)
        .map_err(|msg| {
            (
                422,
                json!({ "code": "counterfactual_failed", "message": msg }),
            )
        })?;

    let post_effects: Vec<Value> = inter
        .post_intervention_values
        .iter()
        .map(|(nid, val)| {
            json!({
                "node_id": nid,
                "label": node_labels.get(nid).cloned().unwrap_or_else(|| nid.clone()),
                "kind": node_kinds.get(nid).cloned().unwrap_or_else(|| "Concept".to_string()),
                "value": (*val * 1000.0).round() / 1000.0
            })
        })
        .collect();

    Ok(json!({
        "execution_authority": false,
        "scope": scope,
        "source_documents_used": source_docs_used,
        "graph_summary": {
            "node_count": graph.nodes.len(),
            "edge_count": graph.edges.len(),
            "dag_acyclic": true
        },
        "rung1_association": {
            "treatment": t_id,
            "treatment_label": node_labels.get(&t_id).cloned().unwrap_or_else(|| t_id.clone()),
            "outcome": y_id,
            "outcome_label": node_labels.get(&y_id).cloned().unwrap_or_else(|| y_id.clone()),
            "causal_paths": paths,
            "supporting_edges": edge_evidence
        },
        "rung2_intervention": {
            "do_target": inter.target,
            "do_value": inter.do_value,
            "severed_incoming_edges": inter.severed_incoming_edges,
            "backdoor_adjustment_set": inter.backdoor_adjustment_set,
            "inhibited_edges": inter.inhibited_edges,
            "uncertain_edges": inter.uncertain_edges,
            "post_intervention_effects": post_effects
        },
        "rung3_counterfactual": {
            "treatment": cf.treatment,
            "outcome": cf.outcome,
            "factual_outcome": (cf.factual_outcome * 1000.0).round() / 1000.0,
            "counterfactual_outcome": (cf.counterfactual_outcome * 1000.0).round() / 1000.0,
            "individual_treatment_effect": (cf.individual_treatment_effect * 1000.0).round() / 1000.0,
            "severed_incoming_edges": cf.severed_incoming_edges,
            "uncertain_edges": cf.uncertain_edges,
            "abducted_exogenous": cf.abducted_exogenous
        }
    }))
}

pub(super) fn extract_subscription_scope_from_id(id: &str, props: &Value) -> String {
    if let Some(s) = props
        .get("subscription_id")
        .or_else(|| props.get("subscription"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return utf8_truncate(s, 96);
    }
    let trimmed = id.trim();
    if let Some(first) = trimmed.split('/').next() {
        if first.starts_with("scope-") && first.len() > 6 {
            return utf8_truncate(first, 96);
        }
    }
    let low = trimmed.to_ascii_lowercase();
    if let Some(pos) = low.find("/subscriptions/") {
        let rest = &trimmed[pos + "/subscriptions/".len()..];
        if let Some(seg) = rest.split('/').next().filter(|s| !s.is_empty()) {
            return utf8_truncate(seg, 96);
        }
    }
    "default-subscription".to_string()
}

pub(super) fn extract_resource_group_from_id(id: &str, props: &Value) -> String {
    if let Some(rg) = props
        .get("resource_group")
        .or_else(|| props.get("resourceGroup"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return utf8_truncate(rg, 96);
    }
    let low = id.to_ascii_lowercase();
    for pat in ["/resource-group/", "/resourcegroups/"] {
        if let Some(pos) = low.find(pat) {
            let rest = &id[pos + pat.len()..];
            if let Some(seg) = rest.split('/').next().filter(|s| !s.is_empty()) {
                return utf8_truncate(seg, 96);
            }
        }
    }
    "subscription-root".to_string()
}

pub(super) fn map_ontology_resource_to_security_node(
    id: &str,
    name: &str,
    res_type: &str,
    rg: &str,
    props: &Value,
) -> fdai_contracts::subscription_security::SecurityNode {
    use fdai_contracts::subscription_security::{SecurityNode, SecurityNodeKind};

    let rt_low = res_type.to_ascii_lowercase();
    let id_low = id.to_ascii_lowercase();

    let kind = if rt_low.contains("keyvault")
        || rt_low.contains("key-vault")
        || rt_low.contains("secret")
    {
        SecurityNodeKind::KeyVault
    } else if rt_low.contains("postgres")
        || rt_low.contains("sql")
        || rt_low.contains("cosmos")
        || rt_low.contains("database")
        || rt_low.contains("mysql")
    {
        SecurityNodeKind::Database
    } else if rt_low.contains("storage")
        || rt_low.contains("blob")
        || rt_low.contains("object-storage")
    {
        SecurityNodeKind::StorageAccount
    } else if rt_low.contains("kubernetes") || rt_low.contains("aks") {
        SecurityNodeKind::ContainerCluster
    } else if rt_low.contains("containerregistry") || rt_low.contains("registry") {
        SecurityNodeKind::ContainerRegistry
    } else if rt_low.contains("openai") || rt_low.contains("cognitive") || rt_low.contains("llm") {
        SecurityNodeKind::AiEndpoint
    } else if rt_low.contains("networksecuritygroup") || rt_low.contains("nsg") {
        SecurityNodeKind::NetworkSecurityGroup
    } else if rt_low.contains("publicip")
        || rt_low.contains("public-ip")
        || rt_low.contains("applicationgateway")
        || rt_low.contains("application-gateway")
        || rt_low.contains("loadbalancer")
        || rt_low.contains("load-balancer")
        || rt_low.contains("frontdoor")
        || rt_low.contains("api-gateway")
    {
        SecurityNodeKind::PublicEndpoint
    } else if rt_low.contains("managedidentit")
        || rt_low.contains("managed-identity")
        || rt_low.contains("userassigned")
    {
        SecurityNodeKind::ManagedIdentity
    } else if rt_low.contains("roleassignment") || rt_low.contains("role-assignment") {
        SecurityNodeKind::RoleAssignment
    } else if is_runner_name(name) || id_low.contains("ci-worker") {
        SecurityNodeKind::RunnerHost
    } else {
        SecurityNodeKind::ComputeWorkload
    };

    let mut node = SecurityNode::hardened_default(id, kind, res_type, rg, name);
    node.is_crown_jewel = matches!(
        kind,
        SecurityNodeKind::KeyVault
            | SecurityNodeKind::Database
            | SecurityNodeKind::StorageAccount
            | SecurityNodeKind::ContainerCluster
            | SecurityNodeKind::AiEndpoint
    );
    node.is_evidence_store = kind == SecurityNodeKind::StorageAccount
        && is_evidence_store_name(name);

    let prop_bool = |keys: &[&str]| -> Option<bool> {
        for &k in keys {
            if let Some(v) = props.get(k) {
                if let Some(b) = v.as_bool() {
                    return Some(b);
                }
                if let Some(s) = v.as_str() {
                    let low = s.trim().to_ascii_lowercase();
                    if matches!(low.as_str(), "enabled" | "true" | "allow" | "yes") {
                        return Some(true);
                    }
                    if matches!(low.as_str(), "disabled" | "false" | "deny" | "no") {
                        return Some(false);
                    }
                }
            }
        }
        None
    };

    if kind == SecurityNodeKind::PublicEndpoint {
        node.is_internet_exposed = true;
        node.public_network_access_enabled = true;
    }
    if let Some(pna) = prop_bool(&[
        "publicNetworkAccess",
        "public_network_access_enabled",
        "allowBlobPublicAccess",
    ]) {
        node.public_network_access_enabled = pna;
        if pna && node.is_crown_jewel {
            node.is_internet_exposed = true;
        }
    }
    if let Some(exposed) = prop_bool(&["is_internet_exposed", "public_ip_attached"]) {
        node.is_internet_exposed = exposed;
    }
    if let Some(disable_local) = prop_bool(&["disableLocalAuth", "disable_local_auth"]) {
        node.local_auth_enabled = !disable_local;
    } else if let Some(local_auth) = prop_bool(&["local_auth_enabled", "allowSharedKeyAccess"]) {
        node.local_auth_enabled = local_auth;
    }
    if let Some(purge) = prop_bool(&["enablePurgeProtection", "purge_protection_enabled"]) {
        node.purge_protection_enabled = purge;
    }
    if let Some(lock) = prop_bool(&["has_can_not_delete_lock", "resource_lock_can_not_delete"]) {
        node.resource_lock_can_not_delete = lock;
    }
    if let Some(defender) = prop_bool(&["defender_enabled"]) {
        node.defender_enabled = defender;
    }
    if let Some(guardrail) = prop_bool(&["azure_policy_guardrail_enabled"]) {
        node.azure_policy_guardrail_enabled = guardrail;
    }
    if let Some(tl) = prop_bool(&["trusted_launch_enabled"]) {
        node.trusted_launch_enabled = tl;
    }
    apply_observed_properties(&mut node, &rt_low, props);
    node
}

pub(super) fn map_ontology_link_to_security_relation(
    link_type: &str,
) -> fdai_contracts::subscription_security::SecurityRelation {
    use fdai_contracts::subscription_security::SecurityRelation;
    let low = link_type.trim().to_ascii_lowercase();
    if low.contains("secret") || low.contains("keyvault") {
        SecurityRelation::CanReadSecret
    } else if low.contains("identity") || low.contains("authenticat") {
        SecurityRelation::HasIdentity
    } else if low.contains("role") || low.contains("assign") || low.contains("rbac") {
        SecurityRelation::HasRoleOn
    } else if low.contains("exposes") || low.contains("public") {
        SecurityRelation::ExposesToInternet
    } else if low.contains("write") || low.contains("modif") {
        SecurityRelation::CanWriteData
    } else {
        SecurityRelation::CanRouteTo
    }
}

pub(super) const MAX_SHIELD_PROJECTION_SUBSCRIPTIONS: usize = 64;
pub(super) const MAX_SHIELD_NODES_PER_SUB: usize = 1500;
pub(super) const MAX_ONTOLOGY_PROJECTION_FRESHNESS_SECS: u64 = 86_400 * 30;

/// Evaluates live PostgreSQL `ontology_resource` + `ontology_link` snapshots directly through
/// `fdai_domain_core::subscription_security_shield::evaluate_subscription_defense`.
/// Honestly returns `not-measured` whenever PostgreSQL is unconfigured, unreachable, or has 0 resources.
pub async fn fetch_live_subscription_shield_projection(db: &DbHandle) -> Value {
    use fdai_contracts::subscription_security::{
        AttackPathSeverity, SecurityEdge, SecurityRelation, SubscriptionSecuritySnapshot,
    };
    use fdai_domain_core::subscription_security_shield::{
        evaluate_subscription_defense, SHADOW_AUTONOMY_MODE,
    };

    if !db.is_configured() {
        return json!({
            "measurement_status": "not-measured",
            "reason": "postgres_unconfigured",
            "subscriptions": [],
            "choke_points": [],
            "alerts": [],
            "autonomy_mode": SHADOW_AUTONOMY_MODE,
            "requires_hil_approval": true,
            "execution_authority": false
        });
    }

    let res_sql = "SELECT id, COALESCE(properties->>'name', id), \
         COALESCE(properties->>'type', properties->>'resource_type', object_type), \
         left(COALESCE(properties::text, '{}'), 16384), \
         COALESCE(EXTRACT(EPOCH FROM updated_at)::BIGINT, 0) \
         FROM ontology_resource \
         WHERE object_type = 'Resource' \
         ORDER BY updated_at DESC LIMIT 2500";
    let link_sql = "SELECT from_id, to_id, link_type FROM ontology_link LIMIT 6000";
    let saved_scope_sql = crate::db::EFFECTIVE_AZURE_SCOPE_SELECT;

    let (res_q, link_q, saved_scope_q) = tokio::join!(
        db.query_single_readonly(res_sql),
        db.query_single_readonly(link_sql),
        db.query_single_readonly(saved_scope_sql),
    );
    let Ok(res_rows) = res_q else {
        return json!({
            "measurement_status": "not-measured",
            "reason": "postgres_unreachable",
            "subscriptions": [],
            "choke_points": [],
            "alerts": [],
            "autonomy_mode": SHADOW_AUTONOMY_MODE,
            "requires_hil_approval": true,
            "execution_authority": false
        });
    };
    if res_rows.rows.is_empty() {
        return json!({
            "measurement_status": "not-measured",
            "reason": "no_ontology_resources_observed",
            "subscriptions": [],
            "choke_points": [],
            "alerts": [],
            "autonomy_mode": SHADOW_AUTONOMY_MODE,
            "requires_hil_approval": true,
            "execution_authority": false
        });
    }

    let now_secs = now_unix_secs();
    let mut latest_ts_secs: u64 = 0;
    let mut by_sub: BTreeMap<String, SubscriptionSecuritySnapshot> = BTreeMap::new();
    let mut node_to_sub: HashMap<String, String> = HashMap::with_capacity(res_rows.rows.len());
    let mut graph_nodes: HashMap<String, super::cross_subscription_graph::CrossSubNodeMeta> =
        HashMap::with_capacity(res_rows.rows.len());
    let mut sub_display_names: HashMap<String, String> = HashMap::new();
    let mut unattributed_resources: usize = 0;

    for row in &res_rows.rows {
        let id = cell_str(row, 0);
        if id.is_empty() {
            continue;
        }
        let name = cell_str(row, 1);
        let res_type = cell_str(row, 2);
        let props_raw = cell_str(row, 3);
        let updated_secs = cell_i64(row, 4).unwrap_or(0).max(0) as u64;
        if updated_secs > latest_ts_secs {
            latest_ts_secs = updated_secs;
        }
        let props: Value = serde_json::from_str(&props_raw).unwrap_or_else(|_| json!({}));
        let sub_id = extract_subscription_scope_from_id(&id, &props);
        if crate::repos::overview::is_unattributed_subscription_key(&sub_id) {
            unattributed_resources += 1;
            continue;
        }
        if (res_type.eq_ignore_ascii_case("subscription")
            || res_type.to_ascii_lowercase().ends_with("/subscriptions"))
            && !name.is_empty()
            && name != id
        {
            sub_display_names.insert(sub_id.clone(), name.clone());
        }
        if !by_sub.contains_key(&sub_id) && by_sub.len() >= MAX_SHIELD_PROJECTION_SUBSCRIPTIONS {
            continue;
        }
        let rg = extract_resource_group_from_id(&id, &props);
        let node = map_ontology_resource_to_security_node(&id, &name, &res_type, &rg, &props);
        let obs_ms = (updated_secs as i64).saturating_mul(1000);
        let snap = by_sub.entry(sub_id.clone()).or_insert_with(|| {
            let mut s = SubscriptionSecuritySnapshot::new(sub_id.clone(), obs_ms);
            s.max_freshness_seconds = MAX_ONTOLOGY_PROJECTION_FRESHNESS_SECS;
            s
        });
        if snap.nodes.len() >= MAX_SHIELD_NODES_PER_SUB {
            continue;
        }
        if obs_ms > snap.observed_at_ms {
            snap.observed_at_ms = obs_ms;
        }
        snap.nodes.push(node);
        let (is_entry, is_crown_jewel) = super::cross_subscription_graph::classify_cross_sub_node_roles(&res_type, &name);
        graph_nodes.insert(id.clone(), super::cross_subscription_graph::CrossSubNodeMeta {
            id: id.clone(), name, resource_type: res_type, subscription_id: sub_id.clone(), is_entry, is_crown_jewel,
        });
        node_to_sub.insert(id, sub_id);
    }

    let mut total_links_used: usize = 0;
    let mut all_edges: Vec<super::cross_subscription_graph::CrossSubEdge> = Vec::new();
    if let Ok(link_rows) = link_q {
        for row in &link_rows.rows {
            let from_id = cell_str(row, 0);
            let to_id = cell_str(row, 1);
            let link_type = cell_str(row, 2);
            if from_id.is_empty() || to_id.is_empty() || from_id == to_id {
                continue;
            }
            if let (Some(sub_a), Some(sub_b)) = (node_to_sub.get(&from_id), node_to_sub.get(&to_id))
            {
                total_links_used += 1;
                all_edges.push(super::cross_subscription_graph::CrossSubEdge {
                    from_id: from_id.clone(),
                    to_id: to_id.clone(),
                    link_type: link_type.clone(),
                });
                if sub_a == sub_b {
                    let type_of = |id: &str| {
                        graph_nodes.get(id).map_or("", |n| n.resource_type.as_str())
                    };
                    let relation = if is_identity_binding(&link_type, type_of(&from_id), type_of(&to_id)) {
                        SecurityRelation::HasIdentity
                    } else {
                        map_ontology_link_to_security_relation(&link_type)
                    };
                    if let Some(snap) = by_sub.get_mut(sub_a) {
                        snap.edges.push(SecurityEdge {
                            from: from_id,
                            to: to_id,
                            relation,
                            detail: link_type,
                            port: None,
                            privilege_level: String::new(),
                        });
                    }
                }
            }
        }
    }
    let cross_report = super::cross_subscription_graph::evaluate_cross_subscription_attack_graph(
        &graph_nodes,
        &all_edges,
        &sub_display_names,
    );

    let mut subscriptions_out = Vec::with_capacity(by_sub.len());
    let mut observed_freshness = Vec::with_capacity(by_sub.len());
    let mut choke_points_out = Vec::new();
    let mut alerts_out = cross_report.alerts;
    let mut total_resources: usize = 0;

    for (_sub_id, mut snap) in by_sub {
        let obs_secs = (snap.observed_at_ms.max(0) as u64) / 1000;
        snap.freshness_seconds = if obs_secs > 0 {
            now_secs.saturating_sub(obs_secs)
        } else {
            0
        };
        total_resources += snap.nodes.len();
        let sub_name = sub_display_names.get(&snap.subscription_id).cloned();
        observed_freshness.push(super::cross_subscription_graph::ObservedSubFreshness {
            subscription_id: snap.subscription_id.clone(), subscription_name: sub_name.clone(),
            resource_count: snap.nodes.len(), freshness_seconds: snap.freshness_seconds,
        });
        let assessment = evaluate_subscription_defense(&snap);
        let crit_cnt = assessment.attack_paths.iter().filter(|f| f.severity == AttackPathSeverity::Critical).count();
        subscriptions_out.push(json!({
            "subscription_id": assessment.subscription_id, "subscription_name": sub_name,
            "observed_at_ms": assessment.observed_at_ms, "freshness_seconds": snap.freshness_seconds,
            "evaluated_resources": assessment.evaluated_resources, "evaluated_edges": assessment.evaluated_edges,
            "attack_path_count": assessment.attack_paths.len(), "critical_count": crit_cnt,
            "choke_point_count": assessment.choke_points.len(), "defense_score_100": assessment.defense_score_100,
            "posture_grade": assessment.posture_grade, "stale_evidence_abstained": assessment.stale_evidence_abstained
        }));
        for cp in assessment.choke_points {
            choke_points_out.push(json!({
                "subscription_id": assessment.subscription_id,
                "choke_point": cp
            }));
        }
        for alert in assessment.notifications {
            alerts_out.push(json!({
                "subscription_id": assessment.subscription_id,
                "alert": alert
            }));
        }
    }
    let configured_subs = saved_scope_q
        .ok()
        .and_then(|q| q.rows.first().map(|r| cell_str(r, 0)))
        .map(|raw| super::cross_subscription_graph::parse_saved_scope_sub_uuids(&raw))
        .unwrap_or_default();
    let freshness_report =
        super::cross_subscription_graph::evaluate_subscription_freshness_blindspots(
            &configured_subs,
            &observed_freshness,
            super::cross_subscription_graph::STALE_SUBSCRIPTION_THRESHOLD_SECS,
        );
    alerts_out.extend(freshness_report.alerts);

    choke_points_out.sort_by(|a, b| {
        let ca = a
            .pointer("/choke_point/critical_paths_severed")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let cb = b
            .pointer("/choke_point/critical_paths_severed")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let pa = a
            .pointer("/choke_point/paths_severed")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let pb = b
            .pointer("/choke_point/paths_severed")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        cb.cmp(&ca).then_with(|| pb.cmp(&pa))
    });

    let freshness_seconds = if latest_ts_secs > 0 {
        now_secs.saturating_sub(latest_ts_secs)
    } else {
        0
    };

    json!({
        "measurement_status": "measured",
        "source": "postgres-ontology-shield",
        "observed_at_ms": (latest_ts_secs as i64).saturating_mul(1000),
        "freshness_seconds": freshness_seconds,
        "freshness_bound_seconds": MAX_ONTOLOGY_PROJECTION_FRESHNESS_SECS,
        "total_resources": total_resources,
        "unattributed_resource_count": unattributed_resources,
        "total_links": total_links_used,
        "subscription_count": subscriptions_out.len(),
        "subscriptions": subscriptions_out,
        "cross_subscription_link_count": cross_report.cross_subscription_links.len(),
        "cross_subscription_links": cross_report.cross_subscription_links,
        "cross_subscription_path_count": cross_report.cross_subscription_paths.len(),
        "cross_subscription_paths": cross_report.cross_subscription_paths,
        "cross_subscription_choke_points": cross_report.cross_subscription_choke_points,
        "subscription_freshness": freshness_report.subscription_freshness,
        "stale_subscription_count": freshness_report.stale_count,
        "missing_subscription_count": freshness_report.missing_count,
        "choke_points": choke_points_out,
        "alerts": alerts_out,
        "autonomy_mode": SHADOW_AUTONOMY_MODE,
        "requires_hil_approval": true,
        "execution_authority": false
    })
}

/// Unified minimal-intervention queue of ONLY open High/Critical/KEV unobservable items
/// requiring operator confirmation across Frameworks (MCSB/CAF/WARA/WAF + CSA) and Security CVEs.
/// Strictly read-only (`execution_authority: false`) — never fabricates `0` when DB is unconfigured.
pub async fn fetch_governance_interview_queue(db: &DbHandle) -> Value {
    if !db.is_configured() {
        return json!({
            "measurement_status": "not-measured",
            "reason": "postgres_unconfigured",
            "open_count": 0,
            "items": [],
            "execution_authority": false
        });
    }
    // Each of these futures holds hundreds of KiB of state. Joined inline they overflow the 2 MiB
    // tokio worker stack and abort the whole process, so each one lives on the heap.
    let (mcsb_val, caf_val, cve_val, unknown_val) = tokio::join!(
        Box::pin(fetch_frameworks(db, Some("mcsb"), None, Some(60), Some(0))),
        Box::pin(fetch_frameworks(db, Some("caf"), None, Some(60), Some(0))),
        Box::pin(fetch_security_cves(db, None, Some("high"), None, None, false, Some(30), Some(0))),
        Box::pin(fetch_security_unknown_vulns(db)),
    );
    let mut items: Vec<Value> = Vec::new();
    for fw_val in [&mcsb_val, &caf_val] {
        if let Some(ctrls) = fw_val.get("controls").and_then(Value::as_array) {
            for c in ctrls {
                let req = c.get("interview_request");
                if req.and_then(|r| r.get("status")).and_then(Value::as_str) == Some("open") {
                    items.push(json!({
                        "request_id": req.and_then(|r| r.get("request_id")).and_then(Value::as_str).unwrap_or(""),
                        "domain_kind": "framework",
                        "framework": c.get("framework").and_then(Value::as_str).unwrap_or("mcsb"),
                        "control_id": c.get("control_id").and_then(Value::as_str).unwrap_or(""),
                        "title_ko": c.get("title_ko").and_then(Value::as_str).unwrap_or(""),
                        "severity": c.get("severity").and_then(Value::as_str).unwrap_or("high"),
                        "reason_unobservable_ko": req.and_then(|r| r.get("reason_unobservable_ko")).and_then(Value::as_str).unwrap_or(""),
                        "matched_resource_count": c.pointer("/observation_evidence/summary/matched_total").and_then(Value::as_u64).unwrap_or(0),
                        "observability_tier": c.pointer("/observation_evidence/observability_tier").and_then(Value::as_str).unwrap_or("unobservable_manual")
                    }));
                }
            }
        }
    }
    if let Some(cves) = cve_val.get("cves").and_then(Value::as_array) {
        for c in cves {
            let req = c.get("interview_request");
            if req.and_then(|r| r.get("status")).and_then(Value::as_str) == Some("open") {
                items.push(json!({
                    "request_id": req.and_then(|r| r.get("request_id")).and_then(Value::as_str).unwrap_or(""),
                    "domain_kind": "vulnerability",
                    "framework": "msrc",
                    "control_id": c.get("cve_id").and_then(Value::as_str).unwrap_or(""),
                    "title_ko": c.get("title_ko").and_then(Value::as_str).unwrap_or(""),
                    "severity": c.get("severity").and_then(Value::as_str).unwrap_or("high"),
                    "reason_unobservable_ko": req.and_then(|r| r.get("reason_unobservable_ko")).and_then(Value::as_str).unwrap_or(""),
                    "matched_resource_count": c.pointer("/observation_evidence/summary/matched_total").and_then(Value::as_u64).unwrap_or(0),
                    "observability_tier": c.pointer("/observation_evidence/observability_tier").and_then(Value::as_str).unwrap_or("partially_observed")
                }));
            }
        }
    }
    if let Some(lenses) = unknown_val.get("lenses").and_then(Value::as_array) {
        for l in lenses.iter().take(10) {
            let req = l.get("interview_request");
            if req.and_then(|r| r.get("status")).and_then(Value::as_str) == Some("open") {
                items.push(json!({
                    "request_id": req.and_then(|r| r.get("request_id")).and_then(Value::as_str).unwrap_or(""),
                    "domain_kind": "unknown-vuln",
                    "framework": "unknown-vuln",
                    "control_id": l.get("id").and_then(Value::as_str).unwrap_or(""),
                    "title_ko": l.get("title_ko").and_then(Value::as_str).unwrap_or(""),
                    "severity": "high",
                    "reason_unobservable_ko": req.and_then(|r| r.get("reason_unobservable_ko")).and_then(Value::as_str).unwrap_or(""),
                    "matched_resource_count": 0,
                    "observability_tier": "unobservable_manual"
                }));
            }
        }
    }
    items.sort_by_key(|it| {
        let sev = it.get("severity").and_then(Value::as_str).unwrap_or("high");
        let rank: u8 = if sev.eq_ignore_ascii_case("critical") {
            0
        } else {
            1
        };
        (
            rank,
            it.get("request_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
        )
    });
    let total_open = items.len();
    items.truncate(40);
    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "open_count": total_open,
        "truncated": total_open > 40,
        "minimal_intervention_policy": "critical_high_kev_unobservable_only",
        "items": items,
        "execution_authority": false
    })
}
