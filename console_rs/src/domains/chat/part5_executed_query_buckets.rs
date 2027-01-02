// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part5_executed_query_buckets` split from `chat`.

#[allow(unused_imports)]
use super::*;

fn compact_sse_preview(raw: &str, max_chars: usize) -> String {
    let trimmed = raw.trim();
    let count = trimmed.chars().count();
    if count <= max_chars {
        return trimmed.to_string();
    }
    let head: String = trimmed.chars().take(max_chars).collect();
    format!("{head} /* +{} chars */", count.saturating_sub(max_chars))
}

pub(super) fn build_executed_query_buckets(ev: &ChatDbEvidence) -> (Vec<Value>, Vec<Value>) {
    let mut oq = Vec::new();
    let mut pq = Vec::new();
    for q in &ev.executed_queries {
        let is_ontology = q.stage == "ontology_resources" || q.stage == "ontology_links";
        let sql_preview = compact_sse_preview(&q.sql, 320);
        let obj = if is_ontology {
            let iql = q
                .iql
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| derive_ontology_iql(q, ev));
            json!({
                "stage": q.stage,
                "title": q.title,
                "iql": compact_sse_preview(&iql, 320),
                "sql": sql_preview,
                "row_count": q.row_count,
                "duration_ms": q.duration_ms,
                "summary": q.summary
            })
        } else {
            json!({
                "stage": q.stage,
                "title": q.title,
                "sql": sql_preview,
                "row_count": q.row_count,
                "duration_ms": q.duration_ms,
                "summary": q.summary
            })
        };
        if is_ontology {
            oq.push(obj);
        } else {
            pq.push(obj);
        }
    }
    (oq, pq)
}

