// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `document_ontology_projector` (`DOC-01`..`DOC-10`):
//! Atomically projects operational/uploaded documents from `state_kv` into PostgreSQL
//! `ontology_resource`, `ontology_link`, `ontology_topology_bitemporal`, and `knowledge_chunk`,
//! enforces immediate cascade cleanup on update/revert/deactivate/delete, binds mentions to real
//! Azure `ontology_resource` / `Rule` targets, extracts prose & Markdown-table causal links,
//! and synchronously invalidates chat & governance in-memory caches.

#[allow(unused_imports)]
use super::*;

pub(super) const DOC_ONTOLOGY_ID_PREFIX: &str = "doc:";
pub(super) const DOC_ONTOLOGY_OBJECT_TYPE: &str = "EvidenceArtifact";
const MAX_DOC_CHUNKS_PROJECTED: usize = 64;
const MAX_DOC_LINKS_PROJECTED: usize = 48;
const MAX_DOC_CAUSAL_EDGES_PROJECTED: usize = 32;

fn sanitize_bitemporal_relation_type(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .to_ascii_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | ':' | '-') {
                c
            } else {
                '_'
            }
        })
        .take(64)
        .collect();
    if cleaned.is_empty() {
        String::from("depends_on")
    } else {
        cleaned
    }
}

fn build_doc_causal_ref(doc_node_id: &str, endpoint: &str) -> String {
    let ep = endpoint.trim();
    if ep.is_empty() {
        return String::new();
    }
    let full = format!("{doc_node_id}::{ep}");
    utf8_truncate(&full, 500)
}

