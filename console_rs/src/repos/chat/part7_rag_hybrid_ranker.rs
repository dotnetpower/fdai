// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part7_rag_hybrid_ranker` (`HOLE-R2`, `HOLE-R3`):
//! Ranks and deduplicates hybrid keyword + 384D pgvector RAG rows while preserving
//! multi-section uploaded document chunks (including distilled `:causal` summaries).

use super::ChatKnowledgeDocRow;

/// Rank and deduplicate hybrid keyword + 384D pgvector RAG rows (`HOLE-R2`, `HOLE-R3`).
/// Preserves multi-section chunks (including distilled `:causal` summaries) up to a per-document
/// cap and grants a bounded cosine-similarity bonus for `knowledge_chunk` rows (`vec_dist < 0.72`).
#[must_use]
pub fn select_ranked_rag_documents(
    rag_raw_rows: Vec<(String, String, String, String, String, String, f64)>,
    rag_terms: &[String],
    rag_prompt: bool,
) -> Vec<ChatKnowledgeDocRow> {
    let mut rag_candidates: Vec<ChatKnowledgeDocRow> = Vec::new();
    for (src, doc_id, raw_title, section, excerpt, updated_at, vec_dist) in rag_raw_rows {
        let (title, boost) = if src == "knowledge_chunk" {
            (raw_title, 10_i32)
        } else if src == "document_version" {
            (raw_title, 8_i32)
        } else {
            let cat_title = excerpt
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .nth(4)
                .unwrap_or(&doc_id)
                .to_string();
            (cat_title, 2_i32)
        };
        let sec_key = if src == "catalog_document" {
            doc_id.as_str()
        } else {
            section.as_str()
        };
        let title_lc = title.to_ascii_lowercase();
        let sec_lc = sec_key.to_ascii_lowercase();
        let text_lc = excerpt.to_ascii_lowercase();
        let mut kw_score = 0_i32;
        for term in rag_terms {
            if title_lc.contains(term) {
                kw_score += 6;
            }
            if sec_lc.contains(term) {
                kw_score += 4;
            }
            if text_lc.contains(term) {
                kw_score += 3;
            }
        }
        let vec_bonus = if src == "knowledge_chunk" && vec_dist.is_finite() && vec_dist < 0.72 {
            ((1.0 - vec_dist.clamp(0.0, 1.0)) * 14.0).round() as i32
        } else {
            0
        };
        let sc = if kw_score > 0 || vec_bonus > 0 {
            kw_score + vec_bonus + boost
        } else if rag_prompt {
            boost.min(4)
        } else {
            0
        };
        if sc > 0 {
            rag_candidates.push(ChatKnowledgeDocRow {
                source_table: src,
                doc_id,
                title,
                section,
                excerpt,
                updated_at,
                score: sc,
            });
        }
    }
    rag_candidates.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.doc_id.cmp(&b.doc_id))
            .then_with(|| a.section.cmp(&b.section))
    });
    let max_per_doc = if rag_prompt { 3_usize } else { 2_usize };
    let mut seen_sections: std::collections::HashSet<(String, String, String)> =
        std::collections::HashSet::new();
    let mut per_doc_counts: std::collections::HashMap<(String, String), usize> =
        std::collections::HashMap::new();
    let mut out: Vec<ChatKnowledgeDocRow> = Vec::new();
    for d in rag_candidates {
        let sec_norm = d.section.trim().to_ascii_lowercase();
        if !seen_sections.insert((d.source_table.clone(), d.doc_id.clone(), sec_norm)) {
            continue;
        }
        let doc_key = (d.source_table.clone(), d.doc_id.clone());
        let cnt = per_doc_counts.entry(doc_key).or_insert(0);
        if *cnt >= max_per_doc {
            continue;
        }
        *cnt += 1;
        out.push(d);
        if out.len() >= 6 {
            break;
        }
    }
    out
}