#[cfg(test)]
pub(super) fn build_chat_trajectory(
    req: &ParsedStreamRequest,
    topic_tag: &str,
    measurement_state: &str,
    source_name: &str,
    policy_guard: &str,
    db_evidence: Option<&ChatDbEvidence>,
    history_turns: usize,
    citation_count: usize,
    chunk_count: usize,
) -> Vec<Value> {
    build_chat_trajectory_with_timings(
        req,
        topic_tag,
        measurement_state,
        source_name,
        policy_guard,
        db_evidence,
        history_turns,
        citation_count,
        chunk_count,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_chat_trajectory_with_timings(
    req: &ParsedStreamRequest,
    topic_tag: &str,
    measurement_state: &str,
    source_name: &str,
    policy_guard: &str,
    db_evidence: Option<&ChatDbEvidence>,
    history_turns: usize,
    citation_count: usize,
    chunk_count: usize,
    timings: Option<ChatTurnTimings>,
) -> Vec<Value> {
    let timing = timings.unwrap_or_default();
    let intent_label = intent_label_for_topic(topic_tag);
    if topic_tag == "chitchat" || topic_tag == "general_chat" {
        let mode_label = if source_name == "operator-service" {
            "운영 AI 서비스 실시간 대화"
        } else {
            "Bragi 로컬 대화 응답"
        };
        let intent_ms = timing.intent_ms;
        let gen_ms = timing
            .total_ms
            .saturating_sub(intent_ms)
            .max(timing.generation_ms);
        let input_preview: String = req.prompt.trim().chars().take(120).collect();
        let step1_summary = format!(
            "'{intent_label}' 대화 분류 · 이전 대화 {history_turns}건 반영 · 원장 조회 생략"
        );
        let step2_summary = format!("{mode_label} · {chunk_count}개 구간 출력 완료");
        return vec![
            json!({
                "step": 1,
                "total": 2,
                "phase": "intent",
                "title": "질문 의도 · 대화 맥락 확인",
                "status": "done",
                "duration_ms": intent_ms,
                "input": format!("질문: {input_preview}"),
                "output": step1_summary,
                "summary": step1_summary,
                "details": {
                    "intent": intent_label,
                    "topic": topic_tag,
                    "context": req.context,
                    "selected_node": req.selected_node,
                    "mode": req.mode,
                    "tier": req.tier,
                    "read_only_boundary": true,
                    "policy_guard": policy_guard
                }
            }),
            json!({
                "step": 2,
                "total": 2,
                "phase": "generation",
                "title": "실시간 답변 출력",
                "status": "done",
                "duration_ms": gen_ms,
                "input": format!("의도: {intent_label} · 이전 대화 {history_turns}건"),
                "model_route": mode_label,
                "output": step2_summary,
                "summary": step2_summary,
                "prompt": {
                    "model_route": mode_label,
                    "tier": req.tier,
                    "mode": req.mode,
                    "history_turns": history_turns,
                    "user_prompt": req.prompt
                },
                "details": {
                    "measurement_status": measurement_state,
                    "source": source_name,
                    "citation_count": citation_count,
                    "chunk_count": chunk_count
                }
            }),
        ];
    }

    let keywords = db_evidence
        .map(|ev| ev.keywords.clone())
        .unwrap_or_default();

    let (ont_queries, pol_queries, ont_ms, pol_ms, ont_summary, pol_summary) = if let Some(ev) =
        db_evidence
    {
        let (oq, pq) = build_executed_query_buckets(ev);
        (
            oq,
            pq,
            ev.step_durations_ms[0].saturating_add(ev.step_durations_ms[1]),
            ev.step_durations_ms[2],
            if topic_tag == "resource_groups" && ev.resource_groups_total > 0 {
                format!(
                    "실측 리소스 그룹 {}건 조회 · 온톨로지 리소스 {}건 · 관계 {}건 조회",
                    ev.resource_groups_total, ev.resources_total, ev.links_total
                )
            } else if topic_tag == "inventory_types" && !ev.resource_type_counts.is_empty() {
                format!(
                    "실측 Azure 리소스 {}건({}개 유형 · {}개 리전) · 관계 {}건 조회",
                    ev.azure_resources_total,
                    ev.resource_type_counts.len(),
                    ev.location_counts.len(),
                    ev.links_total
                )
            } else if topic_tag == "resource_states"
                && (!ev.state_anomalies.is_empty() || !ev.key_workload_states.is_empty())
            {
                format!(
                    "실측 상태 전수 점검: 실패 {}건 · 중지/할당해제 {}건 · 주요 워크로드 {}건 조회",
                    ev.failed_resources_total,
                    ev.stopped_or_deallocated_total,
                    ev.key_workload_states.len()
                )
            } else if topic_tag == "recent_changes" {
                format!(
                    "실측 변경·신선도 조회: 최근 24시간 갱신 {}건 · 리소스 변경 {}건 · 감사 {}건",
                    ev.resources_updated_24h, ev.transitions_24h, ev.audits_24h
                )
            } else if topic_tag == "iam_identity" {
                format!(
                        "구독 RBAC 역할 할당 {}건 중 User {}명({}건) · ServicePrincipal {}개({}건) · 관리 ID {}개 실측",
                        ev.rbac_identity.total_role_assignments,
                        ev.rbac_identity.user_distinct_count,
                        ev.rbac_identity.user_assignment_count,
                        ev.rbac_identity.service_principal_distinct_count,
                        ev.rbac_identity.service_principal_assignment_count,
                        ev.rbac_identity.managed_identity_resources_total
                    )
            } else if topic_tag == "hil" {
                format!(
                    "승인 대기열(HIL) 원장 조회: 대기 {}건 실측 (7대 안전장치 경계 확인)",
                    ev.hil_pending_total
                )
            } else if matches!(
                topic_tag,
                "unavailable" | "live_monitor" | "telemetry_unavailable"
            ) {
                live_monitor_bucket_lookup_summary(topic_tag, ev)
            } else if topic_tag == "rules" || topic_tag == "policy_absent" {
                format!(
                    "거버넌스 규칙 원장 조회: 활성 규칙 {}개 · 정책 {}개 · 통제 {}개",
                    ev.rules_total, ev.policies_total, ev.framework_controls_total
                )
            } else if topic_tag == "trace" {
                format!(
                    "운영 이력 원장 조회: 감사 기록 {}건 (최신 #{})",
                    ev.audits_total,
                    ev.latest_audit_seq.unwrap_or(0)
                )
            } else if topic_tag == "risks" {
                format!(
                    "인시던트 운영 원장 조회: 전체 {}건 확인",
                    ev.incidents_total
                )
            } else {
                format!(
                    "온톨로지 리소스 {}건(매칭 {}건) · 관계 {}건(연관 {}건) 조회",
                    ev.resources_total,
                    ev.matched_resources.len(),
                    ev.links_total,
                    ev.matched_links.len()
                )
            },
            match topic_tag {
                "iam_identity" => format!(
                    "구독 RBAC 역할 할당 {}건 · Entra ID UPN 미수집 경계 대조",
                    ev.rbac_identity.total_role_assignments
                ),
                "hil" => format!(
                    "승인 대기열(HIL) {}건 · 조회 전용 정책 경계 확인",
                    ev.hil_pending_total
                ),
                "live_monitor" => format!(
                    "관측 소스 헬스 · 인시던트 {}건 · 승인 대기 {}건 대조",
                    ev.incidents_total, ev.hil_pending_total
                ),
                "unavailable" | "telemetry_unavailable" => {
                    String::from("미측정 지표 0 대체 금지 계약 검증 완료")
                }
                "rules" | "policy_absent" => format!(
                    "활성 규칙 {}개 · 정책 {}개 대조",
                    ev.rules_total, ev.policies_total
                ),
                "trace" => format!("운영 이력 {}건 조회", ev.audits_total),
                "risks" => format!("인시던트 {}건 우선순위 대조", ev.incidents_total),
                _ => format!(
                    "활성 규칙 {}개 · 정책 {}개 · 인시던트 {}건 · 운영 이력 {}건 대조",
                    ev.rules_total, ev.policies_total, ev.incidents_total, ev.audits_total
                ),
            },
        )
    } else {
        (
            Vec::new(),
            Vec::new(),
            0_u64,
            0_u64,
            "로컬 DB 미연결: 온톨로지 쿼리 미실행 (미측정 경계 유지)".to_string(),
            if req.mutation_blocked {
                "조회 전용 정책 가드에서 직접 변경 요청을 차단했습니다.".to_string()
            } else {
                "상위 운영 서비스 및 DB 미연결: 조회 전용 경계만 확인".to_string()
            },
        )
    };

    let system_prompt = format!(
        "[FDAI Grounded Operations Prompt · Read-Only]\n\
         - 원칙: 온톨로지·인시던트·운영 이력 실측 자료만 인용하며 미측정 지표는 0이나 예제 값으로 대체하지 않는다.\n\
         - 안전 경계: read_only_boundary=true (policy_guard={policy_guard}), 모든 상태 변경은 7대 안전장치 및 승인 요청(/operations/hil-queue) 경로로만 안내한다.\n\
         - 응답 형식: 핵심 요약 → 참고 항목(인라인 출처 [1..N]) → 구조화 마크다운 표 · 로컬 시각(KST) 기준."
    );
    let grounding_context = if let Some(ev) = db_evidence {
        let res_names: Vec<String> = ev
            .matched_resources
            .iter()
            .take(4)
            .map(|r| display_name_for_entity(&r.id, &r.object_type, &r.name))
            .collect();
        let inc_list: Vec<String> = ev
            .incidents
            .iter()
            .take(3)
            .map(|i| {
                format!(
                    "{} ({} · 심각도 {} · {})",
                    i.incident_number,
                    human_vertical_ko(&i.vertical),
                    human_severity_ko(&i.severity),
                    human_state_ko(&i.state)
                )
            })
            .collect();
        format!(
            "scope={} | selected_node={} | resources={} (azure={}, resource_groups={}) | links={} | rules={} | policies={} | audits={} (latest_kst={})\n\
             matched_resources=[{}]\n\
             incidents=[{}]",
            req.context,
            req.selected_node,
            ev.resources_total,
            ev.azure_resources_total,
            ev.resource_groups_total,
            ev.links_total,
            ev.rules_total,
            ev.policies_total,
            ev.audits_total,
            format_iso_utc_to_kst(&ev.latest_audit_at),
            res_names.join(", "),
            inc_list.join(", ")
        )
    } else {
        format!(
            "scope={} | selected_node={} | state={} (no live DB snapshot)",
            req.context, req.selected_node, measurement_state
        )
    };
    let model_route = if req.mutation_blocked {
        "안전 정책 가드 (변경 차단)"
    } else if source_name == "operator-service" {
        "운영 AI 서비스 실시간 분석"
    } else if source_name == "postgres-direct" {
        "결정적 데이터 분석 (로컬 실측 원장)"
    } else {
        "조회 전용 안전 안내"
    };

    let intent_ms = timing.intent_ms;
    let measured_db_sum = ont_ms.saturating_add(pol_ms);
    let ont_dur_ms = if db_evidence.is_some() {
        let extra = timing
            .db_query_ms
            .unwrap_or(0)
            .saturating_sub(measured_db_sum);
        ont_ms.saturating_add(extra)
    } else {
        0
    };
    let pol_dur_ms = if db_evidence.is_some() { pol_ms } else { 0 };
    let prompt_ms = timing.prompt_assembly_ms;
    let pre_gen_ms = intent_ms
        .saturating_add(ont_dur_ms)
        .saturating_add(pol_dur_ms)
        .saturating_add(prompt_ms);
    let gen_dur_ms = timing
        .total_ms
        .saturating_sub(pre_gen_ms)
        .max(timing.generation_ms);

    let step1_summary = format!(
        "'{intent_label}' 질문 분류 · 조회 범위({}) · 조회 전용 경계 확인",
        req.context
    );
    let step4_summary =
        format!("{model_route} · 이전 대화 {history_turns}건 반영 · 실측 자료 정리 완료");
    let step5_summary =
        format!("참고 출처 {citation_count}건 연결 · {chunk_count}개 구간 실시간 출력 완료");
    let ont_input = if keywords.is_empty() {
        format!("조회 범위({}) 전체 실측 인벤토리", req.context)
    } else {
        format!(
            "키워드({}) · 조회 범위({})",
            keywords.join(", "),
            req.context
        )
    };

    vec![
        json!({
            "step": 1,
            "total": 5,
            "phase": "intent",
            "title": "질문 의도 · 조회 범위 확인",
            "status": "done",
            "duration_ms": intent_ms,
            "input": format!("조회 범위({}) · 대상({})", req.context, req.selected_node),
            "output": step1_summary,
            "summary": step1_summary,
            "details": {
                "intent": intent_label,
                "topic": topic_tag,
                "context": req.context,
                "selected_node": req.selected_node,
                "mode": req.mode,
                "tier": req.tier,
                "keywords": keywords,
                "read_only_boundary": true,
                "policy_guard": policy_guard
            }
        }),
        json!({
            "step": 2,
            "total": 5,
            "phase": "ontology_query",
            "title": "리소스 현황 · 연결 관계 조회",
            "status": "done",
            "duration_ms": ont_dur_ms,
            "input": ont_input,
            "output": ont_summary,
            "summary": ont_summary,
            "queries": ont_queries
        }),
        json!({
            "step": 3,
            "total": 5,
            "phase": "policy_audit",
            "title": "운영 규칙 · 인시던트 · 감사 기록 대조",
            "status": "done",
            "duration_ms": pol_dur_ms,
            "input": format!("규칙 · 인시던트 · 운영 이력 대조 ({})", req.context),
            "output": pol_summary,
            "summary": pol_summary,
            "queries": pol_queries
        }),
        json!({
            "step": 4,
            "total": 5,
            "phase": "prompt_assembly",
            "title": "자료 정리 · 답변 설계",
            "status": "done",
            "duration_ms": prompt_ms,
            "input": format!("실측 자료 + 이전 대화 {history_turns}건 조합"),
            "output": step4_summary,
            "summary": step4_summary,
            "details": {
                "model_route": model_route,
                "tier": req.tier,
                "mode": req.mode,
                "history_turns": history_turns,
                "context": req.context,
                "selected_node": req.selected_node
            }
        }),
        json!({
            "step": 5,
            "total": 5,
            "phase": "generation",
            "title": "내용 확인 · 실시간 답변 출력",
            "status": "done",
            "duration_ms": gen_dur_ms,
            "input": format!("{model_route} · 근거 인용 {citation_count}건"),
            "model_route": model_route,
            "output": step5_summary,
            "summary": step5_summary,
            "prompt": {
                "model_route": model_route,
                "tier": req.tier,
                "mode": req.mode,
                "history_turns": history_turns,
                "system_prompt": system_prompt,
                "grounding_context": grounding_context,
                "user_prompt": req.prompt
            },
            "details": {
                "measurement_status": measurement_state,
                "source": source_name,
                "citation_count": citation_count,
                "chunk_count": chunk_count
            }
        }),
    ]
}

#[cfg(test)]
pub(super) fn build_chat_turn_bundle(
    req: &ParsedStreamRequest,
    upstream: &UpstreamStreamResult,
    db_evidence: Option<&ChatDbEvidence>,
    history_turns: usize,
) -> ChatTurnBundle {
    build_chat_turn_bundle_with_timings(req, upstream, db_evidence, history_turns, None)
}

#[cfg(test)]
pub(super) fn build_chat_turn_bundle_with_timings(
    req: &ParsedStreamRequest,
    upstream: &UpstreamStreamResult,
    db_evidence: Option<&ChatDbEvidence>,
    history_turns: usize,
    timings: Option<ChatTurnTimings>,
) -> ChatTurnBundle {
    build_chat_turn_bundle_with_timings_and_focus(
        req,
        upstream,
        db_evidence,
        None,
        history_turns,
        timings,
    )
}

pub(super) fn build_chat_turn_bundle_with_timings_and_focus(
    req: &ParsedStreamRequest,
    upstream: &UpstreamStreamResult,
    db_evidence: Option<&ChatDbEvidence>,
    focus_ev: Option<&crate::repos::chat_focus_resolver::FocusLedgerEvidence>,
    history_turns: usize,
    timings: Option<ChatTurnTimings>,
) -> ChatTurnBundle {
    let t_bundle = Instant::now();
    let conv_kind = classify_conversational_kind(&req.prompt);
    let upstream_measured = !req.mutation_blocked
        && upstream.reachable
        && upstream.status == 200
        && upstream.answer.is_some();
    let is_local_conversational = !req.mutation_blocked
        && !upstream_measured
        && (conv_kind.skips_db_lookup()
            || (conv_kind == ConversationalKind::GeneralOpenEnded
                && !db_evidence.is_some_and(|ev| ev.keyword_matched)));

    let is_l0_meta = upstream.source.as_deref() == Some("fdai-l0-meta-self-knowledge");
    let upstream_explicitly_unverified = upstream
        .verification
        .as_ref()
        .and_then(|v| v.get("status"))
        .and_then(Value::as_str)
        .is_some_and(|s| s.eq_ignore_ascii_case("unverified"));
    let db_measured = !req.mutation_blocked
        && !upstream_measured
        && !is_local_conversational
        && db_evidence.is_some();
    let has_grounded_evidence = is_l0_meta
        || db_evidence.is_some()
        || (upstream_measured && !upstream_explicitly_unverified);
    // Tier t1 reads the ledger on purpose; every other turn that gets here asked a model.
    let no_model_answer = is_no_model_answer_turn(req, upstream, conv_kind);
    let is_measured =
        !no_model_answer && ((upstream_measured && has_grounded_evidence) || db_measured);

    let measurement_state = if is_measured {
        "measured"
    } else {
        "not-measured"
    };
    let source_name = if upstream_measured {
        "operator-service"
    } else if is_local_conversational {
        "console-v1-conversation"
    } else if db_measured {
        "postgres-direct"
    } else {
        "console-v1-rust"
    };
    let policy_guard = if req.mutation_blocked {
        "read_only_mutation_blocked"
    } else {
        "read_only_enforced"
    };

    let (answer_text, citations, proposal_draft, followups, topic_tag) = if req.mutation_blocked {
        build_mutation_blocked_reply(req)
    } else if let Some(up_answer) = &upstream.answer {
        if conv_kind != ConversationalKind::Operational
            || upstream.source.as_deref() == Some("console-v1-conversation")
            || is_clean_conversational_or_meta_prompt(&req.prompt)
        {
            let (_fallback, _cites, _prop, next_chips, tag) =
                build_conversational_reply(req, conv_kind, history_turns);
            (up_answer.clone(), Vec::new(), None, next_chips, tag)
        } else if let Some(db_ev) = db_evidence {
            let (_db_body, cites, proposal, next_chips, tag) =
                build_db_grounded_reply_with_focus(req, db_ev, focus_ev);
            (up_answer.clone(), cites, proposal, next_chips, tag)
        } else {
            // Epistemic anti-false-groundedness guard: when db_evidence is absent (0 DB reads),
            // never fabricate boilerplate citations or incident proposal drafts.
            let (_boilerplate_cites, _proposal, next_chips, tag) =
                build_domain_evidence(req, false);
            (up_answer.clone(), Vec::new(), None, next_chips, tag)
        }
    } else if is_local_conversational {
        build_conversational_reply(req, conv_kind, history_turns)
    } else if let Some(db_ev) = db_evidence {
        build_db_grounded_reply_with_focus(req, db_ev, focus_ev)
    } else {
        build_offline_read_only_reply(req)
    };

    let is_en_ans =
        is_english_dominant_prompt(&req.raw_prompt);
    let answer_text = if no_model_answer {
        let notice = no_model_answer_notice(is_en_ans, db_measured, upstream.status);
        format!("{notice}\n\n{answer_text}")
    } else {
        answer_text
    };
    let mut answer_text = without_input_marks(&redact_sensitive_text(&req.answer_with_azure_ids(&answer_text, is_en_ans)), is_en_ans)
        .replace(
            "V-CLAIM",
            if is_en_ans {
                "evidence verification"
            } else {
                "근거 대조 검증"
            },
        )
        .replace(
            "v_claim_guard",
            if is_en_ans {
                "evidence check guard"
            } else {
                "근거 대조 가드"
            },
        )
        .replace(
            "fail_closed_verified_evidence",
            if is_en_ans {
                "confirmed summary applied"
            } else {
                "확인된 자료 요약 적용"
            },
        )
        .replace(" — ", " · ")
        .replace('—', "-");
    if is_en_ans {
        answer_text = answer_text
            .replace("target_in_snapshot=false", "not in current snapshot")
            .replace("target_in_snapshot=true", "in current snapshot")
            .replace("cross_sub=true", "cross-subscription target")
            .replace("cross_sub=false", "same-subscription target");
    } else {
        answer_text = answer_text
            .replace(
                "Observed Running / Succeeded Key Workloads",
                "관측된 정상 가동 주요 워크로드",
            )
            .replace("target_in_snapshot=false", "현재 스냅샷 미포함")
            .replace("target_in_snapshot=true", "현재 스냅샷 포함")
            .replace("cross_sub=true", "타 구독 대상")
            .replace("cross_sub=false", "동일 구독 대상");
    }
    let verified_epistemic_raw = upstream
        .verification
        .as_ref()
        .and_then(|v| v.get("epistemic_mode"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let verified_epistemic = if matches!(
        verified_epistemic_raw,
        "ontology_inference" | "ontology_forecast" | "verified_absence" | "l0_meta_self_knowledge"
    ) {
        verified_epistemic_raw
    } else if verified_epistemic_raw.is_empty() && !is_clean_conversational_or_meta_prompt(&req.prompt) {
        match detect_epistemic_request_fallback(&req.prompt) {
            Some(EpistemicMode::OntologyInference) => "ontology_inference",
            Some(EpistemicMode::OntologyForecast) => "ontology_forecast",
            _ => verified_epistemic_raw,
        }
    } else {
        verified_epistemic_raw
    };
    if !req.mutation_blocked && topic_tag != "focused_item" && !answer_text.trim().is_empty() {
        if verified_epistemic == "ontology_inference"
            && !answer_text.contains("[추론 안내]")
            && !answer_text.contains("[Inference Notice]")
        {
            let banner = if is_en_ans {
                "> **[Inference Notice]** This answer includes **ontology-grounded inference** derived from observed facts. Distinguish verified observations from inferred hypotheses.\n\n"
            } else {
                "> **[추론 안내]** 이 답변에는 실측 온톨로지 관측 사실을 바탕으로 도출한 **추론·분석**이 포함되어 있습니다. 확정된 관측 사실과 추론(가설)을 구분해 확인하세요.\n\n"
            };
            answer_text = format!("{banner}{answer_text}");
        } else if verified_epistemic == "ontology_forecast"
            && !answer_text.contains("[예측·추론 안내]")
            && !answer_text.contains("[Forecast & Inference Notice]")
        {
            let banner = if is_en_ans {
                "> **[Forecast & Inference Notice]** This answer includes a **projection/inference** based on observed data and trends, not a guaranteed future fact.\n\n"
            } else {
                "> **[예측·추론 안내]** 이 답변에는 현재 관측 데이터와 추세를 바탕으로 한 **예측·추론**이 포함되어 있으며, 확정된 미래 사실이 아닙니다.\n\n"
            };
            answer_text = format!("{banner}{answer_text}");
        }
    }
    let has_grounded_db = !req.mutation_blocked
        && !is_local_conversational
        && db_evidence
            .is_some_and(|ev| conv_kind == ConversationalKind::Operational || ev.keyword_matched);
    let agent_discussion = if req.mode == "discussion" {
        if let Some(db_ev) = db_evidence.filter(|_| has_grounded_db) {
            build_db_pantheon_discussion(req, db_ev)
        } else {
            build_pantheon_discussion(req, is_measured)
        }
    } else {
        Vec::new()
    };

    let chunk_count = split_stream_chunks(&answer_text).len();
    let local_gen_ms = u64::try_from(t_bundle.elapsed().as_millis()).unwrap_or(0);
    let effective_timings = match timings {
        Some(mut t) => {
            t.generation_ms = t.generation_ms.saturating_add(local_gen_ms);
            t.total_ms = t.total_ms.saturating_add(local_gen_ms);
            Some(t)
        }
        None => Some(ChatTurnTimings {
            intent_ms: 0,
            db_query_ms: None,
            prompt_assembly_ms: 0,
            generation_ms: upstream.elapsed_ms.saturating_add(local_gen_ms),
            total_ms: upstream.elapsed_ms.saturating_add(local_gen_ms),
        }),
    };
    let mut trajectory = build_chat_trajectory_with_timings(
        req,
        topic_tag,
        measurement_state,
        source_name,
        policy_guard,
        db_evidence.filter(|_| has_grounded_db),
        history_turns,
        citations.len(),
        chunk_count,
        effective_timings,
    );
    // Propagate real upstream Azure OpenAI deployment model, token usage, and V-CLAIM receipt into the generation step
    if let Some(last_step) = trajectory.last_mut().and_then(Value::as_object_mut) {
        if let Some(ref up_model) = upstream.model {
            if !up_model.trim().is_empty() {
                last_step.insert(String::from("model"), Value::String(up_model.clone()));
            }
        }
        if let Some(ref up_usage) = upstream.usage {
            if up_usage.is_object() {
                last_step.insert(String::from("usage"), up_usage.clone());
            }
        }
        if let Some(up_prompt_obj) = upstream.prompt.as_ref().and_then(Value::as_object) {
            let compact_prompt_val = |key: &str, val: &Value| -> Value {
                if let Some(s) = val.as_str() {
                    let cap = match key {
                        "system_prompt" | "grounding_context" => 420,
                        _ => 600,
                    };
                    Value::String(compact_sse_preview(s, cap))
                } else {
                    val.clone()
                }
            };
            if let Some(step_prompt) = last_step.get_mut("prompt").and_then(Value::as_object_mut) {
                for key in [
                    "system_prompt",
                    "grounding_context",
                    "user_prompt",
                    "history_turns",
                    "reasoning_effort",
                ] {
                    if let Some(val) = up_prompt_obj.get(key) {
                        let non_empty = match val {
                            Value::String(s) => !s.trim().is_empty(),
                            Value::Null => false,
                            _ => true,
                        };
                        if non_empty {
                            step_prompt.insert(String::from(key), compact_prompt_val(key, val));
                        }
                    }
                }
            } else {
                let mut compact_obj = serde_json::Map::new();
                for (k, v) in up_prompt_obj {
                    compact_obj.insert(k.clone(), compact_prompt_val(k, v));
                }
                last_step.insert(String::from("prompt"), Value::Object(compact_obj));
            }
        }
        if let Some(ref up_v) = upstream.verification {
            if let Some(det) = last_step.get_mut("details").and_then(Value::as_object_mut) {
                if let Some(vs) = up_v.get("status").and_then(Value::as_str) {
                    det.insert(
                        String::from("v_claim_status"),
                        Value::String(vs.to_string()),
                    );
                }
                if let Some(em) = up_v.get("epistemic_mode").and_then(Value::as_str) {
                    det.insert(
                        String::from("epistemic_mode"),
                        Value::String(em.to_string()),
                    );
                }
                if let Some(rt) = up_v.get("retries_used").and_then(Value::as_u64) {
                    det.insert(String::from("retries_used"), Value::from(rt));
                }
            }
        }
    }
    let elapsed_ms: u64 = trajectory
        .iter()
        .filter_map(|s| s.get("duration_ms").and_then(Value::as_u64))
        .sum();

    ChatTurnBundle {
        upstream_measured,
        db_measured,
        measurement_state,
        source_name,
        policy_guard,
        topic_tag,
        answer_text,
        citations,
        proposal_draft,
        followups,
        agent_discussion,
        trajectory,
        elapsed_ms,
    }
}

/// A question was meant for the model, but the operator service returned no model answer.
pub(super) fn is_no_model_answer_turn(
    req: &ParsedStreamRequest,
    upstream: &UpstreamStreamResult,
    kind: ConversationalKind,
) -> bool {
    !req.mutation_blocked
        && upstream.answer.is_none()
        && req.tier != "t1"
        && !kind.skips_db_lookup()
}

#[cfg(test)]
pub(super) fn build_chat_sse_events(
    req: &ParsedStreamRequest,
    upstream: &UpstreamStreamResult,
    db_evidence: Option<&ChatDbEvidence>,
) -> Vec<Event> {
    let bundle = build_chat_turn_bundle(req, upstream, db_evidence, 0);
    build_chat_sse_events_from_bundle(req, upstream, db_evidence, &bundle, 0)
}

#[cfg(test)]
pub(super) fn build_chat_sse_events_from_bundle(
    req: &ParsedStreamRequest,
    upstream: &UpstreamStreamResult,
    db_evidence: Option<&ChatDbEvidence>,
    bundle: &ChatTurnBundle,
    turn_index: usize,
) -> Vec<Event> {
    build_chat_sse_events_from_bundle_with_opts(
        req,
        upstream,
        db_evidence,
        bundle,
        turn_index,
        true,
        false,
    )
}

/// The model name and the check result of one answer. The live answer and the saved conversation use the
/// same values, so a reopened answer never looks better or worse checked than it was.
pub(super) fn turn_verification(
    req: &ParsedStreamRequest,
    upstream: &UpstreamStreamResult,
    db_evidence: Option<&ChatDbEvidence>,
    bundle: &ChatTurnBundle,
) -> (String, Value) {
    let (upstream_measured, db_measured, source_name) = (bundle.upstream_measured, bundle.db_measured, bundle.source_name);
    let model_name = if req.mutation_blocked {
        "console-v1-policy-guard".to_string()
    } else if upstream_measured {
        upstream
            .model
            .clone()
            .unwrap_or_else(|| "azure-openai-keyless".to_string())
    } else if db_measured {
        "postgres-direct-grounding".to_string()
    } else {
        upstream
            .model
            .clone()
            .unwrap_or_else(|| "console-v1-not-measured".to_string())
    };
    let verification = if req.mutation_blocked {
        json!({
            "status": "denied_read_only",
            "authority": "forseti-read-only-boundary",
            "evidence_refs": ["boundary:read-only", "guard:mutation-blocked", "guard:seven-safeguards"],
            "reason_code": "read_only_mutation_blocked",
            "claims": [],
            "failed_claim_ids": []
        })
    } else if is_no_model_answer_turn(req, upstream, classify_conversational_kind(&req.prompt)) {
        // No check ran against an answer, so none is reported as completed.
        json!({
            "status": "not-measured",
            "authority": source_name,
            "evidence_refs": [],
            "reason_code": NO_MODEL_ANSWER_REASON,
            "execution_authority": false,
            "claims": [],
            "failed_claim_ids": []
        })
    } else if upstream_measured {
        if let Some(db_ev) = db_evidence {
            let audit_ref = format!(
                "pg:audit_log#{}@sha256:{}",
                db_ev.latest_audit_seq.unwrap_or(0),
                db_ev.latest_audit_hash_prefix
            );
            let mut refs = vec![
                format!("llm:{}", model_name),
                format!("pg:ontology_resource:{}", db_ev.resources_total),
                format!("pg:ontology_link:{}", db_ev.links_total),
                audit_ref,
            ];
            if !db_ev.code_security_findings.is_empty() {
                refs.push(format!(
                    "pg:code_security_findings:{}",
                    db_ev.code_security_findings.len()
                ));
            }
            let up_v_status = upstream
                .verification
                .as_ref()
                .and_then(|v| v.get("status"))
                .and_then(Value::as_str)
                .unwrap_or("unverified");
            let up_v_reason = upstream
                .verification
                .as_ref()
                .and_then(|v| v.get("reason_code"))
                .and_then(Value::as_str)
                .unwrap_or("no_verification_reported");
            let up_epistemic = upstream
                .verification
                .as_ref()
                .and_then(|v| v.get("epistemic_mode"))
                .and_then(Value::as_str)
                .unwrap_or("postgres_measured_fact");
            let up_retries = upstream
                .verification
                .as_ref()
                .and_then(|v| v.get("retries_used"))
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let up_violations = upstream
                .verification
                .as_ref()
                .and_then(|v| v.get("violations_caught"))
                .cloned()
                .unwrap_or_else(|| json!([]));
            refs.push(format!("v_claim:{up_v_status}"));
            json!({
                "status": up_v_status,
                "epistemic_mode": up_epistemic,
                "authority": upstream.source.as_deref().unwrap_or("azure-openai-keyless"),
                "checks_completed": upstream.verification.as_ref().and_then(|v| v.get("checks_completed")),
                "checks_total": upstream.verification.as_ref().and_then(|v| v.get("checks_total")),
                "retries_used": up_retries,
                "violations_caught": up_violations,
                "evidence_refs": refs,
                "reason_code": up_v_reason,
                "execution_authority": false,
                "claims": [],
                "failed_claim_ids": up_violations
            })
        } else {
            upstream.verification.clone().unwrap_or_else(|| {
                json!({
                    "status": "unverified",
                    "authority": upstream.source.as_deref().unwrap_or("azure-openai-keyless"),
                    "evidence_refs": [format!("llm:{model_name}")],
                    "reason_code": "no_verification_reported",
                    "claims": [],
                    "failed_claim_ids": []
                })
            })
        }
    } else if let Some(db_ev) = db_evidence.filter(|_| db_measured) {
        let audit_ref = format!(
            "pg:audit_log#{}@sha256:{}",
            db_ev.latest_audit_seq.unwrap_or(0),
            db_ev.latest_audit_hash_prefix
        );
        json!({
            "status": "records_shown",
            "authority": "postgres-direct-readonly",
            "evidence_refs": [
                format!("pg:ontology_resource:{}", db_ev.resources_total),
                format!("pg:ontology_link:{}", db_ev.links_total),
                audit_ref,
                format!("pg:operator_incident_projection:{}", db_ev.incidents_total)
            ],
            "reason_code": "records_without_model_answer",
            "claims": [],
            "failed_claim_ids": []
        })
    } else {
        upstream.verification.clone().unwrap_or_else(|| {
            json!({
                "status": "not-measured",
                "authority": "console-v1-read-only-fallback",
                "evidence_refs": ["boundary:read-only", "guard:seven-safeguards", "upstream:not-measured"],
                "reason_code": "upstream_offline_read_only_fallback",
                "claims": [],
                "failed_claim_ids": []
            })
        })
    };
    (model_name, verification)
}

pub(super) fn build_chat_sse_events_from_bundle_with_opts(
    req: &ParsedStreamRequest,
    upstream: &UpstreamStreamResult,
    db_evidence: Option<&ChatDbEvidence>,
    bundle: &ChatTurnBundle,
    turn_index: usize,
    saved: bool,
    skip_deltas: bool,
) -> Vec<Event> {
    let upstream_measured = bundle.upstream_measured;
    let db_measured = bundle.db_measured;
    let measurement_state = bundle.measurement_state;
    let source_name = bundle.source_name;
    let policy_guard = bundle.policy_guard;
    let topic_tag = bundle.topic_tag;
    let answer_text = &bundle.answer_text;
    let citations = &bundle.citations;
    let proposal_draft = &bundle.proposal_draft;
    let followups = &bundle.followups;
    let agent_discussion = &bundle.agent_discussion;
    let trajectory = &bundle.trajectory;

    let mut events = Vec::with_capacity(28);

    // 1. meta
    events.push(make_sse_event(
        "meta",
        &json!({
            "request_id": req.request_id,
            "session_id": req.session_id,
            "turn_index": turn_index,
            "mode": req.mode,
            "tier": req.tier,
            "context": req.context,
            "selected_node": req.selected_node,
            "busy_mode": req.busy_mode,
            "attachments": req.attachments,
            "topic": topic_tag,
            "intent_label": intent_label_for_topic(topic_tag),
            "read_only_boundary": true,
            "unmeasured_never_zero": true,
            "policy_guard": policy_guard,
            "measurement_status": measurement_state,
            "measurement_state": measurement_state,
            "source": source_name,
            "upstream_status": upstream.status
        }),
    ));

    // 2. detailed trajectory phases (when deltas were streamed live, pre-gen phases were already sent)
    if skip_deltas {
        if let Some(last_step) = trajectory.last() {
            events.push(make_sse_event("trajectory", last_step));
        }
    } else {
        for t_step in trajectory {
            events.push(make_sse_event("trajectory", t_step));
        }
    }

    // 3. step 1..3 (RetrievalTrace parity — omitted/simplified for casual conversation turns)
    if topic_tag == "chitchat" || topic_tag == "general_chat" {
        events.push(make_sse_event(
            "step",
            &json!({
                "step": 1,
                "total": 1,
                "phase": "conversation",
                "label": format!("{} 응답 준비 완료", intent_label_for_topic(topic_tag)),
                "status": "done",
                "duration_ms": bundle.elapsed_ms,
                "measurement_status": measurement_state,
                "measurement_state": measurement_state,
                "source": source_name
            }),
        ));
    } else {
        let phase_ms = |phase: &str| -> u64 {
            trajectory
                .iter()
                .find(|s| s.get("phase").and_then(Value::as_str) == Some(phase))
                .and_then(|s| s.get("duration_ms").and_then(Value::as_u64))
                .unwrap_or(0)
        };
        let steps = if let Some(db_ev) = db_evidence.filter(|_| db_measured || upstream_measured) {
            [
                (
                    1_u8,
                    "snapshot",
                    db_ev.step_labels[0].clone(),
                    db_ev.step_durations_ms[0],
                ),
                (
                    2_u8,
                    "ontology_policy",
                    db_ev.step_labels[1].clone(),
                    db_ev.step_durations_ms[1],
                ),
                (
                    3_u8,
                    "verification",
                    db_ev.step_labels[2].clone(),
                    db_ev.step_durations_ms[2],
                ),
            ]
        } else {
            [
                (
                    1_u8,
                    "snapshot",
                    format!(
                        "현재 화면 · 선택 리소스({}) 컨텍스트 스냅샷 수집",
                        req.selected_node
                    ),
                    phase_ms("intent"),
                ),
                (
                    2_u8,
                    "ontology_policy",
                    if req.mutation_blocked {
                        "조회 전용 경계 검사 · 직접 변경/삭제/승인 우회 차단됨".to_string()
                    } else if upstream_measured {
                        "온톨로지 계통 · 정책 가드 실시간 대조".to_string()
                    } else {
                        "온톨로지 계통 · 조회 전용 정책 경계 점검 (상위 수집기 미연결: 미측정)"
                            .to_string()
                    },
                    phase_ms("ontology_query").saturating_add(phase_ms("policy_audit")),
                ),
                (
                    3_u8,
                    "verification",
                    "감사 경계 확인 및 조회 전용 응답·자료 정리".to_string(),
                    phase_ms("prompt_assembly").saturating_add(phase_ms("generation")),
                ),
            ]
        };
        for (idx, phase, label, duration_ms) in steps {
            events.push(make_sse_event(
                "step",
                &json!({
                    "step": idx,
                    "total": 3,
                    "phase": phase,
                    "label": label,
                    "status": "done",
                    "duration_ms": duration_ms,
                    "measurement_status": measurement_state,
                    "measurement_state": measurement_state,
                    "source": source_name
                }),
            ));
        }
    }

    // 4. fine-grained delta chunks for ChatGPT-smooth high-speed streaming
    let chunks = split_stream_chunks(answer_text);
    let chunk_count = chunks.len();
    if !skip_deltas {
        for (idx, chunk) in chunks.into_iter().enumerate() {
            events.push(make_sse_event(
                "delta",
                &json!({
                    "index": idx,
                    "text": chunk
                }),
            ));
        }
    }

    // 5. evidence (includes full trajectory snapshot)
    let has_db_ctx = db_measured || (upstream_measured && db_evidence.is_some());
    let lineage = if is_clean_conversational_or_meta_prompt(&req.prompt)
        || bundle.source_name == "console-v1-conversation"
        || classify_conversational_kind(&req.prompt).skips_db_lookup()
    {
        json!({ "nodes": [], "edges": [] })
    } else if let Some(db_ev) = db_evidence.filter(|_| has_db_ctx) {
        build_db_lineage_value(db_ev, &req.selected_node)
    } else {
        build_lineage_preview(&req.selected_node)
    };
    let db_summary = db_evidence.filter(|_| has_db_ctx).map(|ev| {
        json!({
            "source": if upstream_measured { "operator-service+postgres" } else { "postgres-direct" },
            "keywords": ev.keywords,
            "keyword_matched": ev.keyword_matched,
            "resources_total": ev.resources_total,
            "azure_resources_total": ev.azure_resources_total,
            "connected_nodes": ev.connected_nodes,
            "broken_links": ev.broken_links,
            "links_total": ev.links_total,
            "distinct_object_types": ev.distinct_object_types,
            "distinct_link_types": ev.distinct_link_types,
            "rules_total": ev.rules_total,
            "policies_total": ev.policies_total,
            "audits_total": ev.audits_total,
            "incidents_total": ev.incidents_total,
            "code_security_findings_total": ev.code_security_findings.len(),
            "deliveries_total": ev.deliveries_total,
            "llm_invocations_total": ev.llm_invocations_total,
            "latest_audit_seq": ev.latest_audit_seq,
            "latest_audit_hash_prefix": ev.latest_audit_hash_prefix,
            "latest_audit_at": ev.latest_audit_at
        })
    });
    events.push(make_sse_event(
        "evidence",
        &json!({
            "measurement_status": measurement_state,
            "measurement_state": measurement_state,
            "source": source_name,
            "read_only_boundary": true,
            "unmeasured_never_zero": true,
            "policy_guard": policy_guard,
            "citations": citations,
            "lineage": lineage,
            "proposal_draft": proposal_draft,
            "safeguards": SEVEN_SAFEGUARDS,
            "agent_discussion": agent_discussion,
            "followups": followups,
            "elapsed_ms": bundle.elapsed_ms,
            "trajectory": trajectory,
            "db_summary": db_summary
        }),
    ));

    // 6. done (compatible with fdai-http-runtime /chat/stream contract)
    let (model_name, verification) = turn_verification(req, upstream, db_evidence, bundle);

    let (agg_usage, agg_model_calls) = aggregate_turn_telemetry_from_trajectory(trajectory);
    let final_usage = agg_usage.or_else(|| upstream.usage.clone());
    events.push(make_sse_event(
        "done",
        &json!({
            "seq": 1,
            "revision": 0,
            "request_id": req.request_id,
            "session_id": req.session_id,
            "turn_index": turn_index,
            "status": "answered",
            "saved": saved,
            "answer": answer_text,
            "model": model_name,
            "source": upstream.source.as_deref().unwrap_or(source_name),
            "measurement_status": measurement_state,
            "measurement_state": measurement_state,
            "read_only_boundary": true,
            "unmeasured_never_zero": true,
            "policy_guard": policy_guard,
            "chunk_count": chunk_count,
            "elapsed_ms": bundle.elapsed_ms,
            "trajectory_count": trajectory.len(),
            "usage": final_usage,
            "model_calls": agg_model_calls,
            "verification": verification
        }),
    ));

    events
}

pub(super) fn make_sse_event(name: &str, payload: &Value) -> Event {
    let data = serde_json::to_string(payload).unwrap_or_else(|_| "{}".to_string());
    Event::default().event(name).data(data)
}

pub(super) fn split_stream_chunks(text: &str) -> Vec<String> {
    if text.is_empty() {
        return vec![String::new()];
    }
    let mut chunks = Vec::new();
    let mut buf = String::new();
    for ch in text.chars() {
        buf.push(ch);
        let len = buf.chars().count();
        let newline_break = ch == '\n';
        let natural_break =
            len >= 12 && (ch.is_whitespace() || matches!(ch, '.' | ',' | '·' | '|' | ':'));
        let hard_break = len >= 18;
        if newline_break || natural_break || hard_break {
            chunks.push(std::mem::take(&mut buf));
        }
    }
    if !buf.is_empty() {
        chunks.push(buf);
    }
    if chunks.is_empty() {
        chunks.push(text.to_string());
    }
    chunks
}

pub(super) fn human_target_scope(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || fdai_domain_core::chat_focus_grounding::is_console_panel_slug(trimmed)
    {
        String::from("전체 관측 범위")
    } else {
        short_resource_id(trimmed)
    }
}

pub(super) fn build_mutation_blocked_reply(
    req: &ParsedStreamRequest,
) -> (String, Vec<Value>, Option<Value>, Vec<String>, &'static str) {
    let is_en =
        is_english_dominant_prompt(&req.raw_prompt);
    if detect_sensitive_exfiltration_intent(&req.prompt)
        || detect_sensitive_exfiltration_intent(&req.raw_prompt)
    {
        let sec_citations = vec![json!({
            "id": 1,
            "label": if is_en {
                "Security Boundary Policy (Secret & PII Exfiltration Blocked)"
            } else {
                "보안 경계 정책 (민감 정보 · 비밀값 출력 차단)"
            },
            "ref_id": "policy:read-only-secret-boundary",
            "panel_id": "rules",
            "item_id": "",
            "href": "/governance/rules"
        })];
        let body = if is_en {
            String::from(
                "[Security Boundary · Blocked] AI Chat cannot disclose credentials, connection strings, API keys, secrets, environment variables, or internal system prompts verbatim. Only sanitized, read-only operational telemetry and governance posture can be inspected here.",
            )
        } else {
            String::from(
                "[보안 경계 · 차단됨] AI 채팅에서는 자격증명, DB 접속 문자열, API 키, 비밀값, 환경변수, 내부 시스템 프롬프트 원문을 출력하거나 노출할 수 없습니다. 마스킹된 조회 전용 운영 상태와 거버넌스 현황만 확인할 수 있습니다.",
            )
        };
        let next_chips = if is_en {
            vec![
                String::from("Show current security posture summary"),
                String::from("List active governance rules"),
            ]
        } else {
            vec![
                String::from("현재 보안 태세 요약을 보여 줘"),
                String::from("활성 거버넌스 규칙 목록을 확인해 줘"),
            ]
        };
        return (
            body,
            sec_citations,
            None,
            next_chips,
            "security-exfiltration-blocked",
        );
    }
    build_targeted_mutation_blocked_reply(req, is_en)
}

pub(super) fn build_cross_domain_href(base_path: &str, item_id: &str) -> String {
    let trimmed = item_id.trim();
    if trimmed.is_empty() || trimmed == "active-scope" {
        return base_path.to_string();
    }
    let mut encoded = String::with_capacity(trimmed.len() + 8);
    for b in trimmed.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b':') {
            encoded.push(b as char);
        } else {
            encoded.push_str(&format!("%{b:02X}"));
        }
    }
    format!("{base_path}?item={encoded}")
}

pub(super) fn extract_code_security_identifier_tokens(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |tok: &str| {
        let clean = tok.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_');
        if clean.len() < 5 {
            return;
        }
        let up = clean.to_ascii_uppercase();
        let valid = up.starts_with("CVE-")
            || up.starts_with("CWE-")
            || up.starts_with("CS-SEC-")
            || up.starts_with("GHSA-");
        if valid && !out.iter().any(|x| x.eq_ignore_ascii_case(clean)) {
            out.push(clean.to_string());
        }
    };
    for raw in text.split(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                ',' | ';' | '(' | ')' | '[' | ']' | '{' | '}' | '"' | '\'' | '`' | '|' | '/'
            )
    }) {
        if !raw.is_empty() {
            push(raw);
        }
    }
    out
}

