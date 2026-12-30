// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Regression tests covering HOLE-08, HOLE-09, and HOLE-10 (fail-closed verification status,
//! ontology snapshot staleness warning injection, and compound IAM + absent Azure resource proof).

use super::*;

#[test]
pub(super) fn stale_snapshot_warning_triggers_above_15m_and_stays_quiet_when_fresh() {
    let snap = "2026-12-07T00:00:00Z";
    let base_now = 1_796_601_600_i64;

    assert!(compute_snapshot_staleness_warning(snap, base_now + 300, false).is_none());
    assert!(compute_snapshot_staleness_warning(snap, base_now + 900, false).is_none());

    let warn_ko = compute_snapshot_staleness_warning(snap, base_now + 45 * 60, false);
    assert!(warn_ko.as_deref().is_some_and(|w| {
        w.contains("[STALE_EVIDENCE_WARNING:")
            && w.contains("snapshot_age_minutes=45")
            && w.contains("지연(15분 초과)")
    }));

    let warn_en = compute_snapshot_staleness_warning(snap, base_now + 26 * 3600, true);
    assert!(warn_en.as_deref().is_some_and(|w| {
        w.contains("SEVERE (>24h)") && w.contains("snapshot_age_minutes=1560")
    }));

    assert!(
        compute_snapshot_staleness_warning("2026-12-07T09:00:00+09:00", base_now + 300, false)
            .is_none()
    );
    let warn_kst =
        compute_snapshot_staleness_warning("2026-12-07T09:00:00+09:00", base_now + 30 * 60, false);
    assert!(warn_kst
        .as_deref()
        .is_some_and(|w| w.contains("snapshot_age_minutes=30")));
}

#[test]
pub(super) fn compound_iam_and_absent_azure_resource_preserves_absence_proof_receipt() {
    let req = parse_stream_request(&json!({
        "prompt": "현재 구독의 RBAC 역할 할당 현황과 Cosmos DB 리소스 목록을 알려줘"
    }));
    let mut ev = ChatDbEvidence::default();
    ev.resources_total = 42;
    ev.rbac_identity.total_role_assignments = 8;

    let form = SemanticQuestionForm {
        normalized_question: req.prompt.clone(),
        goal: String::from("inspect_iam_and_cosmos"),
        is_operational: true,
        needs_inference: false,
        needs_forecast: false,
        requested_concepts: vec![String::from("cosmosdb"), String::from("rbac")],
        matched_catalog_types: vec![],
        absent_catalog_types: vec![String::from("microsoft.documentdb/databaseaccounts")],
        related_observed_types: vec![String::from("storage.account")],
        ..Default::default()
    };

    let (ctx, _v_ctx, v_in, _fc_md) =
        build_epistemic_and_verification_payload(&req, &ev, Some(&form), None, &[], None);
    assert!(
        ctx.contains("[VERIFIED ABSENCE RECEIPT]") || ctx.contains("0건"),
        "compound IAM + absent Azure resource query must preserve AbsenceProofReceipt; got:\n{}",
        &ctx[..ctx.len().min(600)]
    );
    assert!(
        v_in.absence_verified,
        "v_in.absence_verified must remain true when an explicit Azure resource type is absent even alongside RBAC"
    );

    // OPT-05 & OPT-06: Stale snapshot propagates into VClaimInput.snapshot_stale, verification_context, and Observation Freshness
    let mut ev_stale = ChatDbEvidence::default();
    ev_stale.resources_total = 10;
    ev_stale.newest_resource_updated_at = String::from("2020-01-01T00:00:00Z");
    let req_stale = parse_stream_request(&json!({ "prompt": "현재 구독 리소스 상태 알려줘" }));
    let (ctx_s, v_ctx_s, v_in_s, _fc_s) =
        build_epistemic_and_verification_payload(&req_stale, &ev_stale, None, None, &[], None);
    assert!(v_in_s.snapshot_stale);
    assert!(v_in_s.snapshot_age_minutes.is_some_and(|m| m > 15));
    assert_eq!(v_ctx_s["snapshot_stale"], true);
    assert!(ctx_s.contains("freshness_status=severe_stale"));

    // W3-03: T0 deterministic DB reply helper appends freshness notice on stale snapshots and stays idempotent
    let mut t0_body = String::from("### 온톨로지 · 운영 현황 요약\n전체 리소스 10건");
    append_stale_snapshot_banner_if_needed(&mut t0_body, "2020-01-01T00:00:00Z", "", false);
    assert!(t0_body.contains("지연된 온톨로지 스냅샷"));
    let len_after_first = t0_body.len();
    append_stale_snapshot_banner_if_needed(&mut t0_body, "2020-01-01T00:00:00Z", "", false);
    assert_eq!(
        t0_body.len(),
        len_after_first,
        "banner append must be idempotent"
    );
}

