// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule extracted from `domains::chat` (`chat_self_knowledge`).

use super::*;

#[derive(Debug, Deserialize, Default)]
pub(super) struct SelfKnowledgeQueryParams {
    #[serde(default)]
    q: Option<String>,
    #[serde(default)]
    atom_id: Option<String>,
    #[serde(default)]
    limit: Option<usize>,
}

pub(super) static LAST_SK_MANUAL_REFRESH_MS: AtomicU64 = AtomicU64::new(0);
pub(super) const SK_MANUAL_REFRESH_COOLDOWN_MS: u64 = 1_500;

pub(super) fn sanitize_self_knowledge_query(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(512)
        .collect()
}

pub(super) fn is_t0_deterministic_source(source: Option<&str>) -> bool {
    matches!(
        source,
        Some("fdai-t0-fast-path" | "fdai-l0-meta-self-knowledge")
    )
}

pub(super) fn build_hybrid_l0_meta_offline_fallback(
    prompt: &str,
    hits: &[fdai_domain_core::self_knowledge_distiller::SelfKnowledgeHit],
    revision: u64,
) -> String {
    let base = render_t0_concept_answer_ko(prompt, hits, revision);
    if is_english_dominant_prompt(prompt) {
        return format!(
            "{base}\n> **Operational Measurement Notice:** Live operational DB or upstream AI service is currently disconnected (`not-measured`), so verified FDAI product knowledge (L0-Meta) is shown first. Live resource inspection attaches automatically once connectivity is restored.\n"
        );
    }
    format!(
        "{base}\n> **운영 실측 경계 안내:** 현재 실시간 운영 DB 또는 상위 AI 서비스가 미연결(`not-measured`) 상태여서, 검증된 FDAI 제품 지식(L0-Meta) 설명만 먼저 제공합니다. 운영 리소스 조회는 서비스 연결 후 자동으로 결합됩니다.\n"
    )
}

/// Read-only L0-Meta distilled self-knowledge status & lookup API.
/// Offloads filesystem fingerprint/recompilation onto Tokio's blocking pool so async workers never stall.
pub(super) async fn api_chat_self_knowledge_get(
    State(state): State<AppState>,
    Query(params): Query<SelfKnowledgeQueryParams>,
) -> Response {
    let store = state.self_knowledge.clone();
    let Ok(snap) = tokio::task::spawn_blocking(move || store.snapshot()).await else {
        return secure_json_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "self_knowledge_snapshot_failed", "execution_authority": false }),
        );
    };
    let max_hits = params.limit.unwrap_or(5).clamp(1, 20);
    let clean_q = params
        .q
        .as_deref()
        .map(sanitize_self_knowledge_query)
        .filter(|q| !q.is_empty());
    let clean_atom_id = params
        .atom_id
        .as_deref()
        .map(sanitize_self_knowledge_query)
        .filter(|id| !id.is_empty());

    let matches_json: Vec<Value> = if let Some(ref aid) = clean_atom_id {
        snap.atoms
            .iter()
            .filter(|a| a.atom_id.eq_ignore_ascii_case(aid))
            .take(max_hits)
            .map(|a| {
                json!({
                    "score": 1000,
                    "match_reason": "exact_atom_id",
                    "atom": a.to_json(),
                })
            })
            .collect()
    } else if let Some(ref q) = clean_q {
        query_self_knowledge(&snap, q, max_hits)
            .into_iter()
            .map(|h| {
                json!({
                    "score": h.score,
                    "match_reason": h.match_reason,
                    "atom": h.atom.to_json(),
                })
            })
            .collect()
    } else {
        Vec::new()
    };

    secure_json_response(
        StatusCode::OK,
        json!({
            "schema_version": snap.schema_version,
            "revision": snap.revision,
            "fingerprint": snap.fingerprint,
            "source_file_count": snap.source_file_count,
            "atom_count": snap.atoms.len(),
            "edge_count": snap.edges.len(),
            "by_status": snap.status_counts(),
            "recompiled_count": state.self_knowledge.recompiled_count(),
            "last_compile_ms": state.self_knowledge.last_compile_ms(),
            "execution_authority": false,
            "is_tenant_observation": false,
            "matches": matches_json,
        }),
    )
}