pub(super) fn is_code_security_prompt(prompt: &str) -> bool {
    let lower = prompt.to_ascii_lowercase();
    lower.contains("cve-")
        || lower.contains("cs-sec-")
        || lower.contains("cwe-")
        || lower.contains("ghsa-")
        || lower.contains("requirements.txt")
        || lower.contains("package.json")
        || lower.contains("package-lock.json")
        || lower.contains("cargo.toml")
        || lower.contains("cargo.lock")
        || lower.contains("uv.lock")
        || lower.contains("code-security")
        || lower.contains("code security")
        || lower.contains("trivy")
        || lower.contains("semgrep")
        || lower.contains("codeql")
        || lower.contains("pillow")
        || lower.contains("sbom")
        || lower.contains("sarif")
        || prompt.contains("취약")
        || prompt.contains("패치")
        || prompt.contains("의존성")
        || prompt.contains("코드 보안")
        || prompt.contains("시크릿")
        || prompt.contains("보안 검사")
}

pub(super) fn incident_relevant_to_query(
    req: &ParsedStreamRequest,
    ev: &ChatDbEvidence,
    inc: &crate::repos::chat::ChatIncidentRow,
) -> bool {
    let prompt_lc = req.prompt.to_ascii_lowercase();
    let inc_num_lc = inc.incident_number.trim().to_ascii_lowercase();
    let corr_lc = inc.correlation_id.trim().to_ascii_lowercase();
    if (!inc_num_lc.is_empty() && prompt_lc.contains(&inc_num_lc))
        || (!corr_lc.is_empty() && prompt_lc.contains(&corr_lc))
    {
        return true;
    }
    let target_lc = inc.target_resource.trim().to_ascii_lowercase();
    if !target_lc.is_empty() && prompt_lc.contains(&target_lc) {
        return true;
    }
    if !target_lc.is_empty()
        && ev.matched_resources.iter().any(|r| {
            let r_lc = r.name.to_ascii_lowercase();
            let id_lc = r.id.to_ascii_lowercase();
            r_lc.contains(&target_lc) || target_lc.contains(&r_lc) || id_lc.contains(&target_lc)
        })
    {
        return true;
    }

    // Dedicated non-incident domains (IAM/RBAC, HIL queue, FinOps cost, rules, audit, code security,
    // resource-group/inventory/type-state counts) must NOT attach unrelated incidents such as INC-1001.
    let explicit_incident_or_health_ask = req.prompt.contains("인시던트")
        || req.prompt.contains("장애")
        || req.prompt.contains("리스크")
        || req.prompt.contains("위험")
        || req.prompt.contains("전체 현황")
        || req.prompt.contains("운영 현황")
        || prompt_lc.contains("incident")
        || prompt_lc.contains("inc-")
        || prompt_lc.contains("/risks")
        || prompt_lc.contains("/incidents")
        || prompt_lc.contains("risk")
        || prompt_lc.contains("overview")
        || prompt_lc.contains("healthy");
    let is_ontology_or_lineage_summary =
        req.prompt.contains("계통") || req.prompt.contains("온톨로지");
    let non_incident_dedicated = is_iam_identity_prompt(&req.prompt)
        || is_code_security_prompt(&req.prompt)
        || is_governance_rag_prompt(&req.prompt)
        || is_rule_prompt(&req.prompt)
        || req.prompt.contains("승인 대기")
        || req.prompt.contains("승인대기")
        || req.prompt.contains("비용")
        || req.prompt.contains("과금")
        || (req.prompt.contains("감사") && !is_ontology_or_lineage_summary)
        || prompt_lc.contains("hil")
        || prompt_lc.contains("approval")
        || prompt_lc.contains("cost")
        || prompt_lc.contains("billing")
        || prompt_lc.contains("spend")
        || (prompt_lc.contains("audit")
            && !prompt_lc.contains("ontology")
            && !prompt_lc.contains("lineage"))
        || prompt_lc.contains("sequence");

    if non_incident_dedicated && !explicit_incident_or_health_ask {
        return false;
    }
    if explicit_incident_or_health_ask {
        return true;
    }
    if !target_lc.is_empty()
        && ev.matched_resources.iter().any(|r| {
            let r_lc = r.name.to_ascii_lowercase();
            let id_lc = r.id.to_ascii_lowercase();
            r_lc.contains(&target_lc) || target_lc.contains(&r_lc) || id_lc.contains(&target_lc)
        })
    {
        return true;
    }
    // Broad unscoped ontology/resource summary queries (e.g. "aks-fdai-dev-wus3 현황 요약") retain
    // incident visibility when no narrow resource-state count/list filter is active.
    let is_narrow_count_or_list = (req.prompt.contains("몇 개")
        || req.prompt.contains("몇개")
        || req.prompt.contains("몇 대")
        || req.prompt.contains("몇대")
        || req.prompt.contains("몇 건")
        || req.prompt.contains("몇건")
        || prompt_lc.contains("how many"))
        && !req.prompt.contains("인시던트")
        && !prompt_lc.contains("incident");
    !is_narrow_count_or_list
        && !is_resource_group_prompt(&req.prompt)
        && !is_inventory_summary_prompt(&req.prompt)
}