#[test]
pub(super) fn observer_verified_heartbeat_prevents_false_staleness_and_isolates_breakdown() {
    // 1. Quiet Azure subscription (last ARM mutation 30h ago, healthy observer heartbeat just now) -> fresh
    let now_s = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0_i64, |d| d.as_secs() as i64);
    let fresh_s = now_s - 60;
    let days = fresh_s.div_euclid(86_400);
    let rem = fresh_s.rem_euclid(86_400);
    let (h, m, s) = (rem / 3_600, (rem % 3_600) / 60, rem % 60);
    // Howard Hinnant civil_from_days
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    let year = y + if month <= 2 { 1 } else { 0 };
    let fresh_iso = format!("{year:04}-{month:02}-{day:02}T{h:02}:{m:02}:{s:02}Z");

    assert_eq!(
        select_freshest_observation_iso("2020-01-01T00:00:00Z", &fresh_iso),
        fresh_iso.as_str()
    );
    assert_eq!(
        select_freshest_observation_iso("2026-12-15T00:00:00Z", "2026-11-07T01:58:57Z"),
        "2026-12-15T00:00:00Z"
    );

    let mut ev = ChatDbEvidence::default();
    ev.resources_total = 44_646;
    ev.azure_resources_total = 612;
    ev.connected_nodes = 42_950;
    ev.azure_connected_nodes = 612;
    ev.isolated_by_type = vec![
        (String::from("Change"), 1_623),
        (String::from("ActionType"), 42),
        (String::from("CostObservation"), 30),
        (String::from("SignalType"), 1),
    ];
    ev.newest_resource_updated_at = String::from("2020-01-01T00:00:00Z");
    ev.latest_snapshot_at = fresh_iso.clone();
    ev.latest_snapshot_source = String::from("arm-fast");

    let req = parse_stream_request(&json!({ "prompt": "/ontology 현재 관측 중인 리소스 계통과 연결 상태 분석해 줘" }));
    let (ctx, v_ctx, v_in, _fc) =
        build_epistemic_and_verification_payload(&req, &ev, None, None, &[], None);
    assert!(!v_in.snapshot_stale, "fresh observer heartbeat must clear false staleness");
    assert_eq!(v_ctx["snapshot_stale"], false);
    assert!(ctx.contains("freshness_status=fresh"));
    assert!(ctx.contains("azure_with_recorded_relations=612, azure_without_recorded_relations=0"));
    assert!(ctx.contains("isolated_by_type=[Change=1623, ActionType=42, CostObservation=30, SignalType=1]"));
    assert!(ctx.contains("Ontology Isolation Breakdown Note:"));

    let mut t0_body = String::from("### 온톨로지 · 운영 현황 요약\n");
    append_stale_snapshot_banner_if_needed(&mut t0_body, "2020-01-01T00:00:00Z", &fresh_iso, false);
    assert!(!t0_body.contains("지연된 온톨로지 스냅샷"));

    // 2. Observer actually stopped -> both timestamps stale -> warning STILL triggers
    let mut ev_down = ev.clone();
    ev_down.latest_snapshot_at = String::from("2020-01-02T00:00:00Z");
    let (ctx_down, _vc_down, v_in_down, _) =
        build_epistemic_and_verification_payload(&req, &ev_down, None, None, &[], None);
    assert!(v_in_down.snapshot_stale, "stopped observer must still trigger staleness warning");
    assert!(ctx_down.contains("[STALE_EVIDENCE_WARNING:"));
}