/// Escape SQL `LIKE` wildcard characters (`\`, `%`, `_`) so a `doc_id` containing underscores
/// never matches sibling documents via `LIKE '...::%' ESCAPE '\'` (`HOLE-R4`).
fn escape_sql_like_prefix(prefix: &str) -> String {
    let mut out = String::with_capacity(prefix.len() + 4);
    for ch in prefix.chars() {
        if matches!(ch, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

/// Resolve the version entry matching `current_version` first, falling back to `versions.last()`
/// so out-of-order version arrays never project a stale version (`HOLE-R5`).
fn find_current_version_entry(doc_record: &Value) -> Option<&Value> {
    let versions = doc_record.get("versions").and_then(Value::as_array)?;
    if let Some(cur_ver) = doc_record.get("current_version").and_then(Value::as_u64) {
        if let Some(found) = versions
            .iter()
            .find(|v| v.get("version").and_then(Value::as_u64) == Some(cur_ver))
        {
            return Some(found);
        }
    }
    versions.last()
}

/// Compute a deterministic, zero-dependency 384-dimensional L2-normalized pgvector literal
/// (`'[0.0123,...]'`) from text tokens and character trigrams so `knowledge_chunk.embedding`
/// satisfies `vector(384) NOT NULL` and supports cosine similarity search offline.
#[must_use]
pub fn compute_deterministic_384_embedding(text: &str) -> String {
    let mut vec = [0.0_f32; 384];
    let norm = text.trim().to_ascii_lowercase();
    let mut count = 0_usize;

    let mut add_feature = |bytes: &[u8], weight: f32| {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        let idx = (h as usize) % 384;
        let sign = if ((h >> 32) & 1) == 0 {
            1.0_f32
        } else {
            -1.0_f32
        };
        vec[idx] += sign * weight;
        count += 1;
    };

    for tok in norm
        .split(|c: char| !(c.is_alphanumeric() || matches!(c, '-' | '_' | '.')))
        .filter(|t| t.len() >= 2)
        .take(512)
    {
        add_feature(tok.as_bytes(), 1.0);
    }
    let chars: Vec<char> = norm.chars().take(1024).collect();
    for win in chars.windows(3) {
        let mut buf = [0_u8; 12];
        let mut len = 0_usize;
        for &c in win {
            let enc = c.encode_utf8(&mut buf[len..]).len();
            len += enc;
        }
        add_feature(&buf[..len], 0.35);
    }

    if count == 0 {
        vec[0] = 1.0;
    } else {
        let norm_sq: f32 = vec.iter().map(|v| v * v).sum();
        let inv = if norm_sq > 1e-12 {
            1.0 / norm_sq.sqrt()
        } else {
            vec[0] = 1.0;
            1.0
        };
        for v in &mut vec {
            *v *= inv;
        }
    }

    let mut out = String::with_capacity(384 * 8 + 4);
    out.push('[');
    for (i, v) in vec.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = std::fmt::Write::write_fmt(&mut out, format_args!("{v:.5}"));
    }
    out.push(']');
    out
}

/// Extract additional causal entities and edges from natural Korean/English prose sentences
/// and Markdown tables (`DOC-08`), complementing `@mention`, `#RULE-`, and `->` arrow syntax.
#[must_use]
pub fn extract_prose_and_table_causal_links(
    doc_id: &str,
    version: u64,
    markdown: &str,
) -> (Vec<Value>, Vec<Value>) {
    let mut entities: BTreeMap<String, Value> = BTreeMap::new();
    let mut edges: Vec<Value> = Vec::new();
    let mut seen: HashSet<(String, String, String)> = HashSet::new();

    let mut reg = |raw: &str, loc: &str| -> String {
        let clean = raw
            .trim()
            .trim_matches(|c: char| {
                matches!(
                    c,
                    '|' | '*' | '`' | '-' | '"' | '\'' | '.' | ',' | ':' | ';'
                )
            })
            .trim();
        let id = canonicalize_concept_id(clean);
        if id.len() < 2 || entities.len() >= 32 {
            return String::new();
        }
        let kind = classify_distilled_entity_kind(clean);
        entities.entry(id.clone()).or_insert_with(|| {
            json!({
                "id": id,
                "label": utf8_truncate(clean, 80),
                "kind": kind,
                "evidence_loc": loc,
                "source_doc_id": doc_id,
                "source_version": version
            })
        });
        id
    };

    let prose_patterns: &[(&str, &str, i32)] = &[
        ("로 인해 ", "causes", 1),
        ("으로 인해 ", "causes", 1),
        (" 발생 시 ", "causes", 1),
        (" 장애 시 ", "causes", 1),
        (" causes ", "causes", 1),
        (" leads to ", "causes", 1),
        (" triggers ", "causes", 1),
        (" mitigates ", "mitigates", -1),
        (" blocks ", "mitigates", -1),
        (" 완화", "mitigates", -1),
        (" 차단", "mitigates", -1),
    ];

    let mut sec = String::from("§ 1 본문");
    for (idx, raw_line) in markdown.lines().take(500).enumerate() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('#') {
            sec = format!(
                "§ {} {}",
                idx + 1,
                utf8_truncate(line.trim_start_matches('#').trim(), 48)
            );
            continue;
        }
        if line.starts_with('|') && line.ends_with('|') && !line.contains("---") {
            let cells: Vec<&str> = line
                .trim_matches('|')
                .split('|')
                .map(str::trim)
                .filter(|c| !c.is_empty())
                .collect();
            if cells.len() >= 2 {
                let first_low = cells[0].to_ascii_lowercase();
                let is_header = matches!(
                    first_low.as_str(),
                    "리소스"
                        | "항목"
                        | "대상"
                        | "원인"
                        | "resource"
                        | "source"
                        | "component"
                        | "cause"
                );
                if !is_header {
                    let from_id = reg(cells[0], &sec);
                    let to_id = reg(cells[1], &sec);
                    if !from_id.is_empty()
                        && !to_id.is_empty()
                        && from_id != to_id
                        && seen.insert((from_id.clone(), to_id.clone(), String::from("depends_on")))
                    {
                        edges.push(json!({
                            "from": from_id,
                            "to": to_id,
                            "relation": "depends_on",
                            "polarity": 1,
                            "inhibitors": [],
                            "evidence_loc": sec,
                            "quote": utf8_truncate(line, 180)
                        }));
                    }
                    if cells.len() >= 3 {
                        let mit_id = reg(cells[2], &sec);
                        if !mit_id.is_empty()
                            && !to_id.is_empty()
                            && mit_id != to_id
                            && seen.insert((
                                mit_id.clone(),
                                to_id.clone(),
                                String::from("mitigates"),
                            ))
                        {
                            edges.push(json!({
                                "from": mit_id,
                                "to": to_id,
                                "relation": "mitigates",
                                "polarity": -1,
                                "inhibitors": [],
                                "evidence_loc": sec,
                                "quote": utf8_truncate(line, 180)
                            }));
                        }
                    }
                }
            }
            continue;
        }
        if line.contains("->") || line.contains('→') {
            continue;
        }
        let low = line.to_ascii_lowercase();
        for &(pat, rel, pol) in prose_patterns {
            if let Some(pos) = low.find(pat) {
                let lhs = line.get(..pos).unwrap_or("").trim();
                let rhs = line.get(pos + pat.len()..).unwrap_or("").trim();
                let lhs_short: String = lhs
                    .split([',', ';', '.'])
                    .next_back()
                    .unwrap_or(lhs)
                    .trim()
                    .chars()
                    .take(60)
                    .collect();
                let rhs_short: String = rhs
                    .split([',', ';', '.'])
                    .next()
                    .unwrap_or(rhs)
                    .trim()
                    .chars()
                    .take(60)
                    .collect();
                if lhs_short.chars().count() >= 2 && rhs_short.chars().count() >= 2 {
                    let from_id = reg(&lhs_short, &sec);
                    let to_id = reg(&rhs_short, &sec);
                    if !from_id.is_empty()
                        && !to_id.is_empty()
                        && from_id != to_id
                        && seen.insert((from_id.clone(), to_id.clone(), rel.to_string()))
                    {
                        edges.push(json!({
                            "from": from_id,
                            "to": to_id,
                            "relation": rel,
                            "polarity": pol,
                            "inhibitors": [],
                            "evidence_loc": sec,
                            "quote": utf8_truncate(line, 180)
                        }));
                    }
                }
                break;
            }
        }
        if edges.len() >= 32 {
            break;
        }
    }

    (entities.into_values().collect(), edges)
}

/// Immediately invalidate both Chat snapshot cache and Governance rule enrichment cache
/// so document creation, edit, revert, toggle-active, or deletion takes effect with zero TTL lag.
pub async fn invalidate_all_document_caches() {
    crate::repos::chat::invalidate_chat_snapshot_cache().await;
    invalidate_rule_enrichment_cache();
}

/// Match document tokens & distilled entity labels against live `ontology_resource` rows in PostgreSQL
/// (`DOC-07`) so `doc:{doc_id}` links directly to real Azure resources and active rules.
pub(super) async fn resolve_live_ontology_targets(
    db: &DbHandle,
    doc_id: &str,
    title: &str,
    markdown: &str,
    distillation: &Value,
) -> Vec<String> {
    if !db.is_configured() {
        return Vec::new();
    }
    let mut tokens: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let collect_tokens = |src: &str, out: &mut std::collections::BTreeSet<String>| {
        for tok in
            src.split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '/' | '.')))
        {
            let t = tok.trim_matches(['.', '/', '-', '_']).to_ascii_lowercase();
            if t.len() >= 4
                && t.len() <= 96
                && (t.contains('-') || t.contains('_') || t.starts_with("rule"))
            {
                out.insert(t);
            }
        }
    };
    collect_tokens(title, &mut tokens);
    collect_tokens(&utf8_truncate(markdown, 16_000), &mut tokens);
    if let Some(ents) = distillation.get("entities").and_then(Value::as_array) {
        for e in ents.iter().take(48) {
            if let Some(lbl) = e.get("label").and_then(Value::as_str) {
                collect_tokens(lbl, &mut tokens);
            }
        }
    }
    if tokens.is_empty() {
        return Vec::new();
    }
    let mut where_parts: Vec<String> = Vec::new();
    for tok in tokens.iter().take(24) {
        let lit = pg_quote_literal(tok);
        where_parts.push(format!(
            "lower(COALESCE(properties->>'name', '')) = {lit} OR lower(id) = {lit}"
        ));
    }
    let self_node_lit = pg_quote_literal(&format!("{DOC_ONTOLOGY_ID_PREFIX}{doc_id}"));
    let sql = format!(
        "SELECT id FROM ontology_resource \
         WHERE id <> {self_node_lit} AND ({}) \
         ORDER BY id ASC LIMIT {MAX_DOC_LINKS_PROJECTED}",
        where_parts.join(" OR ")
    );
    let Ok(qr) = db.query_single_readonly(&sql).await else {
        return Vec::new();
    };
    qr.rows
        .iter()
        .map(|r| cell_str(r, 0))
        .filter(|s| !s.is_empty())
        .collect()
}

