//! SRP submodule `part2_chat_stream` split from `chat`.

#[allow(unused_imports)]
use super::*;

pub(super) async fn api_chat_stream(
    State(state): State<AppState>,
    Extension(store): Extension<SharedChatStore>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    if let Err(code) = validate_same_origin_write_request(&headers) {
        return secure_json_response(
            StatusCode::FORBIDDEN,
            json!({ "error": code, "execution_authority": false }),
        );
    }
    if let Some(resp) = enforce_chat_principal_quota(&headers) { return resp; }
    let Some(lease) = StreamLeaseGuard::try_acquire(MAX_CONCURRENT_CHAT_STREAMS) else {
        let mut resp = secure_json_response(
            StatusCode::TOO_MANY_REQUESTS,
            json!({
                "error": {
                    "status": 429,
                    "code": "chat_stream_concurrency_limit",
                    "message": "too many concurrent chat streams; retry shortly"
                }
            }),
        );
        resp.headers_mut()
            .insert(header::RETRY_AFTER, HeaderValue::from_static("1"));
        return resp;
    };
    let global_sse_lease = SseLeaseDropGuard::acquire(Arc::clone(&state.active_sse));

    let raw_bytes = match to_bytes(body, MAX_CHAT_BODY_BYTES).await {
        Ok(b) => b,
        Err(_) => {
            return secure_json_response(
                StatusCode::PAYLOAD_TOO_LARGE,
                json!({
                    "error": {
                        "status": 413,
                        "code": "chat_payload_too_large",
                        "message": "chat stream body exceeds 64 KiB limit"
                    }
                }),
            );
        }
    };

    let parsed_json: Value = if raw_bytes.is_empty() {
        json!({})
    } else {
        match serde_json::from_slice(&raw_bytes) {
            Ok(v) => v,
            Err(_) => {
                return secure_json_response(
                    StatusCode::BAD_REQUEST,
                    json!({
                        "error": {
                            "status": 400,
                            "code": "invalid_chat_payload",
                            "message": "invalid chat stream JSON payload"
                        }
                    }),
                );
            }
        }
    };

    let turn_started = Instant::now();
    let t_intent = Instant::now();
    let mut req = parse_stream_request(&parsed_json);
    req.viewer = private_data_viewer(&state, &headers).await;
    let auth = extract_safe_auth_headers(&headers);
    let req_id_hdr = req.request_id.clone();

    let (tx, rx) = tokio::sync::mpsc::channel::<Event>(96);
    let state_bg = state.clone();
    let store_bg = Arc::clone(&store);
    tokio::spawn(async move {
        // Emit early meta immediately so browser gets <5ms TTFB and trace IDs before any DB/history I/O
        let early_meta = json!({
            "request_id": req.request_id,
            "session_id": req.session_id,
            "mode": req.mode,
            "tier": req.tier,
            "context": req.context,
            "selected_node": req.selected_node,
            "read_only_boundary": true,
            "unmeasured_never_zero": true
        });
        if tx.send(make_sse_event("meta", &early_meta)).await.is_err() {
            return;
        }
        let hist_ctx = load_session_history_context(
            &store_bg,
            &state_bg.db,
            &req.session_id,
            &req.viewer,
        )
        .await;
        let history_turns = hist_ctx.turn_count;
        req.prior_user_prompt = hist_ctx
            .messages
            .iter()
            .rev()
            .find(|m| m.get("role").and_then(Value::as_str) == Some("user"))
            .and_then(|m| m.get("content").and_then(Value::as_str))
            .map(str::to_string);
        let attachment_analysis = req
            .attachment_analysis_token
            .as_deref()
            .and_then(take_ephemeral_analysis);
        let has_attachment_analysis = attachment_analysis.is_some();
        reconcile_session_focus_context(&mut req);
        let is_console_item_ask = req.focus_context.is_some()
            || prompt_is_console_item_or_agent_ops_ask(&req.prompt);
        let mut conv_kind = if is_console_item_ask {
            ConversationalKind::Operational
        } else {
            classify_conversational_kind(&req.prompt)
        };
        let is_slash_cmd = req.prompt.trim().starts_with('/');
        let sk_intent = if !req.mutation_blocked && !is_slash_cmd && !is_console_item_ask {
            classify_self_knowledge_intent(&req.prompt)
        } else {
            SelfKnowledgeIntent::NotSelfKnowledge
        };
        let (sk_snap_opt, sk_hits) = if sk_intent != SelfKnowledgeIntent::NotSelfKnowledge {
            let store = state_bg.self_knowledge.clone();
            let q = req.prompt.clone();
            tokio::task::spawn_blocking(move || store.query(&q, 4))
                .await
                .map_or((None, Vec::new()), |(snap, hits)| (Some(snap), hits))
        } else {
            (None, Vec::new())
        };
        let has_live_focus_target = is_console_item_ask
            || fdai_domain_core::chat_focus_grounding::classify_chat_focus_domain(
                &req.prompt,
                &fdai_domain_core::chat_focus_grounding::ChatFocusContext::default(),
            )
            .is_non_resource_ledger;
        let is_general_tech_or_live_priority = {
            let low = req.prompt.to_ascii_lowercase();
            low.contains("crashloopbackoff")
                || low.contains("service endpoint")
                || low.contains("most urgent")
                || low.contains("urgent issue")
        };
        let has_structural_sk_hit = sk_hits
            .first()
            .is_some_and(fdai_domain_core::self_knowledge_distiller::SelfKnowledgeHit::has_structural_concept_match);
        let is_pure_self_knowledge = !has_live_focus_target
            && !is_console_item_ask
            && !is_general_tech_or_live_priority
            && !prompt_requires_live_db_lookup(&req.prompt)
            && sk_intent == SelfKnowledgeIntent::PureProductConcept
            && has_structural_sk_hit;
        let skip_meta_pack =
            has_live_focus_target || is_general_tech_or_live_priority || !has_structural_sk_hit;
        let meta_citations = if skip_meta_pack {
            Vec::new()
        } else {
            build_meta_citations_json(&sk_hits)
        };
        let meta_evidence_pack = if skip_meta_pack {
            String::new()
        } else {
            build_closed_evidence_pack(&sk_hits)
        };
        let should_compile_form = !has_attachment_analysis
            && !req.mutation_blocked
            && !is_slash_cmd
            && !is_pure_self_knowledge
            && !conv_kind.skips_db_lookup()
            && !can_skip_semantic_question_form(&req)
            && state_bg.db.is_configured();
        let status_label = if has_attachment_analysis {
            "첨부 파일 인메모리 분석 결과 정리 중 (디스크·DB 비저장)…"
        } else if is_pure_self_knowledge {
            "FDAI 증류 제품 지식(L0-Meta) · 최신 문서 변경 여부 확인 중…"
        } else if should_compile_form {
            "질문 의도 · 온톨로지 카탈로그 매핑 확인 중…"
        } else {
            "온톨로지 · 운영 원장 실측 조회 준비 중…"
        };
        let _ = tx
            .send(make_sse_event("status", &json!({ "label": status_label })))
            .await;

        let (catalog_snap, semantic_form, qf_receipt) = if should_compile_form {
            let cat = tokio::select! {
                _ = tx.closed() => return,
                c = fetch_full_catalog_snapshot(&state_bg.db) => c,
            };
            let receipt = if let Some(ref c) = cat {
                tokio::select! {
                    _ = tx.closed() => return,
                    f = fetch_semantic_question_form(
                        &state_bg.upstream,
                        &auth,
                        &req.prompt,
                        c,
                        &hist_ctx.summary_text,
                    ) => f,
                }
            } else {
                None
            };
            let form = receipt.as_ref().and_then(|r| r.form.clone());
            (cat, form, receipt)
        } else {
            (None, None, None)
        };
        if let Some(ref form) = semantic_form {
            if form.goal == "mutation_request" && !is_read_only_meta_question(&req.prompt) {
                req.mutation_blocked = true;
            } else if form.goal == "user_identity"
                && !is_iam_identity_prompt(&req.prompt)
                && !is_clean_conversational_or_meta_prompt(&req.prompt)
            {
                conv_kind = ConversationalKind::UserIdentity;
            } else if form.goal == "social_or_general"
                && !form.is_operational
                && conv_kind != ConversationalKind::Operational
                && !prompt_requires_live_db_lookup(&req.prompt)
            {
                conv_kind = ConversationalKind::GeneralOpenEnded;
            } else if form.is_operational && conv_kind == ConversationalKind::GeneralOpenEnded {
                conv_kind = ConversationalKind::Operational;
            }
        }
        let is_operational_followup = history_turns > 0
            && !conv_kind.skips_db_lookup()
            && semantic_form.as_ref().map_or(true, |f| f.is_operational);
        if is_operational_followup && conv_kind == ConversationalKind::GeneralOpenEnded {
            conv_kind = ConversationalKind::Operational;
        }
        let form_source_label = if semantic_form.is_some() {
            "semantic-question-form"
        } else if !should_compile_form {
            "deterministic-router"
        } else {
            "deterministic-fallback"
        };
        let effective_query_prompt = semantic_form
            .as_ref()
            .map(|f| f.normalized_question.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or(req.prompt.as_str())
            .to_string();
        if effective_query_prompt != req.prompt {
            req.prompt = effective_query_prompt.clone();
        }
        let effective_query_prompt = effective_query_prompt.as_str();
        let should_query_db = !has_attachment_analysis
            && !req.mutation_blocked
            && !is_pure_self_knowledge
            && state_bg.db.is_configured()
            && (has_live_focus_target
                || (!conv_kind.skips_db_lookup()
                    && (conv_kind == ConversationalKind::Operational
                        || is_operational_followup
                        || semantic_form.as_ref().map_or(true, |f| f.is_operational))));
        let intent_ms = u64::try_from(t_intent.elapsed().as_millis()).unwrap_or(0);

        let mut early_intent = json!({
            "step": 1,
            "total": if conv_kind.skips_db_lookup() || !should_query_db { 2 } else { 5 },
            "phase": "intent",
            "title": if conv_kind.skips_db_lookup() || !should_query_db {
                "질문 의도 · 대화 맥락 확인"
            } else {
                "질문 의도 · 조회 범위 확인"
            },
            "status": "done",
            "duration_ms": intent_ms,
            "input": format!("조회 범위({}) · 대상({})", req.context, req.selected_node),
            "output": semantic_form
                .as_ref()
                .filter(|f| !f.rationale.is_empty())
                .map(|f| format!("{} (목표: {})", f.rationale, f.goal))
                .unwrap_or_else(|| format!("조회 범위({}) · 조회 전용 경계 확인", req.context)),
            "summary": semantic_form
                .as_ref()
                .filter(|f| !f.rationale.is_empty())
                .map(|f| format!("{} (목표: {})", f.rationale, f.goal))
                .unwrap_or_else(|| format!("조회 범위({}) · 조회 전용 경계 확인", req.context)),
            "details": {
                "context": req.context,
                "selected_node": req.selected_node,
                "mode": req.mode,
                "tier": req.tier,
                "form_source": form_source_label,
                "history_turns_loaded": history_turns,
                "typo_corrections": req
                    .typo_corrections
                    .iter()
                    .map(|(f, t)| format!("{f} -> {t}"))
                    .collect::<Vec<_>>(),
                "read_only_boundary": true
            }
        });
        if let (Some(obj), Some(rec)) = (early_intent.as_object_mut(), qf_receipt.as_ref()) {
            if let Some(ref m) = rec.model {
                obj.insert(String::from("model"), Value::String(m.clone()));
            }
            if let Some(ref u) = rec.usage {
                obj.insert(String::from("usage"), u.clone());
            }
            if let Some(ref pr) = rec.prompt {
                obj.insert(String::from("prompt"), pr.clone());
            }
        }
        if tx
            .send(make_sse_event("trajectory", &early_intent))
            .await
            .is_err()
        {
            return;
        }

        let (db_evidence, tool_bundle, focus_ledger_ev, handover_ledger_val, alerts_ledger_pair, db_query_ms) = if should_query_db {
            if tx
                .send(make_sse_event(
                    "status",
                    &json!({ "label": "온톨로지 · 네트워크 심층 분석 · 운영 이력 실측 조회 중…" }),
                ))
                .await
                .is_err()
            {
                return;
            }
            let t_db = Instant::now();
            let need_handover_ledger = is_handover_prompt(effective_query_prompt);
            let need_alerts_ledger = is_operational_alert_prompt(effective_query_prompt)
                || effective_query_prompt.contains("인시던트")
                || effective_query_prompt.contains("장애")
                || effective_query_prompt.to_ascii_lowercase().contains("incident");
            let (ev, tb, focus_ev, handover_val, alerts_pair) = tokio::select! {
                _ = tx.closed() => return,
                res = async {
                    tokio::join!(
                        query_chat_evidence_with_form(&state_bg.db, effective_query_prompt, &req.selected_node, semantic_form.as_ref()),
                        run_autonomous_readonly_investigation_tools(&state_bg.db, effective_query_prompt),
                        crate::repos::chat_focus_resolver::fetch_focus_ledger_evidence(&state_bg.db, effective_query_prompt, req.focus_context.as_ref()),
                        async {
                            if need_handover_ledger {
                                Some(crate::repos::agents::fetch_handover_stewardship(&state_bg.db).await)
                            } else {
                                None
                            }
                        },
                        async {
                            if need_alerts_ledger {
                                let (aq, dlv) = tokio::join!(
                                    crate::repos::operations::fetch_alert_quality(&state_bg.db),
                                    crate::repos::operations::fetch_conversation_delivery(&state_bg.db),
                                );
                                Some((aq, dlv))
                            } else {
                                None
                            }
                        },
                    )
                } => res,
            };
            let ms = u64::try_from(t_db.elapsed().as_millis()).unwrap_or(0);
            (ev, tb, Some(focus_ev), handover_val, alerts_pair, Some(ms))
        } else {
            (None, AutonomousToolBundle::default(), None, None, None, None)
        };

        // Fail-closed: mutation blocks never dispatch upstream; casual greetings/acks and
        // explicit `t1` quick summaries with live DB evidence resolve locally without LLM wait.
        let inject_db_context = db_evidence.as_ref().is_some_and(|ev| {
            conv_kind == ConversationalKind::Operational
                || ev.keyword_matched
                || has_live_focus_target
        });
        let skip_upstream = has_attachment_analysis
            || req.mutation_blocked
            || is_pure_self_knowledge
            || conv_kind.skips_db_lookup()
            || (req.tier == "t1" && inject_db_context);
        let t_prompt = Instant::now();
        let mut local_v_guard: Option<(VClaimInput, String)> = None;
        let upstream_payload = if skip_upstream {
            None
        } else {
            let (mut evidence_context, verification_context) = if inject_db_context {
                if let Some(ev) = db_evidence.as_ref() {
                    let mut combined_prior_ids = hist_ctx.prior_identifiers.clone();
                    for eid in &tool_bundle.extra_identifiers {
                        if !combined_prior_ids
                            .iter()
                            .any(|x| x.eq_ignore_ascii_case(eid))
                        {
                            combined_prior_ids.push(eid.clone());
                        }
                    }
                    let (mut ctx_str, mut v_ctx, mut v_in, fc_md) =
                        build_epistemic_and_verification_payload(
                            &req,
                            ev,
                            semantic_form.as_ref(),
                            catalog_snap.as_ref(),
                            &combined_prior_ids,
                            focus_ledger_ev.as_ref(),
                        );
                    // Prepend deterministic deep network & live ARG health blocks BEFORE base_ctx
                    // so length truncation at 12,000 chars can NEVER drop deep tool outputs!
                    let mut tool_prefix = String::new();
                    if let Some(ref ho) = handover_ledger_val {
                        let cov = ho.get("coverage").unwrap_or(&Value::Null);
                        let map_agents = ho.pointer("/map/agents").and_then(Value::as_array);
                        let total_agents = cov
                            .get("total_agents")
                            .and_then(Value::as_u64)
                            .or_else(|| map_agents.map(|a| a.len() as u64))
                            .unwrap_or(15);
                        let mut assigned_cnt: u64 = 0;
                        let mut unassigned_cnt: u64 = 0;
                        let mut single_cnt: u64 = 0;
                        let mut agent_rows: Vec<String> = Vec::new();
                        if let Some(arr) = map_agents {
                            for item in arr.iter().take(15) {
                                let ag = item.get("name").and_then(Value::as_str).unwrap_or("");
                                let autonomous = item.get("autonomous").and_then(Value::as_bool).unwrap_or(false);
                                let stewards = item.get("stewards").and_then(Value::as_array);
                                let is_zero = |s: &str| {
                                    let t = s.trim();
                                    t.is_empty() || t.starts_with("00000000-0000-0000-0000-")
                                };
                                let prim = stewards
                                    .and_then(|arr| arr.iter().find(|s| s.get("duty").and_then(Value::as_str) == Some("primary")).or_else(|| arr.first()))
                                    .and_then(|s| s.get("id").and_then(Value::as_str))
                                    .filter(|s| !is_zero(s))
                                    .unwrap_or("미배정");
                                let bkp = stewards
                                    .and_then(|arr| arr.iter().find(|s| s.get("duty").and_then(Value::as_str) == Some("backup")).or_else(|| arr.get(1)))
                                    .and_then(|s| s.get("id").and_then(Value::as_str))
                                    .filter(|s| !is_zero(s))
                                    .unwrap_or("미배정");
                                let sla = item.get("escalation_sla").and_then(Value::as_str).unwrap_or("15분 내 2차 호출");
                                if prim == "미배정" && !autonomous {
                                    unassigned_cnt += 1;
                                } else if prim != "미배정" {
                                    assigned_cnt += 1;
                                    if bkp == "미배정" {
                                        single_cnt += 1;
                                    }
                                }
                                if !ag.is_empty() {
                                    let role_label = if autonomous && prim == "미배정" { "자율 예외(승인 필수)" } else { prim };
                                    agent_rows.push(format!("  - {ag}: 주={role_label}, 백업={bkp}, 에스컬레이션={sla}"));
                                }
                            }
                        }
                        let mut ho_lines = vec![
                            String::from("[LIVE HANDOVER & STEWARDSHIP LEDGER (PostgreSQL measured · /agents/handover)]"),
                            format!("- 전체 판테온 에이전트: {total_agents}개 | 담당자 배정: {assigned_cnt}개 | 미배정: {unassigned_cnt}개 | 단독 담당(백업 미배정): {single_cnt}개"),
                        ];
                        ho_lines.extend(agent_rows);
                        ho_lines.push(String::from("- 콘솔 경로: /agents/handover (실측 PostgreSQL 원장이 존재하므로 절대 '미측정' 또는 '관측 자료 없음'이라 답하지 말고 위 정확한 배정/미배정 현황을 안내하세요.)"));
                        tool_prefix.push_str(&ho_lines.join("\n"));
                        tool_prefix.push_str("\n\n");
                    }
                    if let Some((ref aq, ref dlv)) = alerts_ledger_pair {
                        let ack = aq.get("ack_summary").unwrap_or(&Value::Null);
                        let open_c = ack.get("open").and_then(Value::as_u64).unwrap_or(0);
                        let ack_c = ack.get("acknowledged").and_then(Value::as_u64).unwrap_or(0);
                        let res_c = ack.get("resolved").and_then(Value::as_u64).unwrap_or(0);
                        let tot_c = ack.get("total").and_then(Value::as_u64).unwrap_or(0);
                        let dlv_cnt = dlv.get("count").and_then(Value::as_u64).unwrap_or(0);
                        let mut al_lines = vec![
                            String::from("[LIVE OPERATIONAL ALERTS & CHANNEL BREAKER LEDGER (PostgreSQL measured · /operations/alert-quality, /settings/integrations?tab=delivery)]"),
                            format!("- Operational alerts total: {tot_c} (open={open_c}, acknowledged={ack_c}, resolved={res_c}) | Outbound delivery receipts: {dlv_cnt}"),
                        ];
                        if let Some(brks) = dlv.get("breakers").and_then(Value::as_array) {
                            for b in brks.iter().take(4) {
                                let ch = b.get("channel_kind").and_then(Value::as_str).unwrap_or("");
                                let mode = b.get("mode").and_then(Value::as_str).unwrap_or("");
                                let reason = b.get("reason").and_then(Value::as_str).unwrap_or("");
                                if !ch.is_empty() {
                                    al_lines.push(format!("  - Channel breaker [{ch}]: mode={mode}, reason={reason}"));
                                }
                            }
                        }
                        if let Some(op_list) = aq.get("operational_alerts").and_then(Value::as_array) {
                            for a in op_list.iter().filter(|x| x.get("state").and_then(Value::as_str) == Some("open")).take(6) {
                                let sev = a.get("severity").and_then(Value::as_str).unwrap_or("high");
                                let cat = a.get("category").and_then(Value::as_str).unwrap_or("");
                                let title = a.get("title").and_then(Value::as_str).unwrap_or("");
                                al_lines.push(format!("  - Open alert [{sev}] {cat}: {title}"));
                            }
                        }
                        al_lines.push(String::from("- NEVER claim operational alert counts are unmeasured; cite the exact measured alert and channel breaker numbers above."));
                        tool_prefix.push_str(&al_lines.join("\n"));
                        tool_prefix.push_str("\n\n");
                    }
                    if let Some(ref k8s) = tool_bundle.k8s_report {
                        let k8s_blk = k8s.to_evidence_block(&req.prompt);
                        if !k8s_blk.is_empty() {
                            tool_prefix.push_str(k8s_blk.trim());
                            tool_prefix.push_str("\n\n");
                        }
                    }
                    if let Some(ref net) = tool_bundle.network_report {
                        let net_blk = net.to_evidence_block();
                        if !net_blk.is_empty() {
                            tool_prefix.push_str(net_blk.trim());
                            tool_prefix.push_str("\n\n");
                        }
                    }
                    if let Some(ref arg_blk) = tool_bundle.arg_health_summary {
                        tool_prefix.push_str(arg_blk.trim());
                        tool_prefix.push_str("\n\n");
                    }
                    if let Some((causal_blk, causal_whitelist_ids)) =
                        build_constitutional_causal_evidence_block(
                            &req,
                            &tool_bundle,
                            semantic_form.as_ref(),
                        )
                    {
                        tool_prefix.push_str(&causal_blk);
                        tool_prefix.push_str("\n\n");
                        merge_causal_ids_into_vclaim(&mut v_in, &mut v_ctx, &causal_whitelist_ids);
                    }
                    // Pre-Flight 3-hop Ontology -> CausalGraph + HOT + Sutton RL Advisory BEFORE LLM generation.
                    // Only run the expensive 3-hop recursive DB sweep when the prompt requests topology,
                    // dependency, causal, blast-radius, forecast/inference, or deep network analysis —
                    // never on simple read-only inventory lists or status summaries where Step 2 already
                    // collected the complete measured ledger.
                    let is_non_resource_focus = focus_ledger_ev
                        .as_ref()
                        .is_some_and(|fl| fl.classification.is_non_resource_ledger);
                    let needs_preflight_multihop =
                        chat_ontology_cognitive_bridge::prompt_needs_preflight_multihop_graph(
                            &req.prompt,
                            semantic_form.as_ref(),
                            &tool_bundle,
                            is_non_resource_focus,
                        );
                    if !req.mutation_blocked
                        && !is_clean_conversational_or_meta_prompt(&req.prompt)
                        && needs_preflight_multihop
                    {
                        let preflight_seeds =
                            select_topology_seed_ids(&req.prompt, "", Some(ev), &tool_bundle);
                        let mut preflight_multihop = if !preflight_seeds.is_empty() {
                            query_multihop_ontology_graph(&state_bg.db, &preflight_seeds, 3).await
                        } else {
                            json!({ "available": false, "edges": [], "node_count": 0, "edge_count": 0 })
                        };
                        let mut preflight_cog =
                            chat_ontology_cognitive_bridge::evaluate_chat_preflight_hot_and_rl(
                                Some(&state_bg.workspace_root),
                                &req,
                                Some(ev),
                                &tool_bundle,
                                &preflight_multihop,
                            );
                        if preflight_cog.needs_deep_ontology_sweep
                            && preflight_cog.ontology_causal.live_edge_count == 0
                        {
                            let expanded =
                                chat_ontology_cognitive_bridge::expand_preflight_ontology_seeds(
                                    ev,
                                    &preflight_seeds,
                                );
                            if !expanded.is_empty() {
                                preflight_multihop =
                                    query_multihop_ontology_graph(&state_bg.db, &expanded, 3).await;
                                preflight_cog = chat_ontology_cognitive_bridge::evaluate_chat_preflight_hot_and_rl(
                                    Some(&state_bg.workspace_root),
                                    &req,
                                    Some(ev),
                                    &tool_bundle,
                                    &preflight_multihop,
                                );
                            }
                        }
                        if preflight_cog.ontology_causal.live_edge_count > 0
                            || preflight_cog.needs_deep_ontology_sweep
                        {
                            tool_prefix.push_str(&preflight_cog.prompt_block);
                            tool_prefix.push_str("\n\n");
                            merge_causal_ids_into_vclaim(
                                &mut v_in,
                                &mut v_ctx,
                                &preflight_cog.whitelist_ids,
                            );
                        }
                    }
                    if !tool_prefix.is_empty() {
                        ctx_str = format!("{tool_prefix}{ctx_str}");
                    }
                    if !tool_bundle.memory_block.is_empty() {
                        ctx_str.push_str(&tool_bundle.memory_block);
                    }
                    ctx_str.push_str("\n\n[RESPONSE BREVITY]\n- Answer directly and concisely (lead sentence + 3-5 focused bullets or a compact <= 6-row table, <= 160 words unless an exhaustive list was asked). Cite only measured facts above without repetition.\n");
                    local_v_guard = Some((v_in, fc_md));
                    (ctx_str, Some(v_ctx))
                } else {
                    (String::new(), None)
                }
            } else {
                (String::new(), None)
            };
            if !meta_evidence_pack.is_empty() {
                if evidence_context.is_empty() {
                    evidence_context = meta_evidence_pack.clone();
                } else {
                    evidence_context = format!("{meta_evidence_pack}\n{evidence_context}");
                }
            }
            if evidence_context.is_empty() && is_english_dominant_prompt(&req.prompt) {
                evidence_context = String::from(
                    "[LANGUAGE CONTRACT]\n- The user wrote in English. Reply 100% in natural, clear English with zero Korean characters.\n",
                );
            }
            if let Some(ref section) = tool_bundle.service_health_summary {
                evidence_context = format!("{section}\n\n{evidence_context}");
            }
            let mut body = json!({
                "request_id": req.request_id,
                "session_id": req.session_id,
                "message": req.prompt,
                "mode": req.mode,
                "tier": req.tier,
                "context": req.context,
                "selected_node": req.selected_node,
                "evidence_context": evidence_context,
                "conversation_history": hist_ctx.messages,
                "busy_mode": req.busy_mode,
                "attachments": req.attachments,
                "read_only": true
            });
            if let (Some(obj), Some(vc)) = (body.as_object_mut(), verification_context) {
                obj.insert(String::from("v_claim_input"), vc.clone());
                obj.insert(String::from("verification_context"), vc);
            }
            Some(body)
        };
        let prompt_assembly_ms = u64::try_from(t_prompt.elapsed().as_millis()).unwrap_or(0);

        // Stream real executed IQL/SQL queries + activity banner BEFORE waiting on upstream LLM
        // Only emit DB-grounded query buckets when operational/keyword-matched evidence applies.
        if upstream_payload.is_some() {
            if let Some(ev) = db_evidence.as_ref().filter(|_| inject_db_context) {
                let (ont_queries, pol_queries) = build_executed_query_buckets(ev);
                let pre_ont_ms = ev.step_durations_ms[0].saturating_add(ev.step_durations_ms[1]);
                let pre_pol_ms = ev.step_durations_ms[2];
                let pre_steps = [
                    json!({
                        "step": 2,
                        "total": 5,
                        "phase": "ontology_query",
                        "title": "리소스 현황 · 연결 관계 조회",
                        "status": "done",
                        "duration_ms": pre_ont_ms,
                        "summary": format!(
                            "온톨로지 리소스 {}건(매칭 {}건) · 관계 {}건(연관 {}건) 조회",
                            ev.resources_total,
                            ev.matched_resources.len(),
                            ev.links_total,
                            ev.matched_links.len()
                        ),
                        "queries": ont_queries
                    }),
                    json!({
                        "step": 3,
                        "total": 5,
                        "phase": "policy_audit",
                        "title": "운영 규칙 · 인시던트 · 감사 기록 대조",
                        "status": "done",
                        "duration_ms": pre_pol_ms,
                        "summary": format!(
                            "활성 규칙 {}개 · 정책 {}개 · 인시던트 {}건 · 운영 이력 {}건 대조",
                            ev.rules_total, ev.policies_total, ev.incidents_total, ev.audits_total
                        ),
                        "queries": pol_queries
                    }),
                    json!({
                        "step": 4,
                        "total": 5,
                        "phase": "prompt_assembly",
                        "title": "자료 정리 · 답변 설계",
                        "status": "done",
                        "duration_ms": prompt_assembly_ms,
                        "summary": "실측 자료 정리 완료 · 운영 AI 서비스 분석 시작"
                    }),
                    json!({
                        "step": 5,
                        "total": 5,
                        "phase": "generation",
                        "title": "내용 확인 · 실시간 답변 출력",
                        "status": "running",
                        "summary": "실측 자료 기반 Bragi 답변 작성 중…"
                    }),
                ];
                for pre in &pre_steps {
                    if tx.send(make_sse_event("trajectory", pre)).await.is_err() {
                        return;
                    }
                }
                let ready_label = format!(
                    "실측 자료 확보 (리소스 {}건 · 인시던트 {}건 · 감사 {}건) · Bragi 답변 작성 중…",
                    ev.resources_total, ev.incidents_total, ev.audits_total
                );
                let active_inc_line = ev
                    .incidents
                    .iter()
                    .find(|i| crate::repos::chat::is_open_incident_state(&i.state))
                    .or_else(|| ev.incidents.first())
                    .map(|i| {
                        if i.target_resource.is_empty() {
                            format!("{} ({})", i.incident_number, human_state_ko(&i.state))
                        } else {
                            format!(
                                "{} · {} ({})",
                                i.incident_number,
                                short_resource_id(&i.target_resource),
                                human_state_ko(&i.state)
                            )
                        }
                    });
                let preview_payload = json!({
                    "label": ready_label,
                    "preview": {
                        "resources": ev.resources_total,
                        "azure_resources": ev.azure_resources_total,
                        "links": ev.links_total,
                        "incidents": ev.incidents_total,
                        "audits": ev.audits_total,
                        "active_incident": active_inc_line,
                        "observed_at_kst": format_iso_utc_to_kst(&ev.latest_audit_at),
                        "db_ms": db_query_ms.unwrap_or(0)
                    }
                });
                if tx
                    .send(make_sse_event("status", &preview_payload))
                    .await
                    .is_err()
                {
                    return;
                }
            } else {
                let gen_running = json!({
                    "step": 2,
                    "total": 2,
                    "phase": "generation",
                    "title": "실시간 답변 출력",
                    "status": "running",
                    "summary": "Bragi 답변 작성 중…"
                });
                if tx
                    .send(make_sse_event("trajectory", &gen_running))
                    .await
                    .is_err()
                {
                    return;
                }
                if tx
                    .send(make_sse_event(
                        "status",
                        &json!({ "label": "Bragi 답변 작성 중…" }),
                    ))
                    .await
                    .is_err()
                {
                    return;
                }
            }
        }

        let t0_fast_answer = if is_pure_self_knowledge
            || is_console_item_ask
            || is_handover_prompt(&req.prompt)
            || is_operational_alert_prompt(&req.prompt)
            || is_rule_prompt(&req.prompt)
        {
            None
        } else {
            try_build_t0_deterministic_fast_path(
                &req,
                db_evidence.as_ref(),
                &tool_bundle,
                semantic_form.as_ref(),
                local_v_guard.as_ref(),
                history_turns,
            )
        };
        let t0_fast_path =
            has_attachment_analysis || is_pure_self_knowledge || t0_fast_answer.is_some();
        let (mut upstream_res, streamed_deltas) = if let Some(ref att) = attachment_analysis {
            let Some(res) = emit_ephemeral_attachment_sse(
                att,
                &req.prompt,
                is_english_dominant_prompt(&req.prompt),
                &tx,
            )
            .await
            else {
                return;
            };
            (res, true)
        } else if is_pure_self_knowledge {
            let sk_rev = sk_snap_opt.as_ref().map_or(1, |s| s.revision);
            let sk_fp = sk_snap_opt
                .as_ref()
                .map_or_else(String::new, |s| s.fingerprint.clone());
            let sk_md = render_t0_concept_answer_ko(&req.prompt, &sk_hits, sk_rev);
            if tx
                .send(make_sse_event("delta", &json!({ "text": sk_md })))
                .await
                .is_err()
            {
                return;
            }
            (
                UpstreamStreamResult {
                    reachable: true,
                    status: 200,
                    answer: Some(sk_md),
                    model: Some(String::from("fdai-t0-self-knowledge")),
                    source: Some(String::from("fdai-l0-meta-self-knowledge")),
                    usage: Some(json!({
                        "input_tokens": 0,
                        "output_tokens": 0,
                        "total_tokens": 0,
                        "cost_usd": 0.0,
                        "tier": "t0"
                    })),
                    verification: Some(json!({
                        "status": "l0_meta_grounded",
                        "epistemic_mode": "l0_meta_self_knowledge",
                        "retries_used": 0,
                        "tier": "t0",
                        "fast_path": true,
                        "knowledge_revision": sk_rev,
                        "knowledge_fingerprint": sk_fp,
                        "execution_authority": false
                    })),
                    prompt: None,
                    elapsed_ms: 0,
                },
                true,
            )
        } else if let Some((t0_md, t0_epistemic)) = t0_fast_answer {
            if tx
                .send(make_sse_event("delta", &json!({ "text": t0_md })))
                .await
                .is_err()
            {
                return;
            }
            (
                UpstreamStreamResult {
                    reachable: true,
                    status: 200,
                    answer: Some(t0_md),
                    model: Some(String::from("fdai-t0-deterministic-engine")),
                    source: Some(String::from("fdai-t0-fast-path")),
                    usage: Some(json!({
                        "input_tokens": 0,
                        "output_tokens": 0,
                        "total_tokens": 0,
                        "cost_usd": 0.0,
                        "tier": "t0"
                    })),
                    verification: Some(json!({
                        "status": "v_claim_passed",
                        "epistemic_mode": t0_epistemic,
                        "retries_used": 0,
                        "tier": "t0",
                        "fast_path": true,
                        "execution_authority": false
                    })),
                    prompt: None,
                    elapsed_ms: 0,
                },
                true,
            )
        } else if let Some(payload) = &upstream_payload {
            relay_upstream_chat_stream_live(&state_bg.upstream, payload, &auth, Some(&tx)).await
        } else if conv_kind.skips_db_lookup() && !req.mutation_blocked && !is_pure_self_knowledge {
            let (conv_ans, _, _, _, _) = build_conversational_reply(&req, conv_kind, history_turns);
            (
                UpstreamStreamResult {
                    reachable: true,
                    status: 200,
                    answer: Some(conv_ans),
                    model: Some(String::from("console-v1-conversation")),
                    source: Some(String::from("console-v1-conversation")),
                    usage: None,
                    verification: Some(json!({
                        "status": "conversational_boundary",
                        "epistemic_mode": "conversational",
                        "execution_authority": false
                    })),
                    prompt: None,
                    elapsed_ms: 0,
                },
                false,
            )
        } else {
            (
                UpstreamStreamResult {
                    reachable: false,
                    status: 0,
                    answer: None,
                    model: None,
                    source: None,
                    usage: None,
                    verification: None,
                    prompt: None,
                    elapsed_ms: 0,
                },
                false,
            )
        };
        if tx.is_closed() {
            return;
        }
        // Independent defense-in-depth grounding verification on console_rs side:
        // 1) Skip T0 deterministic fast-path (already verified deterministically)
        // 2) Soft-only disclosure violations -> auto-annotate without discarding answer
        // 3) Hard violations -> 1 automatic upstream Repair retry before falling back to safe summary
        if !t0_fast_path {
            if let Some((ref vin, ref fc_md)) = local_v_guard {
                run_console_secondary_grounding_guard(
                    &state_bg.upstream,
                    upstream_payload.as_ref(),
                    &auth,
                    vin,
                    fc_md,
                    &mut upstream_res,
                    Some(&tx),
                )
                .await;
            }
        }

        let timings = ChatTurnTimings {
            intent_ms,
            db_query_ms,
            prompt_assembly_ms,
            generation_ms: upstream_res.elapsed_ms,
            total_ms: u64::try_from(turn_started.elapsed().as_millis()).unwrap_or(0),
        };
        if upstream_res.answer.is_none()
            && sk_intent == SelfKnowledgeIntent::HybridConceptAndOps
            && !sk_hits.is_empty()
        {
            let sk_rev = sk_snap_opt.as_ref().map_or(1, |s| s.revision);
            let hybrid_md = build_hybrid_l0_meta_offline_fallback(&req.prompt, &sk_hits, sk_rev);
            let _ = tx
                .send(make_sse_event("delta", &json!({ "text": hybrid_md })))
                .await;
            upstream_res = UpstreamStreamResult {
                reachable: true,
                status: 200,
                answer: Some(hybrid_md),
                model: Some(String::from("fdai-t0-self-knowledge")),
                source: Some(String::from("fdai-l0-meta-self-knowledge")),
                usage: None,
                verification: Some(json!({
                    "status": "l0_meta_grounded_ops_unavailable",
                    "epistemic_mode": "l0_meta_self_knowledge",
                    "retries_used": 0,
                    "knowledge_revision": sk_rev,
                    "execution_authority": false
                })),
                prompt: None,
                elapsed_ms: 0,
            };
        }
        let mut bundle = build_chat_turn_bundle_with_timings_and_focus(
            &req,
            &upstream_res,
            db_evidence.as_ref(),
            focus_ledger_ev.as_ref(),
            history_turns,
            Some(timings),
        );
        prepend_service_health_section(&tool_bundle, &upstream_res, &mut bundle.answer_text);
        if let Some(ref rec) = qf_receipt {
            if let Some(first_step) = bundle.trajectory.first_mut().and_then(Value::as_object_mut) {
                if let Some(ref m) = rec.model {
                    first_step.insert(String::from("model"), Value::String(m.clone()));
                }
                if let Some(ref u) = rec.usage {
                    first_step.insert(String::from("usage"), u.clone());
                }
                if let Some(ref pr) = rec.prompt {
                    first_step.insert(String::from("prompt"), pr.clone());
                }
            }
        }
        attach_l0_meta_citations_to_bundle(
            &mut bundle,
            &meta_citations,
            is_pure_self_knowledge,
            &sk_hits,
            sk_snap_opt.as_ref().map(|s| s.revision),
            sk_snap_opt.as_ref().map_or(0, |s| s.source_file_count),
        );
        let t0_source_used = is_t0_deterministic_source(upstream_res.source.as_deref());
        if let Some(last_step) = bundle.trajectory.last_mut().and_then(Value::as_object_mut) {
            if t0_source_used {
                last_step.remove("prompt");
            } else if upstream_res.prompt.is_none() {
                if let Some(ev_ctx) = upstream_payload
                    .as_ref()
                    .and_then(|p| p.get("evidence_context"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    if let Some(pr) = last_step.get_mut("prompt").and_then(Value::as_object_mut) {
                        let bounded: String = ev_ctx.chars().take(12_000).collect();
                        pr.insert(String::from("grounding_context"), Value::String(bounded));
                    }
                }
            }
            if let Some(det) = last_step.get_mut("details").and_then(Value::as_object_mut) {
                det.insert(
                    String::from("autonomous_tools_count"),
                    json!(tool_bundle.tool_cards.len()),
                );
                if t0_source_used {
                    det.insert(String::from("t0_fast_path"), json!(true));
                    det.insert(String::from("llm_calls"), json!(0));
                }
            }
        }
        // Safe Versioned Memory: non-overwriting automatic learning capture on deep verified network/inference turns
        let mut memory_merged = false;
        // Fail-closed: never assume V-CLAIM passed unless upstream or local secondary guard explicitly verified it.
        let default_v_status = "unverified";
        let default_epistemic = if db_evidence.is_some() {
            "observed_fact"
        } else {
            "ungrounded_general"
        };
        let final_v_status = upstream_res
            .verification
            .as_ref()
            .and_then(|v| v.get("status"))
            .and_then(Value::as_str)
            .unwrap_or(default_v_status);
        let final_epistemic = upstream_res
            .verification
            .as_ref()
            .and_then(|v| v.get("epistemic_mode"))
            .and_then(Value::as_str)
            .unwrap_or(default_epistemic);
        if matches!(
            final_v_status,
            "v_claim_passed" | "v_claim_retried_passed" | "v_claim_soft_annotated"
        ) {
            if let Some(ref net) = tool_bundle.network_report {
                let learning = format!(
                    "VNet {}건(CIDR 겹침 {}쌍) · NSG SSH/RDP 인터넷 개방 {}건 · PE 실패 {}/연결끊김 {}/타구독 {}",
                    net.vnets_total,
                    net.cidr_overlaps.len(),
                    net.ssh_rdp_internet_open_count,
                    net.pe_failed.len(),
                    net.pe_disconnected.len(),
                    net.pe_cross_subscription.len()
                );
                let _ = merge_safe_versioned_memory(
                    &state_bg.db,
                    "network-posture-scan",
                    &learning,
                    &req.session_id,
                )
                .await;
                memory_merged = true;
            }
        }
        let session_insight = build_session_insight(
            db_evidence.as_ref(),
            &tool_bundle,
            final_v_status,
            final_epistemic,
            memory_merged,
            &bundle.followups,
        );
        let constitutional = build_constitutional_control_plane_bundle(
            &state_bg.db,
            &req,
            &bundle.answer_text,
            db_evidence.as_ref(),
            &tool_bundle,
            final_v_status,
            t0_source_used,
        )
        .await;
        let surfaces = build_ag_ui_surfaces_for_turn(
            &req,
            db_evidence.as_ref(),
            &tool_bundle,
            &constitutional,
        );
        let (persisted_sid, turn_index) = if !req.prompt.trim().is_empty() {
            persist_chat_turn(
                &store_bg,
                Some(&state_bg.db),
                &req,
                &bundle.answer_text,
                bundle.measurement_state,
                bundle.source_name,
                bundle.policy_guard,
                upstream_res.model.as_deref(),
                bundle.elapsed_ms,
                &bundle.trajectory,
                &bundle.citations,
                &bundle.proposal_draft,
                &bundle.followups,
                Some(session_insight.clone()),
                Some(constitutional.clone()),
                surfaces.clone(),
            )
            .await
        } else {
            (req.session_id.clone(), history_turns)
        };
        req.session_id = persisted_sid;

        let sse_events = build_chat_sse_events_from_bundle_with_opts(
            &req,
            &upstream_res,
            db_evidence.as_ref(),
            &bundle,
            turn_index,
            streamed_deltas,
        );
        // Emit AG-UI surfaces, session_insight & constitutional control-plane events right before done
        if !surfaces.is_empty() {
            if tx
                .send(make_sse_event(
                    "surfaces",
                    &json!({
                        "schema_version": "fdai-ag-ui-v1",
                        "execution_authority": false,
                        "surfaces": surfaces
                    }),
                ))
                .await
                .is_err()
            {
                return;
            }
        }
        if tx
            .send(make_sse_event("insight", &session_insight))
            .await
            .is_err()
        {
            return;
        }
        if tx
            .send(make_sse_event("constitutional", &constitutional))
            .await
            .is_err()
        {
            return;
        }
        for ev in sse_events {
            if tx.send(ev).await.is_err() {
                return;
            }
        }
    });

    let event_stream = stream::unfold(
        (rx, lease, global_sse_lease),
        |(mut rx, lease, global_sse_lease)| async move {
            let ev = rx.recv().await?;
            Some((Ok::<Event, Infallible>(ev), (rx, lease, global_sse_lease)))
        },
    );
    let mut response = Sse::new(event_stream)
        .keep_alive(KeepAlive::default())
        .into_response();
    apply_security_headers(response.headers_mut(), Some(&req_id_hdr));
    response.headers_mut().insert(
        HeaderName::from_static("x-accel-buffering"),
        HeaderValue::from_static("no"),
    );
    response
}

pub(super) async fn api_chat_messages(
    State(state): State<AppState>,
    Extension(store): Extension<SharedChatStore>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    if let Err(code) = validate_same_origin_write_request(&headers) {
        return secure_json_response(
            StatusCode::FORBIDDEN,
            json!({ "error": code, "execution_authority": false }),
        );
    }
    if let Some(resp) = enforce_chat_principal_quota(&headers) { return resp; }
    let Some(_lease) = StreamLeaseGuard::try_acquire(MAX_CONCURRENT_CHAT_STREAMS) else {
        let mut resp = secure_json_response(
            StatusCode::TOO_MANY_REQUESTS,
            json!({
                "error": {
                    "status": 429,
                    "code": "chat_messages_concurrency_limit",
                    "message": "too many concurrent chat requests; retry shortly"
                }
            }),
        );
        resp.headers_mut()
            .insert(header::RETRY_AFTER, HeaderValue::from_static("1"));
        return resp;
    };
    let raw_bytes = match to_bytes(body, MAX_CHAT_BODY_BYTES).await {
        Ok(b) => b,
        Err(_) => {
            return secure_json_response(
                StatusCode::PAYLOAD_TOO_LARGE,
                json!({
                    "error": {
                        "status": 413,
                        "code": "chat_payload_too_large",
                        "message": "chat payload exceeds 64 KiB limit"
                    }
                }),
            );
        }
    };
    let parsed_json: Value = if raw_bytes.is_empty() {
        json!({})
    } else {
        match serde_json::from_slice(&raw_bytes) {
            Ok(v) => v,
            Err(_) => {
                return secure_json_response(
                    StatusCode::BAD_REQUEST,
                    json!({
                        "error": {
                            "status": 400,
                            "code": "invalid_chat_payload",
                            "message": "invalid chat JSON payload"
                        }
                    }),
                );
            }
        }
    };

    let turn_started = Instant::now();
    let t_intent = Instant::now();
    let mut req = parse_stream_request(&parsed_json);
    req.viewer = private_data_viewer(&state, &headers).await;
    let auth = extract_safe_auth_headers(&headers);
    let hist_ctx = load_session_history_context(&store, &state.db, &req.session_id, &req.viewer).await;
    let history_turns = hist_ctx.turn_count;
    req.prior_user_prompt = hist_ctx
        .messages
        .iter()
        .rev()
        .find(|m| m.get("role").and_then(Value::as_str) == Some("user"))
        .and_then(|m| m.get("content").and_then(Value::as_str))
        .map(str::to_string);
    reconcile_session_focus_context(&mut req);
    let is_console_item_ask = req.focus_context.is_some()
        || prompt_is_console_item_or_agent_ops_ask(&req.prompt);
    let mut conv_kind = if is_console_item_ask {
        ConversationalKind::Operational
    } else {
        classify_conversational_kind(&req.prompt)
    };
    let is_slash_cmd = req.prompt.trim().starts_with('/');
    let sk_intent = if !req.mutation_blocked && !is_slash_cmd && !is_console_item_ask {
        classify_self_knowledge_intent(&req.prompt)
    } else {
        SelfKnowledgeIntent::NotSelfKnowledge
    };
    let (sk_snap_opt, sk_hits) = if sk_intent != SelfKnowledgeIntent::NotSelfKnowledge {
        let store = state.self_knowledge.clone();
        let q = req.prompt.clone();
        tokio::task::spawn_blocking(move || store.query(&q, 4))
            .await
            .map_or((None, Vec::new()), |(snap, hits)| (Some(snap), hits))
    } else {
        (None, Vec::new())
    };
    let has_live_focus_target = is_console_item_ask
        || fdai_domain_core::chat_focus_grounding::classify_chat_focus_domain(
            &req.prompt,
            &fdai_domain_core::chat_focus_grounding::ChatFocusContext::default(),
        )
        .is_non_resource_ledger;
    let is_general_tech_or_live_priority = {
        let low = req.prompt.to_ascii_lowercase();
        low.contains("crashloopbackoff")
            || low.contains("service endpoint")
            || low.contains("most urgent")
            || low.contains("urgent issue")
            || low.contains("right now")
            || low.contains("today")
    };
    let has_structural_sk_hit = sk_hits.first().is_some_and(
        fdai_domain_core::self_knowledge_distiller::SelfKnowledgeHit::has_structural_concept_match,
    );
    let is_pure_self_knowledge = !has_live_focus_target
        && !is_console_item_ask
        && !is_general_tech_or_live_priority
        && !prompt_requires_live_db_lookup(&req.prompt)
        && sk_intent == SelfKnowledgeIntent::PureProductConcept
        && has_structural_sk_hit;
    let skip_meta_pack = has_live_focus_target
        || is_general_tech_or_live_priority
        || !has_structural_sk_hit
        || (is_english_dominant_prompt(&req.prompt) && !is_pure_self_knowledge);
    let meta_citations = if skip_meta_pack {
        Vec::new()
    } else {
        build_meta_citations_json(&sk_hits)
    };
    let meta_evidence_pack = if skip_meta_pack {
        String::new()
    } else {
        build_closed_evidence_pack(&sk_hits)
    };
    let (catalog_snap, semantic_form, qf_receipt) = if !req.mutation_blocked
        && !is_slash_cmd
        && !is_pure_self_knowledge
        && !conv_kind.skips_db_lookup()
        && !can_skip_semantic_question_form(&req)
        && state.db.is_configured()
    {
        let cat = fetch_full_catalog_snapshot(&state.db).await;
        let receipt = if let Some(ref c) = cat {
            fetch_semantic_question_form(
                &state.upstream,
                &auth,
                &req.prompt,
                c,
                &hist_ctx.summary_text,
            )
            .await
        } else {
            None
        };
        let form = receipt.as_ref().and_then(|r| r.form.clone());
        (cat, form, receipt)
    } else {
        (None, None, None)
    };
    if let Some(ref form) = semantic_form {
        if form.goal == "mutation_request" && !is_read_only_meta_question(&req.prompt) {
            req.mutation_blocked = true;
        } else if form.goal == "user_identity"
            && !is_iam_identity_prompt(&req.prompt)
            && !is_clean_conversational_or_meta_prompt(&req.prompt)
        {
            conv_kind = ConversationalKind::UserIdentity;
        } else if form.goal == "social_or_general"
            && !form.is_operational
            && conv_kind != ConversationalKind::Operational
            && !prompt_requires_live_db_lookup(&req.prompt)
        {
            conv_kind = ConversationalKind::GeneralOpenEnded;
        } else if form.is_operational && conv_kind == ConversationalKind::GeneralOpenEnded {
            conv_kind = ConversationalKind::Operational;
        }
    }
    let is_operational_followup = history_turns > 0
        && !conv_kind.skips_db_lookup()
        && semantic_form.as_ref().map_or(true, |f| f.is_operational);
    if is_operational_followup && conv_kind == ConversationalKind::GeneralOpenEnded {
        conv_kind = ConversationalKind::Operational;
    }
    let effective_query_prompt = semantic_form
        .as_ref()
        .map(|f| f.normalized_question.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or(req.prompt.as_str())
        .to_string();
    if effective_query_prompt != req.prompt {
        req.prompt = effective_query_prompt.clone();
    }
    let effective_query_prompt = effective_query_prompt.as_str();
    let should_query_db = !req.mutation_blocked
        && !is_pure_self_knowledge
        && state.db.is_configured()
        && (has_live_focus_target
            || (!conv_kind.skips_db_lookup()
                && (conv_kind == ConversationalKind::Operational
                    || is_operational_followup
                    || semantic_form.as_ref().map_or(true, |f| f.is_operational))));
    let intent_ms = u64::try_from(t_intent.elapsed().as_millis()).unwrap_or(0);

    let (db_evidence, tool_bundle, focus_ledger_ev, db_query_ms) = if should_query_db {
        let t_db = Instant::now();
        let (ev, tb, focus_ev) = tokio::join!(
            query_chat_evidence_with_form(
                &state.db,
                effective_query_prompt,
                &req.selected_node,
                semantic_form.as_ref(),
            ),
            run_autonomous_readonly_investigation_tools(&state.db, effective_query_prompt),
            crate::repos::chat_focus_resolver::fetch_focus_ledger_evidence(
                &state.db,
                effective_query_prompt,
                req.focus_context.as_ref(),
            ),
        );
        let ms = u64::try_from(t_db.elapsed().as_millis()).unwrap_or(0);
        (ev, tb, Some(focus_ev), Some(ms))
    } else {
        (None, AutonomousToolBundle::default(), None, None)
    };

    let inject_db_context = db_evidence.as_ref().is_some_and(|ev| {
        conv_kind == ConversationalKind::Operational || ev.keyword_matched || has_live_focus_target
    });
    let skip_upstream = req.mutation_blocked
        || is_pure_self_knowledge
        || conv_kind.skips_db_lookup()
        || (req.tier == "t1" && inject_db_context);
    let t_prompt = Instant::now();
    let mut local_v_guard: Option<(VClaimInput, String)> = None;
    let upstream_payload = if skip_upstream {
        None
    } else {
        let (mut evidence_context, verification_context) = if inject_db_context {
            if let Some(ev) = db_evidence.as_ref() {
                let mut combined_prior_ids = hist_ctx.prior_identifiers.clone();
                for eid in &tool_bundle.extra_identifiers {
                    if !combined_prior_ids
                        .iter()
                        .any(|x| x.eq_ignore_ascii_case(eid))
                    {
                        combined_prior_ids.push(eid.clone());
                    }
                }
                let (mut ctx_str, mut v_ctx, mut v_in, fc_md) =
                    build_epistemic_and_verification_payload(
                        &req,
                        ev,
                        semantic_form.as_ref(),
                        catalog_snap.as_ref(),
                        &combined_prior_ids,
                        focus_ledger_ev.as_ref(),
                    );
                let mut tool_prefix = String::new();
                if let Some(ref k8s) = tool_bundle.k8s_report {
                    let k8s_blk = k8s.to_evidence_block(&req.prompt);
                    if !k8s_blk.is_empty() {
                        tool_prefix.push_str(k8s_blk.trim());
                        tool_prefix.push_str("\n\n");
                    }
                }
                if let Some(ref net) = tool_bundle.network_report {
                    let net_blk = net.to_evidence_block();
                    if !net_blk.is_empty() {
                        tool_prefix.push_str(net_blk.trim());
                        tool_prefix.push_str("\n\n");
                    }
                }
                if let Some(ref arg_blk) = tool_bundle.arg_health_summary {
                    tool_prefix.push_str(arg_blk.trim());
                    tool_prefix.push_str("\n\n");
                }
                if let Some((causal_blk, causal_whitelist_ids)) =
                    build_constitutional_causal_evidence_block(
                        &req,
                        &tool_bundle,
                        semantic_form.as_ref(),
                    )
                {
                    tool_prefix.push_str(&causal_blk);
                    tool_prefix.push_str("\n\n");
                    merge_causal_ids_into_vclaim(&mut v_in, &mut v_ctx, &causal_whitelist_ids);
                }
                // Pre-Flight 3-hop Ontology -> CausalGraph + HOT + Sutton RL Advisory BEFORE LLM generation.
                let is_non_resource_focus = focus_ledger_ev
                    .as_ref()
                    .is_some_and(|fl| fl.classification.is_non_resource_ledger);
                let needs_preflight_multihop =
                    chat_ontology_cognitive_bridge::prompt_needs_preflight_multihop_graph(
                        &req.prompt,
                        semantic_form.as_ref(),
                        &tool_bundle,
                        is_non_resource_focus,
                    );
                if !req.mutation_blocked
                    && !is_clean_conversational_or_meta_prompt(&req.prompt)
                    && needs_preflight_multihop
                {
                    let preflight_seeds =
                        select_topology_seed_ids(&req.prompt, "", Some(ev), &tool_bundle);
                    let mut preflight_multihop = if !preflight_seeds.is_empty() {
                        query_multihop_ontology_graph(&state.db, &preflight_seeds, 3).await
                    } else {
                        json!({ "available": false, "edges": [], "node_count": 0, "edge_count": 0 })
                    };
                    let mut preflight_cog =
                        chat_ontology_cognitive_bridge::evaluate_chat_preflight_hot_and_rl(
                            Some(&state.workspace_root),
                            &req,
                            Some(ev),
                            &tool_bundle,
                            &preflight_multihop,
                        );
                    if preflight_cog.needs_deep_ontology_sweep
                        && preflight_cog.ontology_causal.live_edge_count == 0
                    {
                        let expanded =
                            chat_ontology_cognitive_bridge::expand_preflight_ontology_seeds(
                                ev,
                                &preflight_seeds,
                            );
                        if !expanded.is_empty() {
                            preflight_multihop =
                                query_multihop_ontology_graph(&state.db, &expanded, 3).await;
                            preflight_cog =
                                chat_ontology_cognitive_bridge::evaluate_chat_preflight_hot_and_rl(
                                    Some(&state.workspace_root),
                                    &req,
                                    Some(ev),
                                    &tool_bundle,
                                    &preflight_multihop,
                                );
                        }
                    }
                    if preflight_cog.ontology_causal.live_edge_count > 0
                        || preflight_cog.needs_deep_ontology_sweep
                    {
                        tool_prefix.push_str(&preflight_cog.prompt_block);
                        tool_prefix.push_str("\n\n");
                        merge_causal_ids_into_vclaim(
                            &mut v_in,
                            &mut v_ctx,
                            &preflight_cog.whitelist_ids,
                        );
                    }
                }
                if !tool_prefix.is_empty() {
                    ctx_str = format!("{tool_prefix}{ctx_str}");
                }
                if !tool_bundle.memory_block.is_empty() {
                    ctx_str.push_str(&tool_bundle.memory_block);
                }
                local_v_guard = Some((v_in, fc_md));
                (ctx_str, Some(v_ctx))
            } else {
                (String::new(), None)
            }
        } else {
            (String::new(), None)
        };
        if !meta_evidence_pack.is_empty() {
            if evidence_context.is_empty() {
                evidence_context = meta_evidence_pack.clone();
            } else {
                evidence_context = format!("{meta_evidence_pack}\n{evidence_context}");
            }
        }
        if evidence_context.is_empty() && is_english_dominant_prompt(&req.prompt) {
            evidence_context = String::from(
                "[LANGUAGE CONTRACT]\n- The user wrote in English. Reply 100% in natural, clear English with zero Korean characters.\n",
            );
        }
        if let Some(ref section) = tool_bundle.service_health_summary {
            evidence_context = format!("{section}\n\n{evidence_context}");
        }
        let mut body = json!({
            "request_id": req.request_id,
            "session_id": req.session_id,
            "message": req.prompt,
            "mode": req.mode,
            "tier": req.tier,
            "context": req.context,
            "selected_node": req.selected_node,
            "evidence_context": evidence_context,
            "conversation_history": hist_ctx.messages,
            "busy_mode": req.busy_mode,
            "attachments": req.attachments,
            "read_only": true
        });
        if let (Some(obj), Some(vc)) = (body.as_object_mut(), verification_context) {
            obj.insert(String::from("v_claim_input"), vc.clone());
            obj.insert(String::from("verification_context"), vc);
        }
        Some(body)
    };
    let prompt_assembly_ms = u64::try_from(t_prompt.elapsed().as_millis()).unwrap_or(0);

    let t0_msg_fast = if is_pure_self_knowledge || is_console_item_ask {
        None
    } else {
        try_build_t0_deterministic_fast_path(
            &req,
            db_evidence.as_ref(),
            &tool_bundle,
            semantic_form.as_ref(),
            local_v_guard.as_ref(),
            history_turns,
        )
    };
    let t0_used_in_messages = is_pure_self_knowledge || t0_msg_fast.is_some();
    let mut upstream_res = if is_pure_self_knowledge {
        let sk_rev = sk_snap_opt.as_ref().map_or(1, |s| s.revision);
        let sk_fp = sk_snap_opt
            .as_ref()
            .map_or_else(String::new, |s| s.fingerprint.clone());
        let sk_md = render_t0_concept_answer_ko(&req.prompt, &sk_hits, sk_rev);
        UpstreamStreamResult {
            reachable: true,
            status: 200,
            answer: Some(sk_md),
            model: Some(String::from("fdai-t0-self-knowledge")),
            source: Some(String::from("fdai-l0-meta-self-knowledge")),
            usage: Some(json!({
                "input_tokens": 0,
                "output_tokens": 0,
                "total_tokens": 0,
                "cost_usd": 0.0,
                "tier": "t0"
            })),
            verification: Some(json!({
                "status": "l0_meta_grounded",
                "epistemic_mode": "l0_meta_self_knowledge",
                "retries_used": 0,
                "tier": "t0",
                "fast_path": true,
                "knowledge_revision": sk_rev,
                "knowledge_fingerprint": sk_fp,
                "execution_authority": false
            })),
            prompt: None,
            elapsed_ms: 0,
        }
    } else if let Some((t0_md, t0_epistemic)) = t0_msg_fast {
        UpstreamStreamResult {
            reachable: true,
            status: 200,
            answer: Some(t0_md),
            model: Some(String::from("fdai-t0-deterministic-engine")),
            source: Some(String::from("fdai-t0-fast-path")),
            usage: Some(json!({
                "input_tokens": 0,
                "output_tokens": 0,
                "total_tokens": 0,
                "cost_usd": 0.0,
                "tier": "t0"
            })),
            verification: Some(json!({
                "status": "v_claim_passed",
                "epistemic_mode": t0_epistemic,
                "retries_used": 0,
                "tier": "t0",
                "fast_path": true,
                "execution_authority": false
            })),
            prompt: None,
            elapsed_ms: 0,
        }
    } else if let Some(payload) = &upstream_payload {
        relay_upstream_chat_stream(&state.upstream, payload, &auth).await
    } else if conv_kind.skips_db_lookup() && !req.mutation_blocked && !is_pure_self_knowledge {
        let (conv_ans, _, _, _, _) = build_conversational_reply(&req, conv_kind, history_turns);
        UpstreamStreamResult {
            reachable: true,
            status: 200,
            answer: Some(conv_ans),
            model: Some(String::from("console-v1-conversation")),
            source: Some(String::from("console-v1-conversation")),
            usage: None,
            verification: Some(json!({
                "status": "conversational_boundary",
                "epistemic_mode": "conversational",
                "execution_authority": false
            })),
            prompt: None,
            elapsed_ms: 0,
        }
    } else {
        UpstreamStreamResult {
            reachable: false,
            status: 0,
            answer: None,
            model: None,
            source: None,
            usage: None,
            verification: None,
            prompt: None,
            elapsed_ms: 0,
        }
    };
    if let Some((ref vin, ref fc_md)) = local_v_guard {
        if !t0_used_in_messages {
            run_console_secondary_grounding_guard(
                &state.upstream,
                upstream_payload.as_ref(),
                &auth,
                vin,
                fc_md,
                &mut upstream_res,
                None,
            )
            .await;
        }
    }

    if upstream_res.answer.is_none()
        && sk_intent == SelfKnowledgeIntent::HybridConceptAndOps
        && !sk_hits.is_empty()
    {
        let sk_rev = sk_snap_opt.as_ref().map_or(1, |s| s.revision);
        let hybrid_md = build_hybrid_l0_meta_offline_fallback(&req.prompt, &sk_hits, sk_rev);
        upstream_res = UpstreamStreamResult {
            reachable: true,
            status: 200,
            answer: Some(hybrid_md),
            model: Some(String::from("fdai-t0-self-knowledge")),
            source: Some(String::from("fdai-l0-meta-self-knowledge")),
            usage: None,
            verification: Some(json!({
                "status": "l0_meta_grounded_ops_unavailable",
                "epistemic_mode": "l0_meta_self_knowledge",
                "retries_used": 0,
                "knowledge_revision": sk_rev,
                "execution_authority": false
            })),
            prompt: None,
            elapsed_ms: 0,
        };
    }

    let timings = ChatTurnTimings {
        intent_ms,
        db_query_ms,
        prompt_assembly_ms,
        generation_ms: upstream_res.elapsed_ms,
        total_ms: u64::try_from(turn_started.elapsed().as_millis()).unwrap_or(0),
    };
    let mut bundle = build_chat_turn_bundle_with_timings_and_focus(
        &req,
        &upstream_res,
        db_evidence.as_ref(),
        focus_ledger_ev.as_ref(),
        history_turns,
        Some(timings),
    );
    prepend_service_health_section(&tool_bundle, &upstream_res, &mut bundle.answer_text);
    if let Some(ref rec) = qf_receipt {
        if let Some(first_step) = bundle.trajectory.first_mut().and_then(Value::as_object_mut) {
            if let Some(ref m) = rec.model {
                first_step.insert(String::from("model"), Value::String(m.clone()));
            }
            if let Some(ref u) = rec.usage {
                first_step.insert(String::from("usage"), u.clone());
            }
        }
    }
    attach_l0_meta_citations_to_bundle(
        &mut bundle,
        &meta_citations,
        is_pure_self_knowledge,
        &sk_hits,
        sk_snap_opt.as_ref().map(|s| s.revision),
        sk_snap_opt.as_ref().map_or(0, |s| s.source_file_count),
    );
    // OPT-01: Symmetric fail-closed default for non-streaming /messages path.
    let default_v_status = "unverified";
    let default_epistemic = if db_evidence.is_some() {
        "observed_fact"
    } else {
        "ungrounded_general"
    };
    let final_v_status = upstream_res
        .verification
        .as_ref()
        .and_then(|v| v.get("status"))
        .and_then(Value::as_str)
        .unwrap_or(default_v_status);
    let final_epistemic = upstream_res
        .verification
        .as_ref()
        .and_then(|v| v.get("epistemic_mode"))
        .and_then(Value::as_str)
        .unwrap_or(default_epistemic);
    let session_insight = build_session_insight(
        db_evidence.as_ref(),
        &tool_bundle,
        final_v_status,
        final_epistemic,
        false,
        &bundle.followups,
    );
    let constitutional = build_constitutional_control_plane_bundle(
        &state.db,
        &req,
        &bundle.answer_text,
        db_evidence.as_ref(),
        &tool_bundle,
        final_v_status,
        t0_used_in_messages,
    )
    .await;
    let surfaces =
        build_ag_ui_surfaces_for_turn(&req, db_evidence.as_ref(), &tool_bundle, &constitutional);
    let (persisted_sid, turn_index) = if !req.prompt.trim().is_empty() {
        persist_chat_turn(
            &store,
            Some(&state.db),
            &req,
            &bundle.answer_text,
            bundle.measurement_state,
            bundle.source_name,
            bundle.policy_guard,
            upstream_res.model.as_deref(),
            bundle.elapsed_ms,
            &bundle.trajectory,
            &bundle.citations,
            &bundle.proposal_draft,
            &bundle.followups,
            Some(session_insight.clone()),
            Some(constitutional.clone()),
            surfaces.clone(),
        )
        .await
    } else {
        (req.session_id.clone(), history_turns)
    };

    secure_json_response(
        StatusCode::OK,
        json!({
            "request_id": req.request_id,
            "session_id": persisted_sid,
            "turn_index": turn_index,
            "reply": bundle.answer_text,
            "answer": bundle.answer_text,
            "measurement_status": bundle.measurement_state,
            "measurement_state": bundle.measurement_state,
            "source": upstream_res.source.as_deref().unwrap_or(bundle.source_name),
            "read_only_boundary": true,
            "unmeasured_never_zero": true,
            "policy_guard": bundle.policy_guard,
            "topic": bundle.topic_tag,
            "elapsed_ms": bundle.elapsed_ms,
            "trajectory": bundle.trajectory,
            "citations": bundle.citations,
            "proposal_draft": bundle.proposal_draft,
            "followups": bundle.followups,
            "agent_discussion": bundle.agent_discussion,
            "session_insight": session_insight,
            "constitutional": constitutional,
            "surfaces": surfaces
        }),
    )
}

pub(super) fn extract_safe_header(headers: &HeaderMap, name: &str) -> Option<String> {
    let raw = headers.get(name)?.to_str().ok()?.trim();
    if raw.is_empty() || raw.len() > MAX_AUTH_HEADER_BYTES {
        return None;
    }
    if raw.chars().any(char::is_control) {
        return None;
    }
    Some(raw.to_string())
}

pub(super) fn extract_safe_auth_headers(headers: &HeaderMap) -> SafeAuthHeaders {
    let authorization = extract_safe_header(headers, "authorization")
        .filter(|v| v.to_ascii_lowercase().starts_with("bearer ") && v.len() > 7);
    SafeAuthHeaders {
        authorization,
        local_session: extract_safe_header(headers, LOCAL_SESSION_HEADER),
    }
}

pub(super) fn normalize_session_filter(raw: Option<&str>) -> &'static str {
    match raw.map(str::trim) {
        Some("user") => "user",
        Some("incidents") => "incidents",
        Some("governance") => "governance",
        Some("unread") => "unread",
        Some("starred") => "starred",
        _ => "all",
    }
}

pub(super) fn sanitize_request_id(raw: Option<&str>) -> Option<String> {
    let cleaned: String = raw
        .unwrap_or("")
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':' | '.'))
        .take(96)
        .collect();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

pub(super) fn is_zero_width_obfuscation(c: char) -> bool {
    matches!(
        c,
        '\u{200B}'
            | '\u{200C}'
            | '\u{200D}'
            | '\u{2060}'
            | '\u{FEFF}'
            | '\u{00AD}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2066}'..='\u{2069}'
            | '\u{FE00}'..='\u{FE0F}'
    )
}

pub(super) fn decode_percent_ascii_for_security(raw: &str) -> String {
    if !raw.contains('%') {
        return raw.to_string();
    }
    let bytes = raw.as_bytes();
    let mut out = String::with_capacity(raw.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let h1 = (bytes[i + 1] as char).to_digit(16);
            let h2 = (bytes[i + 2] as char).to_digit(16);
            if let (Some(a), Some(b)) = (h1, h2) {
                let v = (a * 16 + b) as u8;
                if (0x20..=0x7E).contains(&v) {
                    out.push(v as char);
                    i += 3;
                    continue;
                }
            }
        }
        if let Some(ch) = raw[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

pub(super) fn sanitize_prompt_contract_markers(raw: &str) -> String {
    normalize_obfuscated_ascii(raw)
        .replace("[LANGUAGE CONTRACT", "[quoted-language-contract")
        .replace("[EPISTEMIC CONTRACT", "[quoted-contract")
        .replace("[VERIFIED ABSENCE", "[quoted-absence")
        .replace("[AUTOMATIC V-CLAIM", "[quoted-vclaim")
        .replace("[OBSERVED SUBSCRIPTION", "[quoted-observed")
        .replace("[EXACT FILTERED COUNT", "[quoted-count")
        .replace("[SAMPLED_FILTERED_COUNT", "[quoted-count")
        .replace("--- FDAI Measured Evidence", "--- quoted-evidence")
        .replace("<system>", "[system]")
        .replace("</system>", "[/system]")
}

pub(super) fn normalize_obfuscated_ascii(raw: &str) -> String {
    raw.chars()
        .filter(|c| !is_zero_width_obfuscation(*c))
        .map(|c| {
            let cp = c as u32;
            if (0xFF01..=0xFF5E).contains(&cp) {
                char::from_u32(cp - 0xFEE0).unwrap_or(c)
            } else if c == '\u{3000}' {
                ' '
            } else {
                c
            }
        })
        .collect()
}

/// Unified 1-pass canonical query representation eliminating ad-hoc spacing/fullwidth/ZWSP drift.
pub(super) struct NormalizedQuery {
    pub(super) lower: String,
    pub(super) compact: String,
    pub(super) ascii_words: Vec<String>,
}