/// Forces a bounded deterministic recompilation of L0-Meta distilled self-knowledge from disk.
/// Protected by concurrency write lease, cooldown guard (429), and blocking-pool offload.
pub(super) async fn api_chat_self_knowledge_refresh(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    if let Err(code) = validate_same_origin_write_request(&headers) {
        return secure_json_response(
            StatusCode::FORBIDDEN,
            json!({ "ok": false, "error": code, "execution_authority": false }),
        );
    }
    let Some(_lease) = try_acquire_chat_write_lease() else {
        return secure_json_response(
            StatusCode::TOO_MANY_REQUESTS,
            json!({
                "ok": false,
                "error": "self_knowledge_refresh_busy",
                "execution_authority": false
            }),
        );
    };
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0_u64, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
    if let Err(prev_ms) =
        LAST_SK_MANUAL_REFRESH_MS.try_update(Ordering::AcqRel, Ordering::Acquire, |prev| {
            if prev > 0 && now_ms.saturating_sub(prev) < SK_MANUAL_REFRESH_COOLDOWN_MS {
                None
            } else {
                Some(now_ms)
            }
        })
    {
        return secure_json_response(
            StatusCode::TOO_MANY_REQUESTS,
            json!({
                "ok": false,
                "error": "refresh_cooldown_active",
                "retry_after_ms": SK_MANUAL_REFRESH_COOLDOWN_MS.saturating_sub(now_ms.saturating_sub(prev_ms)),
                "execution_authority": false
            }),
        );
    }

    let store = state.self_knowledge.clone();
    let Ok(outcome) = tokio::task::spawn_blocking(move || store.force_rebuild()).await else {
        return secure_json_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "ok": false, "error": "self_knowledge_rebuild_failed", "execution_authority": false }),
        );
    };
    secure_json_response(
        StatusCode::OK,
        json!({
            "ok": true,
            "recompiled": outcome.recompiled,
            "revision": outcome.revision,
            "fingerprint": outcome.fingerprint,
            "atom_count": outcome.atom_count,
            "edge_count": outcome.edge_count,
            "source_file_count": outcome.source_file_count,
            "recompiled_count": outcome.recompiled_count,
            "last_compile_ms": outcome.last_compile_ms,
            "execution_authority": false,
            "is_tenant_observation": false,
        }),
    )
}

pub(super) fn attach_l0_meta_citations_to_bundle(
    bundle: &mut ChatTurnBundle,
    meta_citations: &[Value],
    is_pure_self_knowledge: bool,
    sk_hits: &[fdai_domain_core::self_knowledge_distiller::SelfKnowledgeHit],
    sk_revision: Option<u64>,
    source_file_count: usize,
) {
    if meta_citations.is_empty() {
        return;
    }
    if is_pure_self_knowledge {
        bundle.citations = meta_citations.to_vec();
        bundle.source_name = "fdai-l0-meta-self-knowledge";
        bundle.topic_tag = "self_knowledge";
        bundle.measurement_state = "measured";
        if let Some(primary) = sk_hits.first() {
            let mut dynamic_followups = Vec::new();
            for rel_id in primary.atom.related_atoms.iter().take(2) {
                let tail = rel_id.split('.').next_back().unwrap_or(rel_id);
                dynamic_followups.push(format!("`{tail}` 개념과 역할을 설명해 줘"));
            }
            if primary.atom.atom_id == "concept.iql" {
                dynamic_followups
                    .push("현재 구독 리소스 분포를 IQL 기준으로 조회해 줘".to_string());
            } else {
                dynamic_followups.push("IQL(Inventory Query Language)이 뭐야?".to_string());
            }
            if !dynamic_followups.is_empty() {
                bundle.followups = dynamic_followups;
            }
        }
        let meta_queries: Vec<Value> = sk_hits
            .iter()
            .take(3)
            .map(|h| {
                json!({
                    "kind": "self_knowledge",
                    "label": format!("L0-Meta 증류 지식 조회 · {}", h.atom.canonical_name_ko),
                    "atom_id": h.atom.atom_id,
                    "status": h.atom.status,
                    "match_reason": h.match_reason,
                    "knowledge_revision": sk_revision.unwrap_or(1),
                    "source_file_count": source_file_count,
                    "execution_authority": false,
                })
            })
            .collect();
        if let Some(last_step) = bundle.trajectory.last_mut().and_then(Value::as_object_mut) {
            last_step.insert(
                String::from("title"),
                Value::String(String::from(
                    "FDAI 증류 제품 지식(L0-Meta) 조회 · 답변 생성",
                )),
            );
            last_step.insert(
                String::from("summary"),
                Value::String(format!(
                    "FDAI 증류 지식 rev.{} (감시 문서 {}건)에서 {}건 매칭 · 인용 {}건",
                    sk_revision.unwrap_or(1),
                    source_file_count,
                    sk_hits.len(),
                    meta_citations.len()
                )),
            );
            last_step.insert(String::from("queries"), Value::Array(meta_queries));
        }
        return;
    }
    let mut next_id = bundle.citations.len() + 1;
    for cite in meta_citations {
        let mut cloned = cite.clone();
        if let Some(obj) = cloned.as_object_mut() {
            obj.insert(String::from("id"), json!(next_id));
        }
        bundle.citations.push(cloned);
        next_id += 1;
    }
}