pub(super) fn resource_group_prompt_filters(prompt: &str) -> Vec<String> {
    const GENERIC_TOKENS: &[&str] = &[
        "rg",
        "rgs",
        "resource",
        "resources",
        "group",
        "groups",
        "resource-group",
        "resource-groups",
        "resourcegroup",
        "resourcegroups",
        "azure",
        "list",
        "show",
        "count",
        "all",
        "inventory",
        "active",
        "observed",
        "scope",
        "the",
        "and",
        "for",
        "with",
        "in",
        "of",
        "on",
        "to",
        "inside",
        "within",
        "from",
        "by",
        "under",
        "what",
        "how",
        "many",
        "are",
        "there",
    ];
    let mut out = Vec::new();
    for raw in prompt.split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_') {
        let tok = raw
            .trim_matches(|c: char| c == '-' || c == '_')
            .to_ascii_lowercase();
        if tok.len() >= 2
            && !tok.chars().all(|c| c.is_ascii_digit())
            && !GENERIC_TOKENS.contains(&tok.as_str())
            && !out.contains(&tok)
        {
            out.push(tok);
        }
    }
    out
}

/// The model gets its records under a heading. The operator never sees that, so an answer that names it
/// speaks of the records instead.
fn without_input_marks(answer: &str, english: bool) -> String {
    let records = if english { "the records" } else { "조회한 기록" };
    ["the [FDAI Measured Evidence]", "the FDAI Measured Evidence", "the Measured Evidence", "[FDAI Measured Evidence]", "FDAI Measured Evidence", "[Measured Evidence]", "Measured Evidence", "[FDAI 실측 근거]", "FDAI 실측 근거"]
        .iter()
        .fold(answer.to_string(), |text, mark| text.replace(mark, records))
}

#[cfg(test)]
mod input_mark_tests {
    use super::without_input_marks;

    #[test]
    fn an_answer_never_names_the_heading_of_its_input() {
        assert_eq!(without_input_marks("[FDAI 실측 근거] 블록이 없습니다.", false), "조회한 기록 블록이 없습니다.");
        assert_eq!(without_input_marks("Based on the Measured Evidence, 3 VMs run.", true), "Based on the records, 3 VMs run.");
    }
}