/// Build the exact transactional SQL statement batch to purge a document's ontology node,
/// links, bitemporal edges, and RAG chunks (`DOC-03`, `DOC-04`).
#[must_use]
pub fn build_document_purge_sql_batch(doc_id: &str, now_iso: &str) -> Vec<String> {
    let doc_node_id = format!("{DOC_ONTOLOGY_ID_PREFIX}{doc_id}");
    let node_lit = pg_quote_literal(&doc_node_id);
    let edge_prefix_lit = pg_quote_literal(&format!("{}::%", escape_sql_like_prefix(&doc_node_id)));
    let doc_lit = pg_quote_literal(doc_id);
    let now_lit = pg_quote_literal(now_iso);
    vec![
        format!("DELETE FROM knowledge_chunk WHERE doc_id = {doc_lit}"),
        format!("DELETE FROM ontology_link WHERE from_id = {node_lit} OR to_id = {node_lit}"),
        format!(
            "UPDATE ontology_topology_bitemporal SET valid_to = {now_lit}::timestamptz \
             WHERE (source_ref = {node_lit} OR target_ref = {node_lit} \
                OR source_ref LIKE {edge_prefix_lit} ESCAPE '\\' OR target_ref LIKE {edge_prefix_lit} ESCAPE '\\') \
               AND valid_to IS NULL"
        ),
        format!(
            "DELETE FROM ontology_resource WHERE id = {node_lit} AND object_type IN ('{DOC_ONTOLOGY_OBJECT_TYPE}', 'Resource')"
        ),
    ]
}