#[test]
pub(super) fn document_ontology_projection_purge_prose_embedding_and_vclaim_slot1_contracts() {
    use crate::db::validate_document_ontology_dml_sql;
    use crate::repos::governance::{
        build_document_projection_sql_batch, build_document_purge_sql_batch,
        compute_deterministic_384_embedding, extract_prose_and_table_causal_links,
    };

    // 1) Deterministic 384D pgvector literal
    let emb = compute_deterministic_384_embedding("AKS cluster failover SOP for pg-orders");
    assert!(emb.starts_with('[') && emb.ends_with(']'));
    assert_eq!(emb.split(',').count(), 384);
    assert_eq!(
        emb,
        compute_deterministic_384_embedding("AKS cluster failover SOP for pg-orders")
    );

    // 2) Prose & Markdown table causal distillation (DOC-08)
    let md = "# 장애 대응 런북\n\nAKS 노드풀 장애 시 PostgreSQL 커넥션 풀이 고갈됩니다.\n\n| 리소스 | 영향 | 완화 |\n| --- | --- | --- |\n| aks-prod-01 | pg-orders | circuit-breaker-v2 |\n";
    let (prose_ents, prose_edges) = extract_prose_and_table_causal_links("udoc-runbook-01", 1, md);
    assert!(!prose_ents.is_empty(), "must distill prose/table entities");
    assert!(
        prose_edges.len() >= 2,
        "must distill prose causal + table depends_on/mitigates edges: {:?}",
        prose_edges
    );

    // 3) Active projection SQL batch & strict DML validator (DOC-01, DOC-04)
    let doc_v2 = json!({
        "doc_id": "udoc-runbook-01",
        "title": "AKS 장애 대응 SOP",
        "collection": "sre-runbooks",
        "active": true,
        "current_version": 2,
        "original_filename": "aks-sop.md",
        "versions": [{
            "version": 2,
            "content_sha256": "deadbeef",
            "chunks": [{"section": "개요", "text": "aks-prod-01 장애 시 pg-orders 연결을 점검한다."}],
            "distillation": { "entities": prose_ents, "causal_edges": prose_edges }
        }]
    });
    let stmts = build_document_projection_sql_batch(
        &doc_v2,
        &[String::from("scope-abc/resource-group/rg-prod/aks-prod-01")],
        "2026-12-07T04:00:00Z",
    );
    assert!(stmts
        .iter()
        .any(|s| s.starts_with("DELETE FROM knowledge_chunk")));
    assert!(stmts.iter().any(
        |s| s.starts_with("INSERT INTO ontology_resource") && s.contains("'EvidenceArtifact'")
    ));
    assert!(stmts
        .iter()
        .any(|s| s.starts_with("INSERT INTO knowledge_chunk") && s.contains(":v2:causal")));
    assert!(stmts
        .iter()
        .any(|s| s.starts_with("INSERT INTO ontology_link")));
    assert!(stmts.iter().any(
        |s| s.starts_with("INSERT INTO ontology_topology_bitemporal")
            && s.contains("doc:udoc-runbook-01::")
    ));
    assert!(stmts
        .iter()
        .any(|s| s.starts_with("UPDATE ontology_topology_bitemporal")
            && s.contains("doc:udoc-runbook-01::%")));
    for s in &stmts {
        assert!(
            validate_document_ontology_dml_sql(s).is_ok(),
            "SQL must pass DML guard: {s}"
        );
    }
    assert!(validate_document_ontology_dml_sql("DROP TABLE ontology_resource").is_err());

    // 4) Deactivated / deleted document emits full purge batch (DOC-03, DOC-04, ULTRA-01, ULTRA-02)
    let mut doc_inactive = doc_v2.clone();
    doc_inactive["active"] = json!(false);
    let purge_from_toggle =
        build_document_projection_sql_batch(&doc_inactive, &[], "2026-12-07T04:05:00Z");
    let purge_direct = build_document_purge_sql_batch("udoc-runbook-01", "2026-12-07T04:05:00Z");
    assert_eq!(purge_from_toggle, purge_direct);
    assert_eq!(purge_direct.len(), 4);
    assert!(purge_direct.iter().any(
        |s| s.starts_with("DELETE FROM ontology_resource") && s.contains("'EvidenceArtifact'")
    ));
    assert!(purge_direct
        .iter()
        .any(|s| s.starts_with("UPDATE ontology_topology_bitemporal")
            && s.contains("doc:udoc-runbook-01::%")));

    // 4b) Fallback chunk generation when chunks array is empty but markdown is non-empty (CRIT-A)
    let doc_md_only = json!({
        "doc_id": "udoc-md-fallback",
        "title": "Markdown Only SOP",
        "collection": "sre-runbooks",
        "active": true,
        "current_version": 1,
        "versions": [{
            "version": 1,
            "content_sha256": "cafebabe",
            "markdown": "# 긴급 조치\npg-orders 장애 시 읽기 전용 복제본으로 페일오버한다.",
            "chunks": [],
            "distillation": { "entities": [], "causal_edges": [] }
        }]
    });
    let fallback_stmts =
        build_document_projection_sql_batch(&doc_md_only, &[], "2026-12-07T04:06:00Z");
    assert!(
        fallback_stmts
            .iter()
            .any(|s| s.starts_with("INSERT INTO knowledge_chunk")),
        "markdown-only document must still project a fallback knowledge_chunk"
    );

    // 5) V-CLAIM Slot 1 registers uploaded document IDs (`udoc-*`) so citations pass V1 (DOC-09)
    let req = parse_stream_request(&json!({ "prompt": "AKS 장애 대응 SOP 내용 알려줘" }));
    let mut ev = ChatDbEvidence::default();
    ev.resources_total = 10;
    ev.rag_documents
        .push(crate::repos::chat::ChatKnowledgeDocRow {
            source_table: String::from("knowledge_chunk"),
            doc_id: String::from("udoc-runbook-01"),
            title: String::from("AKS 장애 대응 SOP"),
            section: String::from("개요"),
            excerpt: String::from("aks-prod-01 장애 시 pg-orders 점검"),
            updated_at: String::from("2026-12-07T04:00:00Z"),
            score: 100,
        });
    let (_ctx, _v_ctx, v_in, _fc) =
        build_epistemic_and_verification_payload(&req, &ev, None, None, &[], None);
    assert!(v_in
        .allowed_identifiers
        .iter()
        .any(|id| id.eq_ignore_ascii_case("udoc-runbook-01")));

    // 6) HOLE-R4: doc_id containing `_` escapes SQL LIKE wildcards with `ESCAPE '\'`
    let purge_under = build_document_purge_sql_batch("udoc_prod_01", "2026-12-07T05:00:00Z");
    assert!(
        purge_under
            .iter()
            .any(|s| s.contains(r"doc:udoc\_prod\_01::%") && s.contains("ESCAPE '\\'")),
        "underscore in doc_id must be escaped in LIKE pattern: {:?}",
        purge_under
    );

    // 7) HOLE-R5: out-of-order versions array projects the exact `current_version` entry
    let doc_unordered = json!({
        "doc_id": "udoc-ver-order",
        "title": "Ordered Version Check",
        "collection": "sre-runbooks",
        "active": true,
        "current_version": 2,
        "versions": [
            { "version": 2, "content_sha256": "sha_v2", "chunks": [{ "section": "v2", "text": "v2 authoritative text" }], "distillation": { "entities": [], "causal_edges": [] } },
            { "version": 1, "content_sha256": "sha_v1", "chunks": [{ "section": "v1", "text": "stale v1 text" }], "distillation": { "entities": [], "causal_edges": [] } }
        ]
    });
    let stmts_unordered =
        build_document_projection_sql_batch(&doc_unordered, &[], "2026-12-07T05:01:00Z");
    assert!(stmts_unordered
        .iter()
        .any(|s| s.contains("v2 authoritative text")));
    assert!(!stmts_unordered.iter().any(|s| s.contains("stale v1 text")));

    // 8) HOLE-R2 & HOLE-R3: multi-section doc keeps content + causal chunk, vector similarity survives without exact keyword, noisy vector rejected
    let ranked = crate::repos::chat::select_ranked_rag_documents(
        vec![
            (
                String::from("knowledge_chunk"),
                String::from("udoc-runbook-01"),
                String::from("AKS 장애 SOP"),
                String::from("개요"),
                String::from("aks-prod-01 장애 대응 절차"),
                String::from("2026-12-07T05:00:00Z"),
                0.25,
            ),
            (
                String::from("knowledge_chunk"),
                String::from("udoc-runbook-01"),
                String::from("AKS 장애 SOP"),
                String::from("증류 인과 온톨로지"),
                String::from("aks_prod_01 -[causes]-> pg_orders"),
                String::from("2026-12-07T05:00:00Z"),
                0.30,
            ),
            (
                String::from("knowledge_chunk"),
                String::from("udoc-semantic-hit"),
                String::from("페일오버 가이드"),
                String::from("복구"),
                String::from("읽기 복제본을 주 서버로 전환하는 절차"),
                String::from("2026-12-07T05:00:00Z"),
                0.35,
            ),
            (
                String::from("knowledge_chunk"),
                String::from("udoc-noise"),
                String::from("관련 없는 회의록"),
                String::from("기타"),
                String::from("점심 메뉴 논의"),
                String::from("2026-12-07T05:00:00Z"),
                0.92,
            ),
        ],
        &[String::from("aks-prod-01")],
        false,
    );
    assert_eq!(
        ranked
            .iter()
            .filter(|d| d.doc_id == "udoc-runbook-01")
            .count(),
        2,
        "must preserve both content chunk and distilled causal ontology chunk for the same doc_id"
    );
    assert!(
        ranked.iter().any(|d| d.doc_id == "udoc-semantic-hit"),
        "vector-similar chunk (dist=0.35) must survive even without exact keyword match"
    );
    assert!(
        !ranked.iter().any(|d| d.doc_id == "udoc-noise"),
        "noisy chunk (dist=0.92) without keyword match must be excluded"
    );

    // 9) HOLE-R8: T0 non-governance_rag replies attach high-relevance uploaded runbook evidence
    let mut t0_body = String::from("### 리소스 상태 요약\naks-prod-01 정상");
    append_strong_rag_evidence_if_needed(&mut t0_body, "resource_states", &ranked, false);
    assert!(t0_body.contains("관련 운영 문서 · 증류 인과 근거"));
    assert!(t0_body.contains("udoc-runbook-01"));
    let mut blocked_body = String::from("blocked");
    append_strong_rag_evidence_if_needed(&mut blocked_body, "sensitive_blocked", &ranked, false);
    assert!(!blocked_body.contains("관련 운영 문서"));
}

/// The chat counts the audit records and reads the newest ones. It never recomputes their hash
/// chain, so no answer, source or query step may say that the records were verified.
#[test]
pub(super) fn chat_answers_do_not_claim_an_integrity_check_they_never_ran() {
    let sources = [
        include_str!("../chat/part5_executed_query_buckets.rs"),
        include_str!("../chat/part7_grounded_citations_and_follo.rs"),
        include_str!("../chat/part8_db_grounded_reply.rs"),
        include_str!("../chat/part9_db_pantheon_discussion.rs"),
        include_str!("../chat_autonomous_tools.rs"),
        include_str!("../../repos/chat/part5_query_chat_evidence_with_for_tail.rs"),
    ];
    for claim in [
        "무결성 검증됨",
        "무결성 검증 완료",
        "무결성 해시",
        "integrity verified",
        "integrity-verified",
    ] {
        for source in sources {
            let found = source
                .lines()
                .find(|line| line.contains(claim) && !line.contains("/evidence/audit"));
            assert!(found.is_none(), "{claim}: {found:?}");
        }
    }
}