/// Build the exact transactional SQL statement batch to atomically project an active operational
/// document into `ontology_resource`, `ontology_link`, `ontology_topology_bitemporal`, and `knowledge_chunk`.
#[must_use]
pub fn build_document_projection_sql_batch(
    doc_record: &Value,
    target_resource_ids: &[String],
    now_iso: &str,
) -> Vec<String> {
    let doc_id = doc_record
        .get("doc_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if doc_id.is_empty() {
        return Vec::new();
    }
    let active = doc_record
        .get("active")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    if !active {
        return build_document_purge_sql_batch(doc_id, now_iso);
    }

    let title = doc_record
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or(doc_id);
    let collection = doc_record
        .get("collection")
        .and_then(Value::as_str)
        .unwrap_or("sre-runbooks");
    let cur_ver = doc_record
        .get("current_version")
        .and_then(Value::as_u64)
        .unwrap_or(1);
    let latest_ver = find_current_version_entry(doc_record);
    let content_sha = latest_ver
        .and_then(|v| v.get("content_sha256").and_then(Value::as_str))
        .unwrap_or("");
    let source_filename = doc_record
        .get("original_filename")
        .and_then(Value::as_str)
        .unwrap_or("");
    let distillation = latest_ver
        .and_then(|v| v.get("distillation"))
        .cloned()
        .unwrap_or_else(|| json!({}));
    let mut chunks = latest_ver
        .and_then(|v| v.get("chunks").and_then(Value::as_array))
        .cloned()
        .unwrap_or_default();
    let has_nonempty_chunk = chunks.iter().any(|c| {
        c.get("text")
            .and_then(Value::as_str)
            .is_some_and(|t| !t.trim().is_empty())
    });
    if !has_nonempty_chunk {
        if let Some(md_fallback) = latest_ver
            .and_then(|v| v.get("markdown").and_then(Value::as_str))
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            chunks.push(json!({
                "section": "본문",
                "text": utf8_truncate(md_fallback, 8_000)
            }));
        }
    }

    let doc_node_id = format!("{DOC_ONTOLOGY_ID_PREFIX}{doc_id}");
    let node_lit = pg_quote_literal(&doc_node_id);
    let edge_prefix_lit = pg_quote_literal(&format!("{}::%", escape_sql_like_prefix(&doc_node_id)));
    let doc_lit = pg_quote_literal(doc_id);
    let now_lit = pg_quote_literal(now_iso);

    let mut stmts = Vec::new();
    stmts.push(format!(
        "DELETE FROM knowledge_chunk WHERE doc_id = {doc_lit}"
    ));
    stmts.push(format!(
        "DELETE FROM ontology_link WHERE from_id = {node_lit}"
    ));
    stmts.push(format!(
        "UPDATE ontology_topology_bitemporal SET valid_to = {now_lit}::timestamptz \
         WHERE (source_ref = {node_lit} OR source_ref LIKE {edge_prefix_lit} ESCAPE '\\' OR target_ref LIKE {edge_prefix_lit} ESCAPE '\\') \
           AND valid_to IS NULL"
    ));

    let entity_count = distillation
        .get("entities")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let edge_count = distillation
        .get("causal_edges")
        .or_else(|| distillation.get("edges"))
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let envelope = json!({
        "id": doc_node_id,
        "kind": "governance.document",
        "uri": format!("/governance/documents?doc={doc_id}"),
        "sha256": content_sha,
        "status": "active",
        "classification": "internal",
        "captured_at": now_iso,
        "name": title,
        "type": "governance.document",
        "location": "global",
        "properties": {
            "name": title,
            "doc_id": doc_id,
            "collection": collection,
            "active": true,
            "current_version": cur_ver,
            "content_sha256": content_sha,
            "original_filename": source_filename,
            "providerType": "FDAI.Governance/operationalDocuments",
            "state": "Active",
            "status": "Active",
            "distilled_entity_count": entity_count,
            "distilled_edge_count": edge_count,
            "linked_target_count": target_resource_ids.len(),
            "updated_at": now_iso,
        }
    });
    let env_lit = pg_quote_literal(&envelope.to_string());
    stmts.push(format!(
        "INSERT INTO ontology_resource (id, object_type, properties, revision) \
         VALUES ({node_lit}, '{DOC_ONTOLOGY_OBJECT_TYPE}', {env_lit}::jsonb, {cur_ver}) \
         ON CONFLICT (id) DO UPDATE SET \
           object_type = EXCLUDED.object_type, \
           properties = EXCLUDED.properties, \
           updated_at = NOW(), \
           revision = GREATEST(ontology_resource.revision + 1, EXCLUDED.revision)"
    ));

    let source_ref_lit = pg_quote_literal(&format!("/governance/documents?doc={doc_id}"));
    for (idx, chunk) in chunks.iter().take(MAX_DOC_CHUNKS_PROJECTED).enumerate() {
        let text = chunk
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if text.is_empty() {
            continue;
        }
        let section = chunk
            .get("section")
            .and_then(Value::as_str)
            .unwrap_or("본문");
        let chunk_id = format!("{doc_id}:v{cur_ver}:c{:03}", idx + 1);
        let cid_lit = pg_quote_literal(&chunk_id);
        let text_lit = pg_quote_literal(&utf8_truncate(text, 8_000));
        let emb_lit = pg_quote_literal(&compute_deterministic_384_embedding(text));
        let meta = json!({
            "title": title,
            "filename": source_filename,
            "collection": collection,
            "section": section,
            "version": cur_ver,
            "active": true,
            "content_sha256": content_sha,
            "doc_node_id": doc_node_id,
        });
        let meta_lit = pg_quote_literal(&meta.to_string());
        stmts.push(format!(
            "INSERT INTO knowledge_chunk (chunk_id, doc_id, text, source_ref, embedding, metadata) \
             VALUES ({cid_lit}, {doc_lit}, {text_lit}, {source_ref_lit}, {emb_lit}::vector, {meta_lit}::jsonb) \
             ON CONFLICT (chunk_id) DO UPDATE SET \
               text = EXCLUDED.text, \
               embedding = EXCLUDED.embedding, \
               metadata = EXCLUDED.metadata, \
               created_at = NOW()"
        ));
    }

    for target_id in target_resource_ids.iter().take(MAX_DOC_LINKS_PROJECTED) {
        let tid_lit = pg_quote_literal(target_id);
        let link_props = json!({
            "source_doc_id": doc_id,
            "source_version": cur_ver,
            "collection": collection
        });
        let lp_lit = pg_quote_literal(&link_props.to_string());
        stmts.push(format!(
            "INSERT INTO ontology_link (link_type, from_id, to_id, properties) \
             VALUES ('evidence_concerns_resource', {node_lit}, {tid_lit}, {lp_lit}::jsonb) \
             ON CONFLICT (from_id, link_type, to_id) DO UPDATE SET properties = EXCLUDED.properties"
        ));
        stmts.push(format!(
            "INSERT INTO ontology_topology_bitemporal \
             (subscription_id, source_ref, relation_type, target_ref, weight, unless_inhibitors, graph_generation, valid_from) \
             VALUES ('governance-docs', {node_lit}, 'evidence_concerns_resource', {tid_lit}, 1.0, '[]'::jsonb, {cur_ver}, {now_lit}::timestamptz)"
        ));
    }

    // ULTRA-02: Project distilled document causal_edges into ontology_topology_bitemporal
    // and materialize a structured causal summary RAG chunk for natural-language inference.
    let causal_edges_arr = distillation
        .get("causal_edges")
        .or_else(|| distillation.get("edges"))
        .and_then(Value::as_array);
    if let Some(edges) = causal_edges_arr {
        let mut summary_lines: Vec<String> = Vec::new();
        for edge in edges.iter().take(MAX_DOC_CAUSAL_EDGES_PROJECTED) {
            let from_raw = edge
                .get("from")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let to_raw = edge.get("to").and_then(Value::as_str).unwrap_or("").trim();
            if from_raw.is_empty() || to_raw.is_empty() || from_raw == to_raw {
                continue;
            }
            let rel_clean = sanitize_bitemporal_relation_type(
                edge.get("relation")
                    .and_then(Value::as_str)
                    .unwrap_or("causes"),
            );
            let src_ref = build_doc_causal_ref(&doc_node_id, from_raw);
            let tgt_ref = build_doc_causal_ref(&doc_node_id, to_raw);
            if src_ref.is_empty() || tgt_ref.is_empty() {
                continue;
            }
            let raw_weight = edge.get("weight").and_then(Value::as_f64).unwrap_or(0.7);
            let weight = if raw_weight.is_finite() {
                raw_weight.clamp(-10.0, 10.0)
            } else {
                0.7
            };
            let inhibitors: Vec<String> = edge
                .get("unless_inhibitors")
                .or_else(|| edge.get("inhibitors"))
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .take(8)
                        .map(String::from)
                        .collect()
                })
                .unwrap_or_default();
            let inh_lit = pg_quote_literal(&json!(inhibitors).to_string());
            let src_lit = pg_quote_literal(&src_ref);
            let tgt_lit = pg_quote_literal(&tgt_ref);
            let rel_lit = pg_quote_literal(&rel_clean);
            stmts.push(format!(
                "INSERT INTO ontology_topology_bitemporal \
                 (subscription_id, source_ref, relation_type, target_ref, weight, unless_inhibitors, graph_generation, valid_from) \
                 VALUES ('governance-docs', {src_lit}, {rel_lit}, {tgt_lit}, {weight:.3}, {inh_lit}::jsonb, {cur_ver}, {now_lit}::timestamptz)"
            ));
            if inhibitors.is_empty() {
                summary_lines.push(format!("{from_raw} -[{rel_clean}]-> {to_raw}"));
            } else {
                summary_lines.push(format!(
                    "{from_raw} -[{rel_clean}]-> {to_raw} (unless {})",
                    inhibitors.join(", ")
                ));
            }
        }
        if !summary_lines.is_empty() {
            let summary_text = utf8_truncate(
                &format!(
                    "[문서 증류 인과 온톨로지 · {title} v{cur_ver}]\n{}",
                    summary_lines.join("\n")
                ),
                8_000,
            );
            let cid_lit = pg_quote_literal(&format!("{doc_id}:v{cur_ver}:causal"));
            let text_lit = pg_quote_literal(&summary_text);
            let emb_lit = pg_quote_literal(&compute_deterministic_384_embedding(&summary_text));
            let meta = json!({
                "title": title,
                "filename": source_filename,
                "collection": collection,
                "section": "증류 인과 온톨로지",
                "version": cur_ver,
                "active": true,
                "content_sha256": content_sha,
                "doc_node_id": doc_node_id,
                "causal_edge_count": summary_lines.len(),
            });
            let meta_lit = pg_quote_literal(&meta.to_string());
            stmts.push(format!(
                "INSERT INTO knowledge_chunk (chunk_id, doc_id, text, source_ref, embedding, metadata) \
                 VALUES ({cid_lit}, {doc_lit}, {text_lit}, {source_ref_lit}, {emb_lit}::vector, {meta_lit}::jsonb) \
                 ON CONFLICT (chunk_id) DO UPDATE SET \
                   text = EXCLUDED.text, \
                   embedding = EXCLUDED.embedding, \
                   metadata = EXCLUDED.metadata, \
                   created_at = NOW()"
            ));
        }
    }

    stmts
}

/// Atomically synchronize a document record to PostgreSQL ontology & RAG projections,
/// then synchronously invalidate all in-memory caches.
pub async fn sync_document_projection_atomic(db: &DbHandle, doc_record: &Value) -> Value {
    let doc_id = doc_record
        .get("doc_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    let active = doc_record
        .get("active")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let now_iso = format_utc_now_iso();
    let targets = if active {
        let title = doc_record
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("");
        let latest = find_current_version_entry(doc_record);
        let md = latest
            .and_then(|v| v.get("markdown").and_then(Value::as_str))
            .unwrap_or("");
        let distill = latest
            .and_then(|v| v.get("distillation"))
            .unwrap_or(&Value::Null);
        resolve_live_ontology_targets(db, doc_id, title, md, distill).await
    } else {
        Vec::new()
    };
    let stmts = build_document_projection_sql_batch(doc_record, &targets, &now_iso);
    let persisted = db.execute_document_ontology_dml(&stmts).await;
    invalidate_all_document_caches().await;
    match persisted {
        Ok(()) => json!({
            "projected": true,
            "active": active,
            "doc_node_id": format!("{DOC_ONTOLOGY_ID_PREFIX}{doc_id}"),
            "linked_ontology_targets": targets.len(),
            "statements_executed": stmts.len(),
            "caches_invalidated": true,
            "synced_at": now_iso,
        }),
        Err(reason) => json!({
            "projected": false,
            "active": active,
            "doc_node_id": format!("{DOC_ONTOLOGY_ID_PREFIX}{doc_id}"),
            "linked_ontology_targets": targets.len(),
            "reason": reason,
            "caches_invalidated": true,
            "synced_at": now_iso,
        }),
    }
}

/// Permanently delete an operational document from `state_kv`, purge its ontology node,
/// links, bitemporal edges, and RAG chunks atomically, and immediately invalidate caches (`DOC-03`).
pub async fn delete_operational_document(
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
    let mut docs = stored_documents_to_change(db).await?;
    if docs.remove(doc_id).is_none() {
        return Err((
            404,
            json!({ "code": "document_not_found", "message": "Target operational document not found." }),
        ));
    }
    persist_operational_documents_map(
        db,
        &docs,
        actor,
        "governance.documents.delete",
        idempotency_key,
    )
    .await?;
    let now_iso = format_utc_now_iso();
    let purge_stmts = build_document_purge_sql_batch(doc_id, &now_iso);
    let purge_res = db.execute_document_ontology_dml(&purge_stmts).await;
    invalidate_all_document_caches().await;
    Ok(json!({
        "deleted": true,
        "doc_id": doc_id,
        "doc_node_id": format!("{DOC_ONTOLOGY_ID_PREFIX}{doc_id}"),
        "projection_purged": purge_res.is_ok(),
        "purge_reason": purge_res.err(),
        "caches_invalidated": true,
        "deleted_at": now_iso,
        "execution_authority": false,
    }))
}

/// ULTRA-04: Idempotently reconcile all `state_kv` operational documents into PostgreSQL
/// ontology (`EvidenceArtifact`) and RAG (`knowledge_chunk`) projections, and purge any
/// orphaned `doc:*` rows that no longer exist in `state_kv`.
pub async fn reconcile_all_operational_documents_projections(db: &DbHandle) -> Value {
    let now_iso = format_utc_now_iso();
    if !db.is_configured() {
        return json!({
            "reconciled": false,
            "reason": "db_unconfigured",
            "reconciled_at": now_iso,
        });
    }
    // Without the stored documents every projection would look like an orphan and be deleted.
    let Ok(docs) = stored_documents_to_change(db).await else {
        return json!({ "reconciled": false, "reason": "documents_unreadable", "reconciled_at": now_iso });
    };
    let mut reconciled_active = 0_usize;
    let mut reconciled_inactive = 0_usize;
    let mut failed_count = 0_usize;
    for doc in docs.values() {
        let is_active = doc.get("active").and_then(Value::as_bool).unwrap_or(true);
        let receipt = sync_document_projection_atomic(db, doc).await;
        if receipt.get("projected").and_then(Value::as_bool) == Some(true) {
            if is_active {
                reconciled_active += 1;
            } else {
                reconciled_inactive += 1;
            }
        } else {
            failed_count += 1;
        }
    }

    // Purge any orphaned `doc:*` ontology nodes, `knowledge_chunk` rows (including non-`udoc-*`
    // custom IDs via `metadata->>'doc_node_id'`), and open `ontology_topology_bitemporal` edges
    // absent from `state_kv` (`HOLE-R6`).
    let mut orphan_ids: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let orphan_sql = "SELECT id FROM ontology_resource WHERE id LIKE 'doc:%' \
                      UNION \
                      SELECT CONCAT('doc:', doc_id) FROM knowledge_chunk \
                       WHERE doc_id LIKE 'udoc-%' OR COALESCE(metadata->>'doc_node_id', '') LIKE 'doc:%'";
    if let Ok(qr) = db.query_single_readonly(orphan_sql).await {
        for row in &qr.rows {
            let raw_id = cell_str(row, 0);
            if let Some(doc_id) = raw_id.strip_prefix(DOC_ONTOLOGY_ID_PREFIX) {
                if !doc_id.is_empty() && !docs.contains_key(doc_id) {
                    orphan_ids.insert(doc_id.to_string());
                }
            }
        }
    }
    let bitemp_orphan_sql = "SELECT DISTINCT source_ref FROM ontology_topology_bitemporal \
                             WHERE subscription_id = 'governance-docs' AND valid_to IS NULL AND source_ref LIKE 'doc:%' \
                             LIMIT 256";
    if let Ok(qr) = db.query_single_readonly(bitemp_orphan_sql).await {
        for row in &qr.rows {
            let raw_ref = cell_str(row, 0);
            if let Some(rest) = raw_ref.strip_prefix(DOC_ONTOLOGY_ID_PREFIX) {
                let doc_id = rest.split("::").next().unwrap_or("").trim();
                if !doc_id.is_empty() && !docs.contains_key(doc_id) {
                    orphan_ids.insert(doc_id.to_string());
                }
            }
        }
    }
    let mut purged_orphans = 0_usize;
    for orphan_doc_id in &orphan_ids {
        let purge_stmts = build_document_purge_sql_batch(orphan_doc_id, &now_iso);
        if db.execute_document_ontology_dml(&purge_stmts).await.is_ok() {
            purged_orphans += 1;
        } else {
            failed_count += 1;
        }
    }
    invalidate_all_document_caches().await;
    json!({
        "reconciled": failed_count == 0,
        "total_docs_in_state_kv": docs.len(),
        "reconciled_active": reconciled_active,
        "reconciled_inactive": reconciled_inactive,
        "purged_orphans": purged_orphans,
        "failed_count": failed_count,
        "caches_invalidated": true,
        "reconciled_at": now_iso,
    })
}

/// Spawn a one-shot startup background task that reconciles pre-existing `state_kv`
/// operational documents and cleans any orphaned `doc:*` projections.
pub fn spawn_document_projection_reconciler(db: DbHandle) {
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        let _ = reconcile_all_operational_documents_projections(&db).await;
    });
}
